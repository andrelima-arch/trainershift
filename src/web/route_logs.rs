//! Read-only consumer. Never expose raw logs, paths or arbitrary file access.
use axum::{
    Json,
    extract::Path,
    http::{HeaderMap, StatusCode},
};
use serde::Serialize;
use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
    sync::Mutex,
    time::UNIX_EPOCH,
};

/// Route facts Zwift writes to its log. Names are length-bounded, numbers are
/// range-checked and nothing else from the log is ever returned.
#[derive(Serialize, Debug, PartialEq, Clone)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub(super) enum Event {
    /// `RouteComputer route-set` (with hash and world) or `Changing Route. {previous: A,
    /// new: B}` (name only; a drop-in onto another rider logs only this one).
    Route {
        time: u32,
        name: String,
        hash: Option<u32>,
        world: Option<u16>,
        /// Metres, from the following `Route stats` line.
        length: Option<f64>,
        lead: Option<f64>,
        ascent: Option<f64>,
        /// Checkpoints on the route, from `Calculating route stats for N CPs`.
        checkpoints: Option<u32>,
        /// Chosen before the first checkpoint of the ride, so a lead-in follows.
        /// Otherwise the rider changed route mid-ride and is heading to it.
        start: bool,
    },
    /// Checkpoint 1 is the start line after the lead-in; the last one is the finish.
    Checkpoint {
        time: u32,
        index: u32,
        total: u32,
        name: String,
        lap: u32,
    },
    /// Teleported next to another rider (a pace partner, for example); `index` is the
    /// last checkpoint passed, so the rider is already part-way along the route.
    /// `DROP IN LateJoin. Decision 7, checkpoint index 41, lapCount 0`, or
    /// `DROP IN Any-point route completion anchored at drop-in checkpoint 76. Route X`
    /// (after which Zwift counts checkpoints from 1 again; see `Parser::anchor`).
    Join { time: u32, index: u32, lap: u32 },
    /// The route was switched off (U-turn or manual), or `Changing Route` to nothing.
    Off { time: u32 },
    /// `Ending Ride.`
    End { time: u32 },
}

fn stamp(line: &str) -> Option<(u32, &str)> {
    let (stamp, rest) = line.strip_prefix('[')?.split_once(']')?;
    let mut parts = stamp.split(':');
    let h: u32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let s: u32 = parts.next()?.parse().ok()?;
    if h >= 24 || m >= 60 || s >= 60 || parts.next().is_some() {
        return None;
    }
    Some((h * 3600 + m * 60 + s, rest))
}

fn route_name(name: &str) -> Option<String> {
    let name = name.trim();
    (!name.is_empty() && name.len() <= 160 && !name.chars().any(char::is_control))
        .then(|| name.into())
}

#[cfg(test)]
fn checkpoint(line: &str) -> Option<Event> {
    match event(line)? {
        e @ Event::Checkpoint { .. } => Some(e),
        _ => None,
    }
}

fn event(line: &str) -> Option<Event> {
    let (time, rest) = stamp(line)?;
    if let Some((_, text)) = rest.split_once("[Route] Hit checkpoint ") {
        let (index, text) = text.split_once(" out of ")?;
        let (total, quoted) = text.split_once(" on route: ")?;
        let name = route_name(quoted.trim().strip_prefix('"')?.strip_suffix('"')?)?;
        let index: u32 = index.parse().ok()?;
        let total: u32 = total.parse().ok()?;
        if total == 0 || index == 0 || index > total {
            return None;
        }
        return Some(Event::Checkpoint {
            time,
            index,
            total,
            name,
            lap: 1,
        });
    }
    if let Some((_, text)) = rest.split_once("[Route] RouteComputer route-set routeHash=") {
        let (hash, text) = text.split_once(" worldId=")?;
        let (world, name) = text.split_once(" route=")?;
        return Some(Event::Route {
            time,
            name: route_name(name)?,
            hash: Some(hash.parse().ok()?),
            world: Some(world.parse().ok()?),
            length: None,
            lead: None,
            ascent: None,
            checkpoints: None,
            start: true,
        });
    }
    if let Some((_, text)) = rest.split_once("[GameState] Changing Route. {") {
        let (_, new) = text.rsplit_once("new:")?;
        let new = new.trim().strip_suffix('}')?;
        if new.trim().is_empty() {
            return Some(Event::Off { time });
        }
        return Some(Event::Route {
            time,
            name: route_name(new)?,
            hash: None,
            world: None,
            length: None,
            lead: None,
            ascent: None,
            checkpoints: None,
            start: true,
        });
    }
    if let Some((_, text)) = rest.split_once("[Teleport] ----DROP IN LateJoin.") {
        let (_, text) = text.split_once("checkpoint index ")?;
        let (index, lap) = text.split_once(", lapCount ")?;
        let lap: u32 = lap.trim().parse().ok()?;
        return Some(Event::Join {
            time,
            index: index.trim().parse().ok()?,
            lap: lap.checked_add(1).filter(|l| *l <= 10_000)?,
        });
    }
    if let Some((_, text)) =
        rest.split_once("[Teleport] ----DROP IN Any-point route completion anchored at drop-in checkpoint ")
    {
        let (index, _) = text.split_once(". Route ")?;
        let index: u32 = index.trim().parse().ok()?;
        return (index > 0).then_some(Event::Join {
            time,
            index,
            lap: 1,
        });
    }
    if rest.contains("[Route] Setting Status Flag: MANUALLY_TURNED_OFF")
        || rest.contains("[Route] Setting Status Flag: TURNED_OFF")
    {
        return Some(Event::Off { time });
    }
    if rest.contains("[GameState] Ending Ride.") {
        return Some(Event::End { time });
    }
    None
}

/// `Route stats: 1235089.0cm long with 1800.8cm leadin and 6739.5cm ascent`
/// (some builds write `leadin, 37494.4cm ascent`).
fn route_stats(line: &str) -> Option<(f64, f64, f64)> {
    let (_, rest) = stamp(line)?;
    let (_, text) = rest.split_once("[Route] Route stats: ")?;
    let metres = |x: &str| {
        x.trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && (0.0..=1e9).contains(v))
            .map(|cm| cm / 100.0)
    };
    let (length, text) = text.split_once("cm long with ")?;
    let (lead, text) = text.split_once("cm leadin")?;
    let ascent = text
        .trim_start_matches([',', ' '])
        .trim_start_matches("and ")
        .strip_suffix("cm ascent")?;
    Some((metres(length)?, metres(lead)?, metres(ascent)?))
}

/// Incremental parser: Zwift appends to the log for hours, so the route chosen at
/// the start of a ride must survive long after it left any fixed-size tail.
#[derive(Default)]
struct Parser {
    events: Vec<Event>,
    offset: u64,
    leftover: Vec<u8>,
    header: Vec<u8>,
    route: Option<String>,
    lap: u32,
    last_index: u32,
    /// No checkpoint or drop-in since `Starting Ride.` (or since the log began).
    riding: bool,
    /// After an any-point drop-in at checkpoint `a`, Zwift numbers checkpoints from
    /// the drop-in point: `Hit checkpoint k` is really checkpoint `a + k`.
    anchor: Option<u32>,
    /// Latest `profile_ftp` seen in the log.
    ftp: Option<u16>,
}

/// Route checkpoint for the `k`-th checkpoint after an any-point drop-in at `anchor`.
/// The last checkpoint is the finish, the same place as checkpoint 1 of the next lap.
fn anchored(anchor: u32, k: u32, total: u32) -> u32 {
    let gaps = total.saturating_sub(1).max(1);
    let index = anchor.saturating_add(k);
    if index > total {
        (2 + (index - 2) % gaps).min(total.max(1))
    } else {
        index.max(1)
    }
}

const MAX_EVENTS: usize = 20_000;
const LIVE_EVENTS: usize = 300;

impl Parser {
    fn line(&mut self, line: &str) {
        if let Some((_, text)) = line.split_once("profile_ftp: ") {
            if let Ok(w) = text.trim().parse::<u16>()
                && crate::config::sanitize_ftp(w) == w
                && w > 0
            {
                self.ftp = Some(w);
            }
            return;
        }
        if line.contains("[Route] Route stats: ") {
            if let (
                Some((l, p, a)),
                Some(Event::Route {
                    length,
                    lead,
                    ascent,
                    ..
                }),
            ) = (route_stats(line), self.events.last_mut())
                && length.is_none()
            {
                (*length, *lead, *ascent) = (Some(l), Some(p), Some(a));
            }
            return;
        }
        if let Some((_, text)) = line.split_once("[Route] Calculating route stats for ") {
            if let (Some(n), Some(Event::Route { checkpoints, .. })) = (
                text.strip_suffix(" CPs")
                    .and_then(|n| n.trim().parse::<u32>().ok())
                    .filter(|n| (2..=100_000).contains(n)),
                self.events.last_mut(),
            ) && checkpoints.is_none()
            {
                *checkpoints = Some(n);
            }
            return;
        }
        if line.contains("[GameState] Starting Ride.") {
            self.riding = false;
            return;
        }
        let Some(mut event) = event(line) else { return };
        match &mut event {
            Event::Route {
                name,
                hash,
                world,
                length,
                lead,
                ascent,
                checkpoints,
                start,
                ..
            } => {
                *start = !self.riding;
                // `Changing Route` to the same route keeps what route-set told us.
                if hash.is_none()
                    && let Some(Event::Route {
                        hash: h,
                        world: w,
                        length: l,
                        lead: p,
                        ascent: a,
                        checkpoints: c,
                        ..
                    }) = self.events.iter().rev().find(
                        |e| matches!(e, Event::Route { name: n, hash: Some(_), .. } if n == name),
                    )
                {
                    (*hash, *world, *length, *lead, *ascent, *checkpoints) =
                        (*h, *w, *l, *p, *a, *c);
                }
                if self.route.as_deref() != Some(name.as_str()) || *start {
                    (self.lap, self.last_index) = (1, 0);
                    self.anchor = None;
                }
                self.route = Some(name.clone());
            }
            Event::Join { index, lap, .. } => {
                self.riding = true;
                (self.lap, self.last_index) = (*lap, *index);
                // LateJoin keeps the route's own numbering; any-point drop-ins restart it.
                self.anchor = line.contains("Any-point").then_some(*index);
            }
            Event::Off { .. } => {}
            Event::Checkpoint {
                name,
                index,
                total,
                lap,
                ..
            } => {
                self.riding = true;
                if self.route.as_deref() != Some(name.as_str()) {
                    self.route = Some(name.clone());
                    (self.lap, self.last_index) = (1, 0);
                    self.anchor = None;
                }
                if let Some(anchor) = self.anchor {
                    *index = anchored(anchor, *index, *total);
                    if *index < self.last_index {
                        self.lap += 1;
                    }
                } else if *index == 1 && self.last_index > 1 {
                    self.lap += 1;
                }
                self.last_index = *index;
                *lap = self.lap;
            }
            Event::End { .. } => {
                self.route = None;
                self.riding = false;
                self.anchor = None;
                (self.lap, self.last_index) = (1, 0);
            }
        }
        self.events.push(event);
        if self.events.len() > MAX_EVENTS {
            self.events.drain(..self.events.len() - MAX_EVENTS);
        }
    }

    fn feed(&mut self, data: &[u8]) {
        self.leftover.extend_from_slice(data);
        let Some(end) = self.leftover.iter().rposition(|&b| b == b'\n') else {
            return;
        };
        let complete: Vec<u8> = self.leftover.drain(..=end).collect();
        // Zwift ends lines with "\r\r\n"; `lines()` only removes one "\r".
        for line in String::from_utf8_lossy(&complete).lines() {
            let line = line.trim_end_matches('\r');
            if line.contains("[Route]")
                || line.contains("[GameState]")
                || line.contains("DROP IN LateJoin")
                || line.contains("DROP IN Any-point")
                || line.contains("profile_ftp: ")
            {
                self.line(line);
            }
        }
    }

    /// The live view only needs the current route and its recent checkpoints.
    /// The live view only needs the current route, its state changes and its
    /// most recent checkpoints.
    fn live(&self) -> Vec<Event> {
        let start = self
            .events
            .iter()
            .rposition(|e| matches!(e, Event::Route { .. } | Event::End { .. }))
            .unwrap_or(0);
        let tail = &self.events[start..];
        let checkpoints = tail
            .iter()
            .filter(|e| matches!(e, Event::Checkpoint { .. }))
            .count();
        let mut skip = checkpoints.saturating_sub(LIVE_EVENTS);
        tail.iter()
            .filter(|e| {
                if matches!(e, Event::Checkpoint { .. }) && skip > 0 {
                    skip -= 1;
                    return false;
                }
                true
            })
            .cloned()
            .collect()
    }
}

// Current Zwift builds write to %LOCALAPPDATA%\Zwift\logs; older ones used
// Documents\Zwift\Logs. Both may exist, so follow the most recent Log.txt.
fn directory() -> Option<PathBuf> {
    // ZWIFTANT_ZWIFT_DIR: nome usado até a v0.3.0.
    if let Some(dir) = ["TRAINERSHIFT_ZWIFT_DIR", "ZWIFTANT_ZWIFT_DIR"]
        .into_iter()
        .find_map(std::env::var_os)
    {
        return Some(PathBuf::from(dir).join("Logs"));
    }
    let local = std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Zwift/logs"));
    let documents = ["USERPROFILE", "OneDrive", "OneDriveConsumer", "HOME"]
        .into_iter()
        .filter_map(std::env::var_os)
        .flat_map(|p| {
            ["Documents", "Documentos"].map(|d| PathBuf::from(&p).join(d).join("Zwift/Logs"))
        });
    newest(local.into_iter().chain(documents))
}

fn newest(candidates: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    candidates
        .into_iter()
        .filter_map(|dir| {
            let modified = dir.join("Log.txt").metadata().ok()?.modified().ok()?;
            Some((modified, dir))
        })
        .max_by_key(|(modified, _)| *modified)
        .map(|(_, dir)| dir)
}

#[derive(Default, Serialize)]
pub(super) struct Timeline {
    modified: u64,
    events: Vec<Event>,
    /// Rider's FTP from the Zwift profile, when the log mentions it
    /// (`profile_ftp: 256` in pace-partner analytics). Only a suggestion for Settings.
    #[serde(skip_serializing_if = "Option::is_none")]
    ftp: Option<u16>,
}

static CACHE: Mutex<Option<HashMap<PathBuf, Parser>>> = Mutex::new(None);

fn read(slot: u8) -> Option<Timeline> {
    let name = match slot {
        0 => "Log.txt".to_owned(),
        1..=9 => format!("Log (old {slot}).txt"),
        _ => return None,
    };
    let path = directory()?.join(name);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let cache = cache.get_or_insert_with(HashMap::new);
    if cache.len() > 4 && !cache.contains_key(&path) {
        cache.clear();
    }
    let parser = cache.entry(path.clone()).or_default();
    let modified = update(parser, &path)?;
    let events = if slot == 0 {
        parser.live()
    } else {
        parser.events.clone()
    };
    Some(Timeline {
        modified,
        events,
        ftp: parser.ftp,
    })
}

/// Reads only what was appended since the last call. Zwift rotates logs by
/// renaming them, so a shorter file or a different first line starts over.
fn update(parser: &mut Parser, path: &std::path::Path) -> Option<u64> {
    let mut file = File::open(path).ok()?;
    let info = file.metadata().ok()?;
    let modified = info
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_secs();
    let mut header = vec![0; 64.min(info.len() as usize)];
    file.read_exact(&mut header).ok()?;
    if info.len() < parser.offset
        || !header.starts_with(&parser.header[..parser.header.len().min(header.len())])
    {
        *parser = Parser::default();
    }
    if parser.header.len() < header.len() {
        parser.header = header;
    }
    file.seek(SeekFrom::Start(parser.offset)).ok()?;
    let mut data = Vec::new();
    file.take(info.len() - parser.offset)
        .read_to_end(&mut data)
        .ok()?;
    parser.offset += data.len() as u64;
    parser.feed(&data);
    Some(modified)
}

pub(super) async fn timeline(
    Path(slot): Path<u8>,
    headers: HeaderMap,
) -> Result<Json<Timeline>, StatusCode> {
    if headers
        .get("sec-fetch-site")
        .is_none_or(|value| value != "same-origin")
    {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(Json(
        tokio::task::spawn_blocking(move || read(slot))
            .await
            .ok()
            .flatten()
            .unwrap_or_default(),
    ))
}

#[test]
fn accepts_only_bounded_route_markers() {
    let line =
        r#"[7:33:05] [Route] Hit checkpoint 1 out of 226 on route: "  Southern Coast Cruise""#;
    let Some(Event::Checkpoint { name, time, .. }) = checkpoint(line) else {
        panic!()
    };
    assert_eq!(name, "Southern Coast Cruise");
    assert_eq!(time, 27185);
    for invalid in [
        line.replace("226", "0"),
        line.replace("1 out", "227 out"),
        line.replace("1 out", "0 out"),
        line.replace("7:33", "25:33"),
        line.replace("[Route]", "[Other]"),
        line.replace("Cruise\"", "Cruise"),
        line.replace("Southern", &"x".repeat(200)),
    ] {
        assert!(checkpoint(&invalid).is_none(), "{invalid}");
    }
    assert!(read(10).is_none());
}

#[test]
fn parses_route_selection_stats_and_ride_end() {
    let set = "[18:44:11] INFO LEVEL: [Route] RouteComputer route-set routeHash=3356878261 worldId=9 route=  Sprinter's Playground";
    assert_eq!(
        event(set),
        Some(Event::Route {
            time: 67451,
            name: "Sprinter's Playground".into(),
            hash: Some(3356878261),
            world: Some(9),
            length: None,
            lead: None,
            ascent: None,
            checkpoints: None,
            start: true,
        })
    );
    assert!(event(&set.replace("3356878261", "-1")).is_none());
    assert!(event(&set.replace("worldId=9", "worldId=x")).is_none());
    let stats = "[18:44:11] INFO LEVEL: [Route] Route stats: 1235089.000000cm long with 1800.817871cm leadin and 6739.544922cm ascent";
    let (l, p, a) = route_stats(stats).unwrap();
    assert!(
        (l - 12350.89).abs() < 1e-6
            && (p - 18.00817871).abs() < 1e-6
            && (a - 67.39544922).abs() < 1e-6
    );
    let comma = "[9:00:00] INFO LEVEL: [Route] Route stats: 3111535.250000cm long with 94938.398438cm leadin, 37494.410156cm ascent";
    assert!((route_stats(comma).unwrap().2 - 374.94410156).abs() < 1e-6);
    assert!(route_stats(&stats.replace("6739.544922", "NaN")).is_none());
    assert_eq!(
        event("[20:10:00] INFO LEVEL: [GameState] Ending Ride. {rideId: x}"),
        Some(Event::End { time: 72600 })
    );
    assert!(event("[20:10:00] INFO LEVEL: [GameState] Starting Ride.").is_none());
}

#[test]
fn parses_route_changes_drop_ins_and_route_switched_off() {
    let change = "[19:11:14] INFO LEVEL: [GameState] Changing Route. {previous:   Tair Dringfa Fechan, new:   Tair Dringfa Fechan}";
    assert!(matches!(
        event(change),
        Some(Event::Route { name, hash: None, .. }) if name == "Tair Dringfa Fechan"
    ));
    assert_eq!(
        event(
            "[20:58:21] INFO LEVEL: [GameState] Changing Route. {previous: Pacific Pursuit, new: }"
        ),
        Some(Event::Off { time: 75501 })
    );
    assert!(event("[1:00:00] [GameState] Changing Route. {previous: A, new: B").is_none());
    assert_eq!(
        event(
            "[19:11:14] INFO LEVEL: [Teleport] ----DROP IN LateJoin. Decision 7, checkpoint index 41, lapCount 0"
        ),
        Some(Event::Join {
            time: 69074,
            index: 41,
            lap: 1
        })
    );
    assert!(
        event(
            "[19:11:14] [Teleport] ----DROP IN LateJoin. Decision 7, checkpoint index x, lapCount 0"
        )
        .is_none()
    );
    for flag in ["MANUALLY_TURNED_OFF", "TURNED_OFF"] {
        assert_eq!(
            event(&format!(
                "[20:58:08] INFO LEVEL: [Route] Setting Status Flag: {flag}"
            )),
            Some(Event::Off { time: 75488 })
        );
    }
    assert!(event("[20:58:08] INFO LEVEL: [Route] Setting Status Flag: U_TURNED").is_none());
    assert!(event("[20:58:08] INFO LEVEL: [Route] Setting Status Flag: JOINED_PLAYER").is_none());
}

#[test]
fn a_drop_in_keeps_the_route_and_a_mid_ride_change_is_not_a_lead_in() {
    // Sequence seen in a real log: route chosen at the start, then a drop-in
    // onto another rider logs only `Changing Route` and resumes at checkpoint 42.
    let log = "[19:10:52] INFO LEVEL: [GameState] Starting Ride. {rideId: x}\r\r
[19:11:13] INFO LEVEL: [GameState] Changing Route. {previous:   T, new:   T}\r\r
[19:11:13] INFO LEVEL: [Route] RouteComputer route-set routeHash=2062126722 worldId=1 route=  T\r\r
[19:11:13] INFO LEVEL: [Route] Route stats: 3111535.250000cm long with 94938.398438cm leadin and 37190.000000cm ascent\r\r
[19:11:14] INFO LEVEL: [Teleport] ----DROP IN LateJoin. Decision 7, checkpoint index 41, lapCount 0\r\r
[19:11:14] INFO LEVEL: [Route] Setting Status Flag: JOINED_PLAYER\r\r
[19:11:14] INFO LEVEL: [GameState] Changing Route. {previous:   T, new:   T}\r\r
[19:11:24] [Route] Hit checkpoint 42 out of 285 on route: \"  T\"\r\r
[19:30:00] INFO LEVEL: [GameState] Changing Route. {previous:   T, new:   Other}\r\r
[19:30:30] [Route] Hit checkpoint 7 out of 50 on route: \"Other\"\r\r
";
    let mut p = Parser::default();
    p.feed(log.as_bytes());
    let routes: Vec<_> = p
        .events
        .iter()
        .filter_map(|e| match e {
            Event::Route {
                name,
                hash,
                length,
                start,
                ..
            } => Some((name.as_str(), *hash, length.is_some(), *start)),
            _ => None,
        })
        .collect();
    assert_eq!(
        routes,
        [
            ("T", None, false, true),
            ("T", Some(2062126722), true, true),
            // The drop-in inherits hash and stats; it is mid-ride.
            ("T", Some(2062126722), true, false),
            ("Other", None, false, false),
        ]
    );
    assert!(matches!(
        p.events
            .iter()
            .find(|e| matches!(e, Event::Checkpoint { index: 42, .. })),
        Some(Event::Checkpoint { lap: 1, .. })
    ));
    // The live view starts at the latest route and keeps its checkpoints.
    let live = p.live();
    assert!(matches!(&live[0], Event::Route { name, .. } if name == "Other"));
    assert!(matches!(
        live.last(),
        Some(Event::Checkpoint { index: 7, .. })
    ));
    // U-turn: the route is switched off, then a new ride starts fresh.
    p.feed(b"[19:40:00] INFO LEVEL: [Route] Setting Status Flag: MANUALLY_TURNED_OFF\n[19:45:00] INFO LEVEL: [GameState] Ending Ride.\n[19:50:00] INFO LEVEL: [GameState] Starting Ride.\n[19:50:01] INFO LEVEL: [Route] RouteComputer route-set routeHash=1 worldId=1 route=New\n");
    assert!(matches!(
        p.events.last(),
        Some(Event::Route { start: true, .. })
    ));
    assert!(
        p.events
            .iter()
            .any(|e| matches!(e, Event::Off { time: 70800 }))
    );
}

#[test]
fn counts_laps_attaches_stats_and_keeps_partial_lines_for_the_next_read() {
    let mut p = Parser::default();
    let cp =
        |t: &str, i: u32| format!("[{t}] [Route] Hit checkpoint {i} out of 3 on route: \"Loop\"\n");
    let mut log = String::from(
        "[8:00:00] INFO LEVEL: [Route] RouteComputer route-set routeHash=7 worldId=1 route=Loop\n",
    );
    log += "[8:00:00] INFO LEVEL: [Route] Route stats: 300000.0cm long with 5000.0cm leadin and 1000.0cm ascent\r\r\n";
    for (t, i) in [
        ("8:01:00", 1),
        ("8:02:00", 2),
        ("8:03:00", 3),
        ("8:03:00", 1),
        ("8:04:00", 2),
    ] {
        log += &cp(t, i);
    }
    let (head, tail) = log.split_at(log.len() - 20);
    p.feed(head.as_bytes());
    assert_eq!(p.events.len(), 5);
    p.feed(tail.as_bytes());
    let laps: Vec<_> = p
        .events
        .iter()
        .filter_map(|e| match e {
            Event::Checkpoint { lap, .. } => Some(*lap),
            _ => None,
        })
        .collect();
    assert_eq!(laps, [1, 1, 1, 2, 2]);
    assert!(matches!(
        p.events[0],
        Event::Route {
            length: Some(3000.0),
            lead: Some(50.0),
            ascent: Some(10.0),
            ..
        }
    ));
    p.feed(b"[8:05:00] INFO LEVEL: [GameState] Ending Ride.\n");
    assert_eq!(p.live(), [Event::End { time: 29100 }]);
}

#[test]
fn live_view_keeps_the_route_chosen_hours_earlier_and_bounds_checkpoints() {
    let mut p = Parser::default();
    p.feed(b"[6:00:00] [Route] RouteComputer route-set routeHash=9 worldId=1 route=Long\n");
    let mut log = String::new();
    for i in 1..=2_000 {
        log += &format!("[7:00:00] [Route] Hit checkpoint {i} out of 2000 on route: \"Long\"\n");
        log += &"[7:00:00] INFO LEVEL: [Network] filler\n".repeat(20);
    }
    p.feed(log.as_bytes());
    let live = p.live();
    assert!(matches!(&live[0], Event::Route { name, .. } if name == "Long"));
    assert_eq!(live.len(), LIVE_EVENTS + 1);
    assert!(matches!(
        live.last(),
        Some(Event::Checkpoint { index: 2000, .. })
    ));
    // Without any route-set line the live view is just the recent checkpoints.
    let mut q = Parser::default();
    q.feed(b"[7:00:00] [Route] Hit checkpoint 4 out of 9 on route: \"X\"\n");
    assert_eq!(q.live().len(), 1);
}

#[test]
fn incremental_reads_follow_appends_and_restart_after_rotation() {
    use std::io::Write;
    let path =
        std::env::temp_dir().join(format!("trainershift-incremental-{}.txt", std::process::id()));
    let header = "[6:00:00] Log Time: 6:00:00 2026-12-21\n";
    let route = "[6:00:01] [Route] RouteComputer route-set routeHash=1 worldId=1 route=A\n";
    std::fs::write(&path, format!("{header}{route}")).unwrap();
    let mut p = Parser::default();
    assert!(update(&mut p, &path).is_some());
    assert_eq!(p.events.len(), 1);
    // ~2 MiB of noise after the route must not hide it.
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    f.write_all(
        "[6:10:00] INFO LEVEL: [Network] filler\n"
            .repeat(55_000)
            .as_bytes(),
    )
    .unwrap();
    f.write_all(b"[6:20:00] [Route] Hit checkpoint 1 out of 5 on route: \"A\"\n[6:20:05] [Rou")
        .unwrap();
    drop(f);
    update(&mut p, &path).unwrap();
    assert_eq!(p.events.len(), 2);
    assert!(matches!(p.live()[0], Event::Route { .. }));
    // Zwift renamed the old log and started a new one.
    std::fs::write(&path, "[7:00:00] Log Time: 7:00:00 2026-12-21\n").unwrap();
    update(&mut p, &path).unwrap();
    assert!(p.events.is_empty());
    let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn route_log_refuses_cross_site_and_missing_fetch_metadata() {
    let mut headers = HeaderMap::new();
    assert!(matches!(
        timeline(Path(0), headers.clone()).await,
        Err(StatusCode::FORBIDDEN)
    ));
    headers.insert("sec-fetch-site", "cross-site".parse().unwrap());
    assert!(matches!(
        timeline(Path(0), headers.clone()).await,
        Err(StatusCode::FORBIDDEN)
    ));
    headers.insert("sec-fetch-site", "same-origin".parse().unwrap());
    assert!(
        timeline(Path(10), headers)
            .await
            .unwrap()
            .0
            .events
            .is_empty()
    );
}

#[test]
fn follows_the_most_recently_written_zwift_log_directory() {
    use std::time::{Duration, SystemTime};
    let root = std::env::temp_dir().join(format!("trainershift-route-dirs-{}", std::process::id()));
    let dir = |name: &str, age: u64| {
        let path = root.join(name);
        std::fs::create_dir_all(&path).unwrap();
        let file = File::create(path.join("Log.txt")).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(age))
            .unwrap();
        path
    };
    let legacy = dir("documents", 86_400 * 270);
    let current = dir("localappdata", 5);
    let empty = root.join("missing");
    assert_eq!(
        newest([legacy.clone(), empty.clone(), current.clone()]),
        Some(current.clone())
    );
    assert_eq!(newest([current.clone(), legacy.clone()]), Some(current));
    assert_eq!(newest([empty]), None);
    assert_eq!(newest(Vec::new()), None);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn pace_partner_drop_ins_restore_the_real_checkpoint_at_once() {
    // Real sequence: three pace partners in a row. Zwift logs the drop-in checkpoint,
    // then counts `Hit checkpoint` from 1 again starting at that point.
    let log = "[20:12:48] INFO LEVEL: [GameState] Starting Ride. {rideId: x}\r\r
[20:13:20] INFO LEVEL: [Teleport] ----DROP IN Inheriting route hash of 2128890027, decision 4, checkpoint index 121\r\r
[20:13:20] INFO LEVEL: [GameState] Changing Route. {previous:   Tempus Fugit, new:   Tempus Fugit}\r\r
[20:13:20] INFO LEVEL: [Route] RouteComputer route-set routeHash=2128890027 worldId=1 route=  Tempus Fugit\r\r
[20:13:20] INFO LEVEL: [Route] Calculating route stats for 169 CPs\r\r
[20:13:20] INFO LEVEL: [Route] Route stats: 1723130.125000cm long with 246968.937500cm leadin and 2560.000000cm ascent\r\r
[20:13:20] INFO LEVEL: [Teleport] ----DROP IN Any-point route completion anchored at drop-in checkpoint 121. Route   Tempus Fugit\r\r
[20:13:24] INFO LEVEL: [Route] Hit checkpoint 1 out of 169 on route: \"  Tempus Fugit\"\r\r
[20:13:33] INFO LEVEL: [Route] Hit checkpoint 2 out of 169 on route: \"  Tempus Fugit\"\r\r
[20:14:22] INFO LEVEL: [Teleport] ----DROP IN Inheriting route hash of 3378411990, decision 10, checkpoint index 76\r\r
[20:14:22] INFO LEVEL: [GameState] Changing Route. {previous:   Tempus Fugit, new:   Waisted 8}\r\r
[20:14:22] INFO LEVEL: [Route] RouteComputer route-set routeHash=3378411990 worldId=1 route=  Waisted 8\r\r
[20:14:22] INFO LEVEL: [Route] Calculating route stats for 278 CPs\r\r
[20:14:22] INFO LEVEL: [Route] Route stats: 3068652.250000cm long with 925.105164cm leadin and 14390.912109cm ascent\r\r
[20:14:22] INFO LEVEL: [Teleport] ----DROP IN Any-point route completion anchored at drop-in checkpoint 76. Route   Waisted 8\r\r
[20:15:21] INFO LEVEL: [Route] Hit checkpoint 1 out of 278 on route: \"  Waisted 8\"\r\r
[20:15:48] INFO LEVEL: [Route] Hit checkpoint 2 out of 278 on route: \"  Waisted 8\"\r\r
[20:15:50] INFO LEVEL: [GameState] Changing Route. {previous:   Waisted 8, new:   Ocean Lava Cliffside Loop}\r\r
[20:15:50] INFO LEVEL: [Route] RouteComputer route-set routeHash=1386460176 worldId=1 route=  Ocean Lava Cliffside Loop\r\r
[20:15:50] INFO LEVEL: [Route] Calculating route stats for 162 CPs\r\r
[20:15:50] INFO LEVEL: [Teleport] ----DROP IN Any-point route completion anchored at drop-in checkpoint 48. Route   Ocean Lava Cliffside Loop\r\r
[20:15:52] INFO LEVEL: [Route] Hit checkpoint 1 out of 162 on route: \"  Ocean Lava Cliffside Loop\"\r\r
";
    let mut p = Parser::default();
    p.feed(log.as_bytes());
    let summary: Vec<String> = p
        .events
        .iter()
        .map(|e| match e {
            Event::Route {
                name,
                checkpoints,
                start,
                ..
            } => format!("route {name} {checkpoints:?} {start}"),
            Event::Join { index, lap, .. } => format!("join {index} lap {lap}"),
            Event::Checkpoint {
                index, total, lap, ..
            } => format!("cp {index}/{total} lap {lap}"),
            Event::Off { .. } => "off".into(),
            Event::End { .. } => "end".into(),
        })
        .collect();
    assert_eq!(
        summary,
        [
            "route Tempus Fugit None true",
            "route Tempus Fugit Some(169) true",
            "join 121 lap 1",
            "cp 122/169 lap 1",
            "cp 123/169 lap 1",
            "route Waisted 8 None false",
            "route Waisted 8 Some(278) false",
            "join 76 lap 1",
            "cp 77/278 lap 1",
            "cp 78/278 lap 1",
            "route Ocean Lava Cliffside Loop None false",
            "route Ocean Lava Cliffside Loop Some(162) false",
            "join 48 lap 1",
            "cp 49/162 lap 1",
        ]
    );
    // The name-only change inherits the checkpoint count of the route it names.
    let live = p.live();
    assert!(matches!(&live[0], Event::Route { checkpoints: Some(162), .. }));
}

#[test]
fn anchored_checkpoints_wrap_at_the_finish_and_count_a_lap() {
    assert_eq!(anchored(76, 1, 278), 77);
    assert_eq!(anchored(270, 8, 278), 278);
    assert_eq!(anchored(270, 9, 278), 2);
    assert_eq!(anchored(270, 278, 278), 271);
    assert_eq!(anchored(1, 1, 2), 2);
    assert_eq!(anchored(3, 4, 1), 1);
    assert!((1..=10).contains(&anchored(u32::MAX, 5, 10)));

    let mut p = Parser::default();
    let lines = [
        "[10:00:00] [Route] RouteComputer route-set routeHash=1 worldId=1 route=Loop",
        "[10:00:00] [Route] Calculating route stats for 10 CPs",
        "[10:00:00] [Teleport] ----DROP IN Any-point route completion anchored at drop-in checkpoint 7. Route Loop",
        "[10:00:10] [Route] Hit checkpoint 1 out of 10 on route: \"Loop\"",
        "[10:00:20] [Route] Hit checkpoint 3 out of 10 on route: \"Loop\"",
        "[10:00:30] [Route] Hit checkpoint 4 out of 10 on route: \"Loop\"",
        "[10:00:40] [GameState] Ending Ride.",
        // A later ride without a drop-in uses Zwift's own numbering again.
        "[10:10:00] [GameState] Starting Ride.",
        "[10:10:00] [Route] RouteComputer route-set routeHash=1 worldId=1 route=Loop",
        "[10:10:30] [Route] Hit checkpoint 4 out of 10 on route: \"Loop\"",
    ];
    for line in lines {
        p.line(line);
    }
    let cps: Vec<_> = p
        .events
        .iter()
        .filter_map(|e| match e {
            Event::Checkpoint { index, lap, .. } => Some((*index, *lap)),
            _ => None,
        })
        .collect();
    assert_eq!(cps, [(8, 1), (10, 1), (2, 2), (4, 1)]);
    // Invalid drop-in lines are ignored.
    for bad in [
        "[10:00:00] [Teleport] ----DROP IN Any-point route completion anchored at drop-in checkpoint 0. Route Loop",
        "[10:00:00] [Teleport] ----DROP IN Any-point route completion anchored at drop-in checkpoint x. Route Loop",
        "[10:00:00] [Teleport] ----DROP IN Any-point route completion anchored at drop-in checkpoint 5",
    ] {
        assert!(event(bad).is_none(), "{bad}");
    }
}

#[test]
fn reads_the_profile_ftp_for_a_settings_suggestion() {
    let mut p = Parser::default();
    p.feed(b"[20:13:30] PacePartnerAnalytics:    profile_ftp: 256\r\r\n");
    assert_eq!(p.ftp, Some(256));
    // Later values win; implausible ones are ignored.
    p.feed(b"[21:00:00] PacePartnerAnalytics:    profile_ftp: 262\r\r\n");
    p.feed(b"[21:00:01] PacePartnerAnalytics:    profile_ftp: 0\r\r\n");
    p.feed(b"[21:00:02] PacePartnerAnalytics:    profile_ftp: 9999\r\r\n");
    p.feed(b"[21:00:03] PacePartnerAnalytics:    profile_ftp: x\r\r\n");
    assert_eq!(p.ftp, Some(262));
    assert!(p.events.is_empty());
}
