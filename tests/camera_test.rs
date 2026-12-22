use riotdroid::camera::*;
use riotdroid::config::Config;
use riotdroid::runner::{FakeRunner, Output};
use std::path::Path;

const WINDOWS_LIST: &str = "List of web cameras connected to the computer:\n\
 Camera 'DroidCam Source 3' can be specified by label as 'webcam0' or by id as '\\\\?\\root#media' and will use pixel format 'BGR3'\r\n\
 Camera 'RiotDroid Camera (Cam\u{251c}\u{ae}ra virtuelle Windows)' can be specified by label as 'webcam1' or by id as '\\\\?\\swd#vcam' and will use pixel format 'NV12'\r\n";

#[test]
fn finds_riotdroid_among_others() {
    let list = parse_webcam_list(WINDOWS_LIST);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0], ("webcam0".into(), "DroidCam Source 3".into()));
    assert_eq!(find_riotdroid_webcam(&list), Some("webcam1".into()));
}

#[test]
fn reads_old_format_too() {
    let list = parse_webcam_list(" Camera 'webcam2' is connected to device 'RiotDroid Camera' on channel 0 using pixel format 'NV12'\n");
    assert_eq!(find_riotdroid_webcam(&list), Some("webcam2".into()));
}

#[test]
fn test_camera_and_obs_are_not_ours() {
    let list = vec![
        ("webcam0".to_string(), "RiotDroid Test Camera".to_string()),
        ("webcam1".to_string(), "OBS Virtual Camera".to_string()),
    ];
    assert_eq!(find_riotdroid_webcam(&list), None);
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
            stdout: WINDOWS_LIST.to_string(),
            stderr: String::new(),
        },
    );
    assert_eq!(
        detect_webcam(&r, &cfg).unwrap(),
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
fn camera_not_yet_available_gives_no_camera_without_any_call() {
    let r = FakeRunner::new();
    assert!(prepare_camera(&r, &Config::default()).is_none());
    assert!(r.calls().is_empty());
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
