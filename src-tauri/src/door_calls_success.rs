//! The successful answer of the 38th call, `downloadOrUpdateJawata`, compared through `invoke` and through the door. A
//! stand-in releases host on loopback serves the release metadata and one archive, so the download succeeds without
//! reaching the network; the offline pair in `door_calls_offline` covers the failing answer.

use crate::door_calls::contract_tests::{normalised, through_door, through_invoke, world_with_releases};
use crate::release_manager::{platform_asset_token, ReleaseManager};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;

/// The archive the stand-in host serves: a gzipped tar holding `jawata-9.9.9/jawata.jar`, the one entry an install needs.
fn archive_bytes() -> Vec<u8> {
    let mut tar_bytes = Vec::new();
    {
        let mut builder = tar::Builder::new(&mut tar_bytes);
        let body = b"stand-in engine";
        let mut header = tar::Header::new_gnu();
        header.set_size(body.len() as u64);
        #[cfg(unix)]
        header.set_mode(0o644);
        header.set_cksum();
        builder.append_data(&mut header, "jawata-9.9.9/jawata.jar", &body[..]).expect("the jar entry");
        builder.finish().expect("the archive");
    }
    let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gzip.write_all(&tar_bytes).expect("gzip");
    gzip.finish().expect("gzip")
}

/// A stand-in releases host on 127.0.0.1 port 0: `GET .../releases/latest` answers the release JSON whose one asset is
/// served at `/asset`, which answers the archive. It serves on a thread of its own until the test process ends, and
/// returns the port it listens on.
fn stand_in_release_host() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
    let port = listener.local_addr().expect("its address").port();
    let archive = archive_bytes();
    let release = json!({
        "tag_name": "v9.9.9",
        "published_at": "2026-01-01T00:00:00Z",
        "assets": [{
            "name": format!("jawata-v9.9.9-{}.tar.gz", platform_asset_token()),
            "browser_download_url": format!("http://127.0.0.1:{port}/asset"),
        }],
    })
    .to_string();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut request = [0u8; 4096];
            let read = stream.read(&mut request).unwrap_or(0);
            let head = String::from_utf8_lossy(&request[..read]).to_string();
            let path = head.split_whitespace().nth(1).unwrap_or("").to_string();
            let (status, content_type, body): (&str, &str, Vec<u8>) = if path.ends_with("/releases/latest") {
                ("200 OK", "application/json", release.clone().into_bytes())
            } else if path == "/asset" {
                ("200 OK", "application/octet-stream", archive.clone())
            } else {
                ("404 Not Found", "text/plain", b"not found".to_vec())
            };
            let head = format!("HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
        }
    });
    port
}

/// The two millisecond stamps a successful download writes at the moment it runs, which differ between two runs by
/// construction: `releaseStatus.checkedAt` and `settings.lastReleaseCheck`. They are replaced by one text, for this call
/// only; every other field is compared as it is.
fn with_stamps_blanked(answer: Result<Value, String>) -> Result<Value, String> {
    answer.map(|mut value| {
        if let Some(status) = value.get_mut("releaseStatus") {
            if status.get("checkedAt").is_some() {
                status["checkedAt"] = json!("<time>");
            }
        }
        if let Some(settings) = value.get_mut("settings") {
            if settings.get("lastReleaseCheck").is_some() {
                settings["lastReleaseCheck"] = json!("<time>");
            }
        }
        value
    })
}

#[test]
fn door_success_download_or_update_jawata_answers_equal_through_invoke_and_the_door() {
    let port = stand_in_release_host();
    let base = format!("http://127.0.0.1:{port}");
    let call = "downloadOrUpdateJawata";
    let body = json!({});
    let invoke_world = world_with_releases(
        "success-invoke",
        false,
        Some(ReleaseManager::with_releases_api_base(&base).expect("a release manager")),
    );
    let door_world = world_with_releases(
        "success-door",
        false,
        Some(ReleaseManager::with_releases_api_base(&base).expect("a release manager")),
    );
    let via_invoke = with_stamps_blanked(normalised(call, through_invoke(&invoke_world, call, body.clone()), &invoke_world));
    let via_door = with_stamps_blanked(normalised(call, through_door(&door_world, call, &body), &door_world));
    assert!(via_invoke.is_ok(), "through invoke the download must succeed: {via_invoke:?}");
    assert!(via_door.is_ok(), "through the door the download must succeed: {via_door:?}");
    assert_eq!(via_invoke, via_door, "the two transports must answer equal");
}
