use riotdroid::camera::*;
use riotdroid::config::Config;
use riotdroid::runner::{FakeRunner, Output};
use std::path::Path;

fn lines() -> &'static str {
    "List of web cameras connected to the computer:\r\n Camera 'webcam0' is connected to device 'Integrated Camera' on channel 0 using pixel format 'YUYV'\r\n Camera 'webcam1' is connected to device 'OBS Virtual Camera' on channel 1 using pixel format 'BGR4'\r\n"
}

#[test]
fn parses_webcam_lines() {
    assert_eq!(
        parse_webcam_list(lines()),
        vec![
            ("webcam0".to_string(), "Integrated Camera".to_string()),
            ("webcam1".to_string(), "OBS Virtual Camera".to_string())
        ]
    );
}

#[test]
fn finds_obs_case_insensitive() {
    let list = vec![
        ("webcam0".to_string(), "Integrated Camera".to_string()),
        ("webcam1".to_string(), "obs virtual camera".to_string()),
    ];
    assert_eq!(find_obs_webcam(&list), Some("webcam1".to_string()));
    assert_eq!(find_obs_webcam(&list[..1]), None);
}

#[test]
fn empty_list_gives_nothing() {
    assert!(parse_webcam_list("List of web cameras connected to the computer:\n").is_empty());
}

#[test]
fn detect_runs_webcam_list_with_sdk_env() {
    let cfg = Config {
        sdk_dir: Path::new("/sdk dir/é").to_path_buf(),
        ..Config::default()
    };
    let r = FakeRunner::new();
    r.expect(
        "emulator.exe",
        &["-webcam-list"],
        Output {
            status: 0,
            stdout: lines().to_string(),
            stderr: String::new(),
        },
    );
    assert_eq!(
        detect_obs_webcam(&r, &cfg).unwrap(),
        Some("webcam1".to_string())
    );
    assert_eq!(r.calls()[0].1, vec!["-webcam-list"]);
    assert!(r.run_envs()[0].iter().any(|(k, _)| k == "ANDROID_SDK_ROOT"));
}
