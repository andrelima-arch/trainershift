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
    /// `RouteComputer route-set`, logged when a route is chosen, before the lead-in.
    Route {
        time: u32,
        name: String,
        hash: u32,
        world: u16,
        /// Metres, from the following `Route stats` line.
        length: Option<f64>,
        lead: Option<f64>,
        ascent: Option<f64>,
    },
    /// Checkpoint 1 is the start line after the lead-in; the last one is the finish.
    Checkpoint {
        time: u32,
        index: u32,
        total: u32,
        name: String,
        lap: u32,
    },
    /// `Ending Ride.` or `Changing Route.`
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
            hash: hash.parse().ok()?,
            world: world.parse().ok()?,
            length: None,
            lead: None,
            ascent: None,
        });
    }
    if rest.contains("[GameState] Ending Ride.") || rest.contains("[GameState] Changing Route.") {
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
}

const MAX_EVENTS: usize = 20_000;
const LIVE_EVENTS: usize = 300;

impl Parser {
    fn line(&mut self, line: &str) {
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
        let Some(mut event) = event(line) else { return };
        match &mut event {
            Event::Route { name, .. } => {
                self.route = Some(name.clone());
                (self.lap, self.last_index) = (1, 0);
            }
            Event::Checkpoint {
                name, index, lap, ..
            } => {
                if self.route.as_deref() != Some(name.as_str()) {
                    self.route = Some(name.clone());
                    (self.lap, self.last_index) = (1, 0);
                } else if *index == 1 && self.last_index > 1 {
                    self.lap += 1;
                }
                self.last_index = *index;
                *lap = self.lap;
            }
            Event::End { .. } => {
                self.route = None;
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
            if line.contains("[Route]") || line.contains("[GameState]") {
                self.line(line);
            }
        }
    }

    /// The live view only needs the current route and its recent checkpoints.
    fn live(&self) -> Vec<Event> {
        let (head, rest) = match self
            .events
            .iter()
            .rposition(|e| !matches!(e, Event::Checkpoint { .. }))
        {
            Some(i) => (Some(&self.events[i]), &self.events[i + 1..]),
            None => (None, &self.events[..]),
        };
        head.into_iter()
            .chain(&rest[rest.len().saturating_sub(LIVE_EVENTS)..])
            .cloned()
            .collect()
    }
}

// Current Zwift builds write to %LOCALAPPDATA%\Zwift\logs; older ones used
// Documents\Zwift\Logs. Both may exist, so follow the most recent Log.txt.
fn directory() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("ZWIFTANT_ZWIFT_DIR") {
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
    Some(Timeline { modified, events })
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
            hash: 3356878261,
            world: 9,
            length: None,
            lead: None,
            ascent: None,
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
        std::env::temp_dir().join(format!("zwiftant-incremental-{}.txt", std::process::id()));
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
    let root = std::env::temp_dir().join(format!("zwiftant-route-dirs-{}", std::process::id()));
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


