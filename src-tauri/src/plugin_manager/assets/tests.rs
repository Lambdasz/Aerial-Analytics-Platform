use std::io::{Cursor, Read};
use std::sync::atomic::AtomicBool;

use sha2::{Digest, Sha256};

use super::core::{plan_statuses, url_host, validate_assets, verify_download};
use super::download_io::{download_with, DownloadOutcome, Fetched};
use crate::plugin_manager::models::PluginAsset;

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn asset(path: &str, data: &[u8]) -> PluginAsset {
    PluginAsset {
        path: path.to_string(),
        url: format!("https://example.org/{path}"),
        mirrors: Vec::new(),
        sha256: sha(data),
        size_bytes: data.len() as u64,
        description: None,
    }
}

#[test]
fn valid_assets_pass() {
    let list = [asset("models/a.onnx", b"aaa"), asset("models/b.bin", b"bb")];
    assert_eq!(validate_assets(&list), Ok(()));
}

#[test]
fn unsafe_or_malformed_assets_are_rejected() {
    let good = asset("models/a.onnx", b"aaa");
    let cases = [
        PluginAsset {
            path: "../escape.onnx".into(),
            ..good.clone()
        },
        PluginAsset {
            path: "/etc/passwd".into(),
            ..good.clone()
        },
        PluginAsset {
            path: "plugin.yaml".into(),
            ..good.clone()
        },
        PluginAsset {
            path: "".into(),
            ..good.clone()
        },
        PluginAsset {
            url: "http://example.org/a".into(),
            ..good.clone()
        },
        PluginAsset {
            url: "https:///a".into(),
            ..good.clone()
        },
        PluginAsset {
            sha256: "ABC".into(),
            ..good.clone()
        },
        PluginAsset {
            sha256: good.sha256.to_uppercase(),
            ..good.clone()
        },
        PluginAsset {
            size_bytes: 0,
            ..good.clone()
        },
    ];
    for case in cases {
        assert!(
            validate_assets(std::slice::from_ref(&case)).is_err(),
            "{case:?}"
        );
    }
    assert!(
        validate_assets(&[good.clone(), good]).is_err(),
        "duplicate path"
    );
}

#[test]
fn host_is_taken_from_https_urls_only() {
    assert_eq!(
        url_host("https://github.com/o/r/releases/download/v1/m.onnx").as_deref(),
        Some("github.com")
    );
    assert_eq!(
        url_host("https://user@Example.org:8443/x").as_deref(),
        Some("example.org")
    );
    assert_eq!(url_host("http://example.org/x"), None);
    assert_eq!(url_host("https://"), None);
}

#[test]
fn status_needs_the_exact_size() {
    let list = [asset("a.bin", b"1234"), asset("b.bin", b"12")];
    let statuses = plan_statuses(&list, |a| (a.path == "a.bin").then_some(4));
    assert!(statuses[0].present);
    assert!(!statuses[1].present);
    assert_eq!(statuses[0].host, "example.org");

    let short = plan_statuses(&list[..1], |_| Some(3));
    assert!(!short[0].present, "a truncated file is not present");
}

#[test]
fn verify_checks_size_then_hash() {
    let a = asset("a.bin", b"data");
    assert_eq!(verify_download(&a, 4, &sha(b"data")), Ok(()));
    assert!(verify_download(&a, 3, &sha(b"data")).is_err());
    assert!(verify_download(&a, 4, &sha(b"nope")).is_err());
}

/// Serves `data` and honours `Range` requests, like a normal HTTP server.
fn serve(data: &'static [u8]) -> impl Fn(&str, u64) -> Result<Fetched, String> {
    move |_, offset| {
        let rest = data[offset as usize..].to_vec();
        Ok(Fetched {
            reader: Box::new(Cursor::new(rest)) as Box<dyn Read>,
            resumed: offset > 0,
        })
    }
}

/// A reader that yields `data`, then fails like a dropped connection.
struct BreaksAfter(Cursor<Vec<u8>>);

impl Read for BreaksAfter {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self.0.read(buf)? {
            0 => Err(std::io::Error::new(
                std::io::ErrorKind::ConnectionReset,
                "connection reset",
            )),
            n => Ok(n),
        }
    }
}

#[test]
fn download_stores_verified_files_and_skips_present_ones() {
    let root = tempfile::tempdir().unwrap();
    let data: &'static [u8] = b"weights-bytes";
    let list = [asset("models/w.onnx", data)];
    let cancel = AtomicBool::new(false);
    let mut seen = Vec::new();

    let outcome = download_with(root.path(), "p", &list, &cancel, serve(data), |d, t| {
        seen.push((d, t))
    })
    .unwrap();
    assert_eq!(outcome, DownloadOutcome::Done { files: 1 });
    let stored = root.path().join("p/models/w.onnx");
    assert_eq!(std::fs::read(&stored).unwrap(), data);
    assert!(!root.path().join("p/models/w.onnx.part").exists());
    assert_eq!(seen.last(), Some(&(data.len() as u64, data.len() as u64)));

    // Already there: nothing is fetched again.
    let again = download_with(
        root.path(),
        "p",
        &list,
        &cancel,
        |_, _| Err("fetched".into()),
        |_, _| {},
    )
    .unwrap();
    assert_eq!(again, DownloadOutcome::Done { files: 0 });
}

#[test]
fn a_corrupt_download_is_not_kept() {
    let root = tempfile::tempdir().unwrap();
    let list = [asset("w.bin", b"expected!")];
    let cancel = AtomicBool::new(false);

    let wrong = download_with(
        root.path(),
        "p",
        &list,
        &cancel,
        serve(b"different"),
        |_, _| {},
    );
    assert!(wrong.unwrap_err().contains("SHA-256"));
    let too_long = download_with(
        root.path(),
        "p",
        &list,
        &cancel,
        serve(b"expected! and more"),
        |_, _| {},
    );
    assert!(too_long.unwrap_err().contains("more than"));
    assert!(!root.path().join("p/w.bin").exists());
    assert!(!root.path().join("p/w.bin.part").exists());
}

#[test]
fn a_cancelled_download_keeps_its_partial_file() {
    let root = tempfile::tempdir().unwrap();
    let list = [asset("w.bin", b"data")];
    let cancel = AtomicBool::new(true);
    let outcome =
        download_with(root.path(), "p", &list, &cancel, serve(b"data"), |_, _| {}).unwrap();
    assert_eq!(outcome, DownloadOutcome::Cancelled);
    assert!(!root.path().join("p/w.bin").exists());
}

#[test]
fn a_broken_download_resumes_where_it_stopped() {
    let root = tempfile::tempdir().unwrap();
    let data: &'static [u8] = b"0123456789abcdefghij";
    let list = [asset("w.bin", data)];
    let cancel = AtomicBool::new(false);

    // First attempt: the connection drops after 8 bytes.
    let broken = |_: &str, _: u64| {
        Ok(Fetched {
            reader: Box::new(BreaksAfter(Cursor::new(data[..8].to_vec()))) as Box<dyn Read>,
            resumed: false,
        })
    };
    let first = download_with(root.path(), "p", &list, &cancel, broken, |_, _| {});
    assert!(first.unwrap_err().contains("connection reset"));
    let part = root.path().join("p/w.bin.part");
    assert_eq!(std::fs::read(&part).unwrap(), &data[..8]);

    // Second attempt asks for the rest only and still checks the whole file.
    let offsets = std::cell::RefCell::new(Vec::new());
    let second = download_with(
        root.path(),
        "p",
        &list,
        &cancel,
        |url, offset| {
            offsets.borrow_mut().push(offset);
            serve(data)(url, offset)
        },
        |_, _| {},
    )
    .unwrap();
    assert_eq!(second, DownloadOutcome::Done { files: 1 });
    assert_eq!(offsets.into_inner(), vec![8]);
    assert_eq!(std::fs::read(root.path().join("p/w.bin")).unwrap(), data);
    assert!(!part.exists());
}

#[test]
fn a_server_ignoring_the_range_starts_over() {
    let root = tempfile::tempdir().unwrap();
    let data: &'static [u8] = b"0123456789";
    let list = [asset("w.bin", data)];
    std::fs::create_dir_all(root.path().join("p")).unwrap();
    std::fs::write(root.path().join("p/w.bin.part"), b"01234").unwrap();
    let whole = |_: &str, _: u64| {
        Ok(Fetched {
            reader: Box::new(Cursor::new(data.to_vec())) as Box<dyn Read>,
            resumed: false,
        })
    };
    let cancel = AtomicBool::new(false);
    let outcome = download_with(root.path(), "p", &list, &cancel, whole, |_, _| {}).unwrap();
    assert_eq!(outcome, DownloadOutcome::Done { files: 1 });
    assert_eq!(std::fs::read(root.path().join("p/w.bin")).unwrap(), data);
}

#[test]
fn a_mirror_is_used_when_the_main_url_fails() {
    let root = tempfile::tempdir().unwrap();
    let data: &'static [u8] = b"model";
    let mut a = asset("w.bin", data);
    a.mirrors = vec!["https://mirror.example.net/w.bin".to_string()];
    let cancel = AtomicBool::new(false);
    let outcome = download_with(
        root.path(),
        "p",
        &[a],
        &cancel,
        |url, offset| {
            if url.contains("mirror") {
                serve(data)(url, offset)
            } else {
                Err(format!("{url}: http status: 404"))
            }
        },
        |_, _| {},
    )
    .unwrap();
    assert_eq!(outcome, DownloadOutcome::Done { files: 1 });
    assert_eq!(std::fs::read(root.path().join("p/w.bin")).unwrap(), data);
}

#[test]
fn every_source_failing_reports_each_error() {
    let root = tempfile::tempdir().unwrap();
    let mut a = asset("w.bin", b"model");
    a.mirrors = vec!["https://mirror.example.net/w.bin".to_string()];
    let cancel = AtomicBool::new(false);
    let err = download_with(
        root.path(),
        "p",
        &[a],
        &cancel,
        |url, _| Err(format!("{url}: down")),
        |_, _| {},
    )
    .unwrap_err();
    assert!(
        err.contains("example.org") && err.contains("mirror.example.net"),
        "{err}"
    );
}

#[test]
fn http_mirrors_are_rejected() {
    let mut a = asset("w.bin", b"model");
    a.mirrors = vec!["http://mirror.example.net/w.bin".to_string()];
    assert!(validate_assets(&[a]).is_err());
}
