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

#[test]
fn active_camera_releases_once() {
    use std::cell::Cell;
    use std::rc::Rc;
    let count = Rc::new(Cell::new(0));
    let c = Rc::clone(&count);
    let cam = ActiveCamera::new("webcam1".to_string(), Box::new(move || c.set(c.get() + 1)));
    assert_eq!(cam.webcam, "webcam1");
    assert_eq!(count.get(), 0);
    drop(cam);
    assert_eq!(count.get(), 1);
}

#[test]
fn camera_off_does_nothing() {
    let cfg = Config {
        camera: false,
        ..Config::default()
    };
    let r = FakeRunner::new();
    assert!(prepare_camera(&r, &cfg).is_none());
    assert!(r.calls().is_empty());
}

#[test]
fn missing_obs_gives_no_camera_without_any_call() {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = Config {
        obs_path: tmp.path().join("absent é").join("obs64.exe"),
        ..Config::default()
    };
    let r = FakeRunner::new();
    assert!(prepare_camera(&r, &cfg).is_none());
    assert!(r.calls().is_empty(), "ni OBS ni PowerShell lancés");
    assert!(r.spawn_in_cwds().is_empty());
}

/// Seul test qui touche la caméra globale (partagée entre les tests).
#[test]
fn global_release_closes_only_once() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    let closes = Arc::new(AtomicUsize::new(0));
    let c = Arc::clone(&closes);
    register_active_camera(Box::new(move || {
        c.fetch_add(1, Ordering::SeqCst);
    }));
    // Garde normal puis Ctrl+C : un seul chemin, une seule fermeture.
    let cam = ActiveCamera::new("webcam1".to_string(), Box::new(release_active_camera));
    drop(cam);
    assert_eq!(closes.load(Ordering::SeqCst), 1);
    release_active_camera();
    release_active_camera();
    assert_eq!(closes.load(Ordering::SeqCst), 1);
}
