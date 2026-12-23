use riotdroid::camera::*;
use riotdroid::config::Config;
use riotdroid::runner::{FakeRunner, Output};
use std::io::{self, Cursor, Read};
use std::path::Path;
use std::time::{Duration, Instant};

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

fn ready(text: &str) -> Result<(), String> {
    wait_ready(
        Cursor::new(text.as_bytes().to_vec()),
        Duration::from_secs(2),
    )
}

#[test]
fn wait_ready_accepts_pret() {
    assert_eq!(ready("PRET\r\n"), Ok(()));
    assert_eq!(ready("PRET\n"), Ok(()));
}

#[test]
fn wait_ready_gives_helper_error() {
    assert_eq!(
        ready("ERREUR Windows 11 est nécessaire pour la caméra.\n"),
        Err("Windows 11 est nécessaire pour la caméra.".to_string())
    );
}

#[test]
fn wait_ready_when_helper_dies() {
    assert_eq!(
        ready(""),
        Err("L'assistant de la caméra s'est arrêté.".to_string())
    );
}

#[test]
fn wait_ready_rejects_an_unknown_line() {
    assert_eq!(
        ready("bonjour\n"),
        Err("L'assistant de la caméra ne répond pas.".to_string())
    );
}

/// Lecteur qui ne rend rien avant longtemps.
struct Silent;

impl Read for Silent {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        std::thread::sleep(Duration::from_secs(10));
        Ok(0)
    }
}

#[test]
fn wait_ready_times_out() {
    let start = Instant::now();
    assert_eq!(
        wait_ready(Silent, Duration::from_millis(100)),
        Err("L'assistant de la caméra ne répond pas.".to_string())
    );
    assert!(start.elapsed() < Duration::from_secs(2));
}

#[test]
fn zone_is_clamped() {
    for (zone, expected) in [(400, "400"), (50, "200"), (5000, "1000")] {
        let cfg = Config {
            camera_zone: zone,
            ..Config::default()
        };
        assert_eq!(helper_args(&cfg), ["--zone", expected]);
    }
}

#[test]
fn missing_install_gives_no_camera() {
    let empty = tempfile::TempDir::new().unwrap();
    let r = FakeRunner::new();
    for dir in [None, Some(empty.path())] {
        assert!(prepare_camera_with(&r, &Config::default(), dir, &|_| {}, &Instant::now).is_none());
    }
    assert!(r.calls().is_empty());
}

#[test]
fn outdated_install_gives_no_camera() {
    let dir = tempfile::TempDir::new().unwrap();
    std::fs::write(dir.path().join("RiotDroidCam.dll"), b"ancienne").unwrap();
    let r = FakeRunner::new();
    let dir = Some(dir.path());
    assert!(prepare_camera_with(&r, &Config::default(), dir, &|_| {}, &Instant::now).is_none());
    assert!(r.calls().is_empty());
}

#[cfg(unix)]
fn piped(program: &str, args: &[&str]) -> std::process::Child {
    std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap()
}

#[cfg(unix)]
#[test]
fn close_helper_closes_stdin_first() {
    // `cat` s'arrête seul dès la fin de son entrée.
    let start = Instant::now();
    close_helper(piped("cat", &[]), Duration::from_secs(10));
    assert!(start.elapsed() < Duration::from_secs(1));

    // `sleep` ignore son entrée : il est tué après l'attente.
    let child = piped("sleep", &["60"]);
    let process = Path::new("/proc").join(child.id().to_string());
    let start = Instant::now();
    close_helper(child, Duration::from_millis(300));
    assert!(start.elapsed() >= Duration::from_millis(300));
    assert!(start.elapsed() < Duration::from_secs(5));
    assert!(!process.exists());
}

/// L'émulateur ne se lance pas : la cause est donnée, sans conseiller de
/// réinstaller la caméra.
#[test]
fn listing_error_gives_its_cause() {
    let r = FakeRunner::new();
    let start = Instant::now();
    let waited = std::cell::Cell::new(Duration::ZERO);
    let sleep = |d: Duration| waited.set(waited.get() + d);
    let now = || start + waited.get();
    let text = wait_webcam(&r, &Config::default(), &sleep, &now).unwrap_err();
    assert!(
        text.starts_with("Impossible de demander ses webcams à l'émulateur : Appel non programmé"),
        "{text}"
    );
    assert!(!text.contains("camera installer"), "{text}");
    assert_eq!(waited.get(), Duration::from_secs(5));
}

#[test]
fn zone_is_sent_to_the_helper() {
    let mut out = Vec::new();
    riotdroid::camera::send_zone(&mut out, 600).unwrap();
    assert_eq!(out, b"ZONE 600\n");

    let mut out = Vec::new();
    riotdroid::camera::send_zone(&mut out, 50).unwrap();
    assert_eq!(out, b"ZONE 200\n");
}
