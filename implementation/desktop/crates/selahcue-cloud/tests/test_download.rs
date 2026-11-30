//! `ReqwestTransport::download_to` (the signed updater's installer download, FR-155): streams the
//! body, refuses a redirect without following it, and refuses a body over the cap.

#![cfg(feature = "http")]
#![allow(clippy::unwrap_used)]

use selahcue_cloud::transport::ReqwestTransport;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Serves `/body` (a 300 000-byte body) and `/redirect` (302 to `/body`). Records request paths.
fn serve() -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let paths = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&paths);
    std::thread::spawn(move || {
        let until = Instant::now() + Duration::from_secs(20);
        let mut served = 0;
        while served < 10 && Instant::now() < until {
            let Ok((mut s, _)) = listener.accept() else {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            };
            served += 1;
            s.set_nonblocking(false).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap_or(0);
            let head = String::from_utf8_lossy(&buf[..n]).into_owned();
            let path = head.split_whitespace().nth(1).unwrap_or("").to_string();
            recorded.lock().unwrap().push(path.clone());
            if path == "/redirect" {
                let _ = s.write_all(
                    b"HTTP/1.1 302 Found\r\nlocation: /body\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                );
            } else {
                let body = vec![b'x'; 300_000];
                let _ = s.write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                        body.len()
                    )
                    .as_bytes(),
                );
                let _ = s.write_all(&body);
            }
        }
    });
    (port, paths)
}

fn loopback_unproxied() -> bool {
    let set = |n: &str| std::env::var(n).ok().is_some_and(|v| !v.trim().is_empty());
    !["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"]
        .iter()
        .any(|n| set(n))
        || ["NO_PROXY", "no_proxy"].iter().any(|n| {
            std::env::var(n)
                .ok()
                .is_some_and(|v| v.contains("127.0.0.1") || v.contains("localhost"))
        })
}

#[test]
fn streams_the_body_refuses_redirects_and_refuses_an_over_cap_body() {
    if !loopback_unproxied() {
        eprintln!("skipped: an HTTP proxy is configured without a loopback bypass");
        return;
    }
    let (port, paths) = serve();
    let t = ReqwestTransport::new_for_loopback_tests().unwrap();
    let budget = Duration::from_secs(10);

    let mut out = Vec::new();
    let n = t
        .download_to(
            &format!("http://127.0.0.1:{port}/body"),
            &mut out,
            300_000,
            budget,
        )
        .unwrap();
    assert_eq!(n, 300_000);
    assert_eq!(out.len(), 300_000);

    let mut out = Vec::new();
    let err = t
        .download_to(
            &format!("http://127.0.0.1:{port}/redirect"),
            &mut out,
            300_000,
            budget,
        )
        .unwrap_err();
    assert!(err.0.contains("302"), "{err}");
    assert!(out.is_empty());

    let mut out = Vec::new();
    let err = t
        .download_to(
            &format!("http://127.0.0.1:{port}/body"),
            &mut out,
            299_999,
            budget,
        )
        .unwrap_err();
    assert!(err.0.contains("cap"), "{err}");

    let seen = paths.lock().unwrap().clone();
    assert_eq!(
        seen,
        vec!["/body", "/redirect", "/body"],
        "the redirect target was never requested"
    );
}

#[test]
fn production_transport_refuses_plain_http() {
    let t = ReqwestTransport::new().unwrap();
    let mut out = Vec::new();
    assert!(t
        .download_to("http://127.0.0.1:9/x", &mut out, 10, Duration::from_secs(1))
        .is_err());
}
