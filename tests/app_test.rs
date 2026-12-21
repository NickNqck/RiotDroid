use riotdroid::app::*;
use riotdroid::config::Config;
use riotdroid::runner::{FakeRunner, Output};
use std::path::Path;

const PKG: &str = "com.riotgames.mobile.leagueconnect";

fn out(status: i32, stdout: &str, stderr: &str) -> Output {
    Output {
        status,
        stdout: stdout.to_string(),
        stderr: stderr.to_string(),
    }
}

fn cfg() -> Config {
    Config {
        sdk_dir: Path::new("/sdk dir/é").to_path_buf(),
        ..Config::default()
    }
}

fn texts(r: &FakeRunner) -> Vec<Vec<String>> {
    r.calls()
        .iter()
        .map(|(_, a)| a.iter().map(|s| s.to_string_lossy().into_owned()).collect())
        .collect()
}

fn expect_list(r: &FakeRunner, stdout: &str) {
    r.expect(
        "adb.exe",
        &["pm", "list", "packages", PKG],
        out(0, stdout, ""),
    );
}

#[test]
fn exact_package_match() {
    let r = FakeRunner::new();
    expect_list(&r, &format!("package:{PKG}.beta\r\n"));
    assert!(!is_installed(&r, &cfg()).unwrap());
    assert_eq!(
        texts(&r)[0],
        [
            "-s",
            "emulator-5554",
            "shell",
            "pm",
            "list",
            "packages",
            PKG
        ]
    );
}

#[test]
fn exact_package_match_accepts_crlf_and_other_lines() {
    let r = FakeRunner::new();
    expect_list(&r, &format!("package:other\r\npackage:{PKG}\r\n"));
    assert!(is_installed(&r, &cfg()).unwrap());
}

#[test]
fn empty_output_means_not_installed() {
    let r = FakeRunner::new();
    expect_list(&r, "");
    assert!(!is_installed(&r, &cfg()).unwrap());
}

#[test]
fn list_failure_is_an_error() {
    let r = FakeRunner::new();
    r.expect("adb.exe", &["pm"], out(1, "", "device offline"));
    let e = is_installed(&r, &cfg()).unwrap_err().to_string();
    assert!(e.contains("device offline"), "{e}");
}

#[test]
fn installed_launches_app() {
    let r = FakeRunner::new();
    expect_list(&r, &format!("package:{PKG}\n"));
    r.expect(
        "adb.exe",
        &["monkey", "-p", PKG],
        out(0, "Events injected: 1", ""),
    );
    launch(&r, &cfg()).unwrap();
    let calls = texts(&r);
    assert_eq!(
        calls[1],
        [
            "-s",
            "emulator-5554",
            "shell",
            "monkey",
            "-p",
            PKG,
            "-c",
            "android.intent.category.LAUNCHER",
            "1"
        ]
    );
}

#[test]
fn missing_app_is_an_error_with_install_hint() {
    let r = FakeRunner::new();
    expect_list(&r, "");
    let e = format!("{:#}", launch(&r, &cfg()).unwrap_err());
    assert_eq!(e, NOT_INSTALLED);
    assert!(e.contains("riotdroid install"), "{e}");
    assert_eq!(r.calls().len(), 1);
    assert!(!texts(&r).iter().flatten().any(|a| a.contains("market://")));
}

#[test]
fn monkey_failure_is_an_error_with_stderr() {
    let r = FakeRunner::new();
    expect_list(&r, &format!("package:{PKG}\n"));
    r.expect("adb.exe", &["monkey"], out(1, "", "monkey aborted"));
    let e = launch(&r, &cfg()).unwrap_err().to_string();
    assert!(e.contains("monkey aborted"), "{e}");
}

#[test]
fn not_installed_message_is_exact() {
    assert_eq!(
        NOT_INSTALLED,
        "Riot Mobile n'est pas installé dans l'émulateur. Télécharge-le (.apk, .xapk ou .apkm) puis lance `riotdroid install <fichier>`."
    );
}
