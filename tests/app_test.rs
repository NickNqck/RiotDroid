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
    assert_eq!(launch(&r, &cfg()).unwrap(), Launched::App);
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
fn missing_opens_play_store() {
    let r = FakeRunner::new();
    expect_list(&r, "");
    r.expect("adb.exe", &["am", "start"], out(0, "Starting: Intent", ""));
    assert_eq!(launch(&r, &cfg()).unwrap(), Launched::PlayStore);
    let calls = texts(&r);
    assert_eq!(
        calls[1],
        [
            "-s",
            "emulator-5554",
            "shell",
            "am",
            "start",
            "-a",
            "android.intent.action.VIEW",
            "-d",
            &format!("market://details?id={PKG}")
        ]
    );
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
fn am_start_failure_is_an_error_with_stderr() {
    let r = FakeRunner::new();
    expect_list(&r, "");
    r.expect(
        "adb.exe",
        &["am", "start"],
        out(255, "", "Activity not found"),
    );
    let e = launch(&r, &cfg()).unwrap_err().to_string();
    assert!(e.contains("Activity not found"), "{e}");
}

#[test]
fn play_store_message_is_exact() {
    assert_eq!(
        PLAY_STORE_MESSAGE,
        "Riot Mobile n'est pas encore installée : connecte-toi à Google dans la fenêtre puis installe-la depuis le Play Store. Elle s'ouvrira directement les fois suivantes."
    );
}
