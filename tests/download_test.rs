use riotdroid::download::{download_verified, verify_sha256};
use riotdroid::sdk::{extract_cmdline_tools, SdkPaths};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};

const ABC_SHA: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

/// Serveur HTTP minimal : répond une fois avec `status` et `body`.
fn serve_once(status: &str, body: &'static [u8]) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let status = status.to_string();
    std::thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            let mut buf = [0u8; 2048];
            let _ = s.read(&mut buf);
            let head = format!(
                "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                status,
                body.len()
            );
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(body);
        }
    });
    format!("http://127.0.0.1:{port}/f.zip")
}

/// Serveur qui annonce 10 octets, en envoie 3 puis ferme la connexion.
fn serve_truncated() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            let mut buf = [0u8; 2048];
            let _ = s.read(&mut buf);
            let _ = s.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\nabc",
            );
        }
    });
    format!("http://127.0.0.1:{port}/f.zip")
}

fn part_of(dest: &Path) -> PathBuf {
    let mut o = dest.as_os_str().to_owned();
    o.push(".part");
    PathBuf::from(o)
}

#[test]
fn sha256_ok_and_case_insensitive() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("a.txt");
    std::fs::write(&f, "abc").unwrap();
    assert!(verify_sha256(&f, &ABC_SHA.to_uppercase()).unwrap());
    assert!(verify_sha256(&f, ABC_SHA).unwrap());
    assert!(!verify_sha256(&f, "00").unwrap());
}

#[test]
fn download_ok_reports_progress() {
    let url = serve_once("200 OK", b"abc");
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("out.zip");
    let mut calls: Vec<(u64, Option<u64>)> = vec![];
    download_verified(&url, &dest, ABC_SHA, &mut |d, t| calls.push((d, t))).unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), b"abc");
    assert!(!part_of(&dest).exists());
    assert_eq!(calls.last(), Some(&(3, Some(3))));
}

#[test]
fn bad_hash_removes_part_and_errors() {
    let url = serve_once("200 OK", b"abc");
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("out.zip");
    let err = download_verified(&url, &dest, &"0".repeat(64), &mut |_, _| {}).unwrap_err();
    assert!(err.to_string().contains("Téléchargement corrompu"), "{err}");
    assert!(!dest.exists());
    assert!(!part_of(&dest).exists());
}

#[test]
fn http_error_status_is_error_and_leaves_nothing() {
    let url = serve_once("404 Not Found", b"nope");
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("out.zip");
    let err = download_verified(&url, &dest, ABC_SHA, &mut |_, _| {}).unwrap_err();
    assert!(err.to_string().contains("404"), "{err}");
    assert!(!dest.exists());
    assert!(!part_of(&dest).exists());
}

#[test]
fn interrupted_download_leaves_nothing() {
    let url = serve_truncated();
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("out.zip");
    assert!(download_verified(&url, &dest, ABC_SHA, &mut |_, _| {}).is_err());
    assert!(!dest.exists());
    assert!(!part_of(&dest).exists());
}

#[test]
fn stale_part_file_is_replaced() {
    let url = serve_once("200 OK", b"abc");
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("out.zip");
    std::fs::write(part_of(&dest), "zzz").unwrap();
    download_verified(&url, &dest, ABC_SHA, &mut |_, _| {}).unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), b"abc");
    assert!(!part_of(&dest).exists());
}

fn make_zip(path: &Path, entries: &[(&str, &str)]) {
    let f = std::fs::File::create(path).unwrap();
    let mut w = zip::ZipWriter::new(f);
    let opts = zip::write::SimpleFileOptions::default();
    for (name, content) in entries {
        w.start_file(*name, opts).unwrap();
        w.write_all(content.as_bytes()).unwrap();
    }
    w.finish().unwrap();
}

#[test]
fn extract_moves_root_into_latest() {
    let dir = tempfile::tempdir().unwrap();
    let z = dir.path().join("t.zip");
    make_zip(
        &z,
        &[
            ("cmdline-tools/bin/sdkmanager.bat", "@echo"),
            ("cmdline-tools/lib/x.jar", "j"),
        ],
    );
    let sdk = dir.path().join("sdk dir é");
    extract_cmdline_tools(&z, &sdk).unwrap();
    assert!(sdk
        .join("cmdline-tools/latest/bin/sdkmanager.bat")
        .is_file());
    assert!(sdk.join("cmdline-tools/latest/lib/x.jar").is_file());
}

#[test]
fn extract_replaces_existing_latest() {
    let dir = tempfile::tempdir().unwrap();
    let z = dir.path().join("t.zip");
    make_zip(&z, &[("cmdline-tools/bin/sdkmanager.bat", "n")]);
    let sdk = dir.path().join("sdk");
    let old = sdk.join("cmdline-tools/latest");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("old.txt"), "o").unwrap();
    extract_cmdline_tools(&z, &sdk).unwrap();
    assert!(!old.join("old.txt").exists());
    assert!(old.join("bin/sdkmanager.bat").is_file());
    assert!(!sdk.join("cmdline-tools/latest-old").exists());
    let names: Vec<_> = std::fs::read_dir(sdk.join("cmdline-tools"))
        .unwrap()
        .collect();
    assert_eq!(names.len(), 1, "pas de dossier temporaire restant");
}

#[test]
fn extract_without_sdkmanager_keeps_old_latest() {
    let dir = tempfile::tempdir().unwrap();
    let z = dir.path().join("t.zip");
    make_zip(&z, &[("cmdline-tools/lib/x.jar", "j")]);
    let sdk = dir.path().join("sdk");
    let old = sdk.join("cmdline-tools/latest");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("old.txt"), "o").unwrap();
    let err = extract_cmdline_tools(&z, &sdk).unwrap_err();
    assert!(
        err.to_string()
            .contains("Archive des outils Android invalide (sdkmanager.bat absent)"),
        "{err}"
    );
    assert!(old.join("old.txt").is_file());
    let names: Vec<_> = std::fs::read_dir(sdk.join("cmdline-tools"))
        .unwrap()
        .collect();
    assert_eq!(names.len(), 1, "pas de dossier temporaire restant");
}

#[test]
fn extract_rejects_zip_slip() {
    let dir = tempfile::tempdir().unwrap();
    let z = dir.path().join("t.zip");
    make_zip(&z, &[("cmdline-tools/ok.txt", "a"), ("../evil.txt", "x")]);
    let sdk = dir.path().join("sdk");
    assert!(extract_cmdline_tools(&z, &sdk).is_err());
    assert!(!dir.path().join("evil.txt").exists());
    assert!(!sdk.join("cmdline-tools/latest").exists());
}

#[test]
fn extract_rejects_entry_outside_cmdline_tools() {
    let dir = tempfile::tempdir().unwrap();
    let z = dir.path().join("t.zip");
    make_zip(&z, &[("cmdline-tools/ok.txt", "a"), ("other/b.txt", "b")]);
    let sdk = dir.path().join("sdk");
    assert!(extract_cmdline_tools(&z, &sdk).is_err());
    assert!(!sdk.join("cmdline-tools/latest").exists());
}

#[test]
fn sdk_paths_layout() {
    let p = SdkPaths::new(Path::new("C:/x"));
    assert!(p.adb.ends_with("platform-tools/adb.exe"));
    assert!(p.emulator.ends_with("emulator/emulator.exe"));
    assert!(p
        .sdkmanager
        .ends_with("cmdline-tools/latest/bin/sdkmanager.bat"));
    assert!(p
        .avdmanager
        .ends_with("cmdline-tools/latest/bin/avdmanager.bat"));
}
