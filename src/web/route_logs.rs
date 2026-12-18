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

fn directory() -> Option<PathBuf> {
    std::env::var_os("ZWIFTANT_ZWIFT_DIR")
        .map(PathBuf::from)
        .map(|p| p.join("Logs"))
        .or_else(|| {
            ["USERPROFILE", "OneDrive", "OneDriveConsumer", "HOME"]
                .into_iter()
                .filter_map(std::env::var_os)
                .map(|p| PathBuf::from(p).join("Documents/Zwift/Logs"))
                .find(|p| p.join("Log.txt").is_file())
        })
}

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
    let mut file = File::open(directory()?.join(name)).ok()?;
    let info = file.metadata().ok()?;
    let modified = info
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_secs();
    let limit = if slot == 0 {
        128 * 1024
    } else {
        16 * 1024 * 1024
    };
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
