//! Read-only consumer. Never expose raw logs, paths or arbitrary file access.
use axum::{
    Json,
    extract::Path,
    http::{HeaderMap, StatusCode},
};
use serde::Serialize;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
    time::UNIX_EPOCH,
};

#[derive(Serialize, Debug, PartialEq)]
pub(super) struct Checkpoint {
    time: u32,
    index: u32,
    total: u32,
    name: String,
}

fn checkpoint(line: &str) -> Option<Checkpoint> {
    let (stamp, rest) = line.strip_prefix('[')?.split_once(']')?;
    let mut parts = stamp.split(':');
    let h: u32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let s: u32 = parts.next()?.parse().ok()?;
    let (_, text) = rest.split_once("[Route] Hit checkpoint ")?;
    let (index, text) = text.split_once(" out of ")?;
    let (total, quoted) = text.split_once(" on route: ")?;
    let name = quoted.trim().strip_prefix('"')?.strip_suffix('"')?.trim();
    let index = index.parse().ok()?;
    let total = total.parse().ok()?;
    if h >= 24
        || m >= 60
        || s >= 60
        || total == 0
        || index > total
        || name.is_empty()
        || name.len() > 160
    {
        return None;
    }
    Some(Checkpoint {
        time: h * 3600 + m * 60 + s,
        index,
        total,
        name: name.into(),
    })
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

const LIVE_TAIL: u64 = 1024 * 1024;

#[derive(Default, Serialize)]
pub(super) struct Timeline {
    modified: u64,
    points: Vec<Checkpoint>,
}

fn read(slot: u8) -> Option<Timeline> {
    let name = match slot {
        0 => "Log.txt".to_owned(),
        1..=9 => format!("Log (old {slot}).txt"),
        _ => return None,
    };
    // Recent builds can log >150 KiB between two checkpoints a few seconds apart.
    let limit = if slot == 0 {
        LIVE_TAIL
    } else {
        16 * 1024 * 1024
    };
    read_tail(&directory()?.join(name), limit)
}

fn read_tail(path: &std::path::Path, limit: u64) -> Option<Timeline> {
    let mut file = File::open(path).ok()?;
    let info = file.metadata().ok()?;
    let modified = info
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_secs();
    file.seek(SeekFrom::Start(info.len().saturating_sub(limit)))
        .ok()?;
    let mut data = Vec::new();
    file.take(limit).read_to_end(&mut data).ok()?;
    let points = String::from_utf8_lossy(&data)
        .lines()
        .filter(|line| line.contains("Hit checkpoint"))
        .filter_map(checkpoint)
        .collect();
    Some(Timeline { modified, points })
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
    let point = checkpoint(line).unwrap();
    assert_eq!(point.name, "Southern Coast Cruise");
    assert_eq!(point.time, 27185);
    for invalid in [
        line.replace("226", "0"),
        line.replace("1 out", "227 out"),
        line.replace("7:33", "25:33"),
        line.replace("[Route]", "[Other]"),
        line.replace("Cruise\"", "Cruise"),
    ] {
        assert!(checkpoint(&invalid).is_none());
    }
    assert!(read(10).is_none());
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
            .points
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

#[test]
fn live_tail_keeps_a_checkpoint_followed_by_heavy_logging() {
    let path = std::env::temp_dir().join(format!("zwiftant-live-tail-{}.txt", std::process::id()));
    let marker =
        r#"[7:33:05] [Route] Hit checkpoint 9 out of 226 on route: "Southern Coast Cruise""#;
    // ~200 KiB of unrelated lines, as seen in current Zwift logs between checkpoints.
    let filler = "[7:33:06] INFO LEVEL: [Network] verbose line\n".repeat(4_800);
    assert!(filler.len() > 160 * 1024);
    std::fs::write(&path, format!("[7:33:00] start\n{marker}\n{filler}")).unwrap();
    let live = read_tail(&path, LIVE_TAIL).unwrap();
    assert_eq!(live.points.len(), 1);
    assert_eq!(live.points[0].index, 9);
    assert!(live.modified > 0);
    // The previous 128 KiB window lost the only recent checkpoint.
    assert!(read_tail(&path, 128 * 1024).unwrap().points.is_empty());
    let _ = std::fs::remove_file(path);
}
