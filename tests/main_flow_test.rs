use riotdroid::camera::ActiveCamera;
use riotdroid::config::Config;
use riotdroid::flow::{needs_setup, reuse_warning, run_all_with};
use riotdroid::runner::{CommandRunner, FakeRunner, Output};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::process::Child;
use std::rc::Rc;

fn out(status: i32, stdout: &str) -> Output {
    Output {
        status,
        stdout: stdout.to_string(),
        stderr: String::new(),
    }
}

/// Configuration dont le SDK et l'appareil virtuel sont présents dans `dir`.
fn installed_cfg(dir: &Path) -> Config {
    let cfg = Config {
        sdk_dir: dir.join("sdk é"),
        ..Config::default()
    };
    let paths = riotdroid::sdk::SdkPaths::new(&cfg.sdk_dir);
    for f in [&paths.sdkmanager, &paths.emulator] {
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, "").unwrap();
    }
    let avd = riotdroid::avd::avd_dir(&cfg);
    std::fs::create_dir_all(&avd).unwrap();
    std::fs::write(avd.join("config.ini"), "").unwrap();
    std::fs::write(riotdroid::avd::avd_home(&cfg).join("riotdroid.ini"), "").unwrap();
    cfg
}

fn kill_calls(r: &FakeRunner) -> usize {
    r.calls()
        .iter()
        .filter(|(_, a)| a.iter().any(|s| s == "kill"))
        .count()
}

/// Émulateur programmé : lancé, appli installée, arrêt possible.
fn running_fake(installed: bool) -> FakeRunner {
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["devices"],
        out(0, "List of devices attached\nemulator-5554\tdevice\n"),
    );
    r.expect(
        "adb.exe",
        &["emu", "avd", "name"],
        out(0, "riotdroid\nOK\n"),
    );
    r.expect("adb.exe", &["emu", "kill"], out(0, "OK\n"));
    let pkgs = if installed {
        "package:com.riotgames.mobile.leagueconnect\n"
    } else {
        ""
    };
    r.expect("adb.exe", &["pm", "list", "packages"], out(0, pkgs));
    r.expect("adb.exe", &["monkey"], out(0, "Events injected: 1\n"));
    r
}

fn no_setup(_: &dyn CommandRunner, _: &Config) -> anyhow::Result<()> {
    panic!("setup ne devait pas être appelé");
}

#[cfg(unix)]
fn started(_: &dyn CommandRunner, _: &Config) -> anyhow::Result<Option<Child>> {
    Ok(Some(
        std::process::Command::new("sleep")
            .arg("1")
            .spawn()
            .unwrap(),
    ))
}

fn no_camera(_: &dyn CommandRunner, _: &Config) -> Option<ActiveCamera> {
    None
}

fn reused(_: &dyn CommandRunner, _: &Config) -> anyhow::Result<Option<Child>> {
    Ok(None)
}

#[test]
fn needs_setup_detects_each_missing_piece() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    assert!(!needs_setup(&cfg));
    let paths = riotdroid::sdk::SdkPaths::new(&cfg.sdk_dir);
    std::fs::remove_file(&paths.emulator).unwrap();
    assert!(needs_setup(&cfg));
    std::fs::write(&paths.emulator, "").unwrap();
    std::fs::remove_file(&paths.sdkmanager).unwrap();
    assert!(needs_setup(&cfg));
    std::fs::write(&paths.sdkmanager, "").unwrap();
    let avd_ini = riotdroid::avd::avd_home(&cfg).join("riotdroid.ini");
    std::fs::remove_file(&avd_ini).unwrap();
    assert!(needs_setup(&cfg), "riotdroid.ini absent");
    std::fs::write(&avd_ini, "").unwrap();
    let config_ini = riotdroid::avd::avd_dir(&cfg).join("config.ini");
    std::fs::remove_file(&config_ini).unwrap();
    assert!(needs_setup(&cfg), "config.ini absent");
    std::fs::write(&config_ini, "").unwrap();
    assert!(!needs_setup(&cfg));
    std::fs::remove_dir_all(riotdroid::avd::avd_dir(&cfg)).unwrap();
    assert!(needs_setup(&cfg));
}

#[test]
fn old_play_store_avd_needs_setup() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    let config_ini = riotdroid::avd::avd_dir(&cfg).join("config.ini");
    std::fs::write(
        &config_ini,
        "image.sysdir.1=system-images\\android-34\\google_apis_playstore\\x86_64\\\n",
    )
    .unwrap();
    assert!(needs_setup(&cfg));
}

#[cfg(unix)]
#[test]
fn missing_app_stops_emulator_without_window() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    let r = running_fake(false);
    let err = run_all_with(
        &r,
        &cfg,
        &|_| panic!("la fenêtre ne doit pas s'ouvrir"),
        &no_setup,
        &started,
        &no_camera,
    )
    .unwrap_err();
    assert_eq!(format!("{err:#}"), riotdroid::app::NOT_INSTALLED);
    assert_eq!(kill_calls(&r), 1);
}

#[cfg(unix)]
#[test]
fn window_error_still_stops_emulator() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    let r = running_fake(true);
    let err = run_all_with(
        &r,
        &cfg,
        &|_| Err(anyhow::anyhow!("fenêtre cassée")),
        &no_setup,
        &started,
        &no_camera,
    )
    .unwrap_err();
    assert!(err.to_string().contains("fenêtre cassée"));
    assert_eq!(kill_calls(&r), 1);
}

#[cfg(unix)]
#[test]
fn window_ok_stops_emulator_we_started() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    let r = running_fake(true);
    run_all_with(&r, &cfg, &|_| Ok(()), &no_setup, &started, &no_camera).unwrap();
    assert_eq!(kill_calls(&r), 1);
}

#[cfg(unix)]
#[test]
fn launch_error_still_stops_emulator() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["devices"],
        out(0, "List of devices attached\nemulator-5554\tdevice\n"),
    );
    r.expect(
        "adb.exe",
        &["emu", "avd", "name"],
        out(0, "riotdroid\nOK\n"),
    );
    r.expect("adb.exe", &["emu", "kill"], out(0, "OK\n"));
    r.expect(
        "adb.exe",
        &["pm", "list", "packages"],
        Output {
            status: 1,
            stdout: String::new(),
            stderr: "boum".into(),
        },
    );
    let err = run_all_with(
        &r,
        &cfg,
        &|_| panic!("la fenêtre ne doit pas s'ouvrir"),
        &no_setup,
        &started,
        &no_camera,
    )
    .unwrap_err();
    assert!(err.to_string().contains("pm list packages"), "{err:#}");
    assert_eq!(kill_calls(&r), 1);
}

#[cfg(unix)]
#[test]
fn stop_error_does_not_hide_window_error() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["pm", "list", "packages"],
        out(0, "package:com.riotgames.mobile.leagueconnect\n"),
    );
    r.expect("adb.exe", &["monkey"], out(0, ""));
    // `adb devices` non programmé : stop échoue.
    let err = run_all_with(
        &r,
        &cfg,
        &|_| Err(anyhow::anyhow!("fenêtre cassée")),
        &no_setup,
        &started,
        &no_camera,
    )
    .unwrap_err();
    assert!(err.to_string().contains("fenêtre cassée"));
}

#[test]
fn reused_emulator_is_left_running() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    let r = running_fake(true);
    run_all_with(&r, &cfg, &|_| Ok(()), &no_setup, &reused, &no_camera).unwrap();
    assert_eq!(kill_calls(&r), 0);
}

#[test]
fn missing_avd_triggers_setup_before_start() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    std::fs::remove_dir_all(riotdroid::avd::avd_dir(&cfg)).unwrap();
    let r = running_fake(true);
    let order = RefCell::new(Vec::new());
    run_all_with(
        &r,
        &cfg,
        &|_| {
            order.borrow_mut().push("window");
            Ok(())
        },
        &|_, _| {
            order.borrow_mut().push("setup");
            Ok(())
        },
        &|_, _| {
            order.borrow_mut().push("start");
            Ok(None)
        },
        &no_camera,
    )
    .unwrap();
    assert_eq!(*order.borrow(), ["setup", "start", "window"]);
}

#[test]
fn setup_error_stops_everything() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = Config {
        sdk_dir: dir.path().join("vide"),
        ..Config::default()
    };
    let r = FakeRunner::new();
    let err = run_all_with(
        &r,
        &cfg,
        &|_| panic!("pas de fenêtre"),
        &|_, _| Err(anyhow::anyhow!("setup raté")),
        &|_, _| panic!("pas de start"),
        &|_, _| panic!("pas de caméra"),
    )
    .unwrap_err();
    assert!(err.to_string().contains("setup raté"));
}

#[cfg(unix)]
#[test]
fn window_panic_still_stops_emulator() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    let r = running_fake(true);
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run_all_with(
            &r,
            &cfg,
            &|_| panic!("fenêtre en panique"),
            &no_setup,
            &started,
            &no_camera,
        )
    }));
    assert!(res.is_err());
    assert_eq!(kill_calls(&r), 1);
}

/// Caméra factice « webcam1 » : à sa libération, note combien d'`emu kill`
/// le faux exécuteur avait déjà reçus (`None` = pas encore libérée).
fn fake_camera(r: &Rc<FakeRunner>) -> (ActiveCamera, Rc<Cell<Option<usize>>>) {
    let seen = Rc::new(Cell::new(None));
    let (r, s) = (Rc::clone(r), Rc::clone(&seen));
    let cam = ActiveCamera::new(
        "webcam1".to_string(),
        Box::new(move || s.set(Some(kill_calls(&r)))),
    );
    (cam, seen)
}

#[test]
fn webcam_reaches_emulator_start() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    let r = Rc::new(running_fake(true));
    let seen_webcam = RefCell::new(None);
    let released = RefCell::new(None);
    run_all_with(
        &*r,
        &cfg,
        &|c| {
            // La fenêtre reçoit la config d'origine.
            assert_eq!(c.camera_webcam, None);
            Ok(())
        },
        &no_setup,
        &|_, c| {
            *seen_webcam.borrow_mut() = Some(c.camera_webcam.clone());
            Ok(None)
        },
        &|_, _| {
            let (cam, seen) = fake_camera(&r);
            *released.borrow_mut() = Some(seen);
            Some(cam)
        },
    )
    .unwrap();
    assert_eq!(*seen_webcam.borrow(), Some(Some("webcam1".to_string())));
    assert!(released.borrow().as_ref().unwrap().get().is_some());
}

#[test]
fn no_camera_starts_like_v1() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    let r = running_fake(true);
    let order = RefCell::new(Vec::new());
    run_all_with(
        &r,
        &cfg,
        &|_| {
            order.borrow_mut().push("window");
            Ok(())
        },
        &no_setup,
        &|_, c| {
            assert_eq!(c, &cfg, "config transmise telle quelle");
            order.borrow_mut().push("start");
            Ok(None)
        },
        &|_, _| {
            order.borrow_mut().push("camera");
            None
        },
    )
    .unwrap();
    assert_eq!(*order.borrow(), ["camera", "start", "window"]);
    assert_eq!(kill_calls(&r), 0);
}

#[test]
fn camera_is_prepared_after_setup() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    std::fs::remove_dir_all(riotdroid::avd::avd_dir(&cfg)).unwrap();
    let r = running_fake(true);
    let order = RefCell::new(Vec::new());
    run_all_with(
        &r,
        &cfg,
        &|_| Ok(()),
        &|_, _| {
            order.borrow_mut().push("setup");
            Ok(())
        },
        &|_, _| {
            order.borrow_mut().push("start");
            Ok(None)
        },
        &|_, _| {
            order.borrow_mut().push("camera");
            None
        },
    )
    .unwrap();
    assert_eq!(*order.borrow(), ["setup", "camera", "start"]);
}

#[cfg(unix)]
#[test]
fn camera_released_after_emulator_stop() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    let r = Rc::new(running_fake(true));
    let released = RefCell::new(None);
    run_all_with(&*r, &cfg, &|_| Ok(()), &no_setup, &started, &|_, _| {
        let (cam, seen) = fake_camera(&r);
        *released.borrow_mut() = Some(seen);
        Some(cam)
    })
    .unwrap();
    // Libérée une fois l'émulateur arrêté (`emu kill` déjà envoyé).
    assert_eq!(released.borrow().as_ref().unwrap().get(), Some(1));
}

#[cfg(unix)]
#[test]
fn camera_released_on_window_error() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    let r = Rc::new(running_fake(true));
    let released = RefCell::new(None);
    let err = run_all_with(
        &*r,
        &cfg,
        &|_| Err(anyhow::anyhow!("fenêtre cassée")),
        &no_setup,
        &started,
        &|_, _| {
            let (cam, seen) = fake_camera(&r);
            *released.borrow_mut() = Some(seen);
            Some(cam)
        },
    )
    .unwrap_err();
    assert!(err.to_string().contains("fenêtre cassée"));
    assert_eq!(released.borrow().as_ref().unwrap().get(), Some(1));
}

#[test]
fn camera_released_on_start_error() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    let r = Rc::new(running_fake(true));
    let released = RefCell::new(None);
    let err = run_all_with(
        &*r,
        &cfg,
        &|_| panic!("pas de fenêtre"),
        &no_setup,
        &|_, _| Err(anyhow::anyhow!("démarrage raté")),
        &|_, _| {
            let (cam, seen) = fake_camera(&r);
            *released.borrow_mut() = Some(seen);
            Some(cam)
        },
    )
    .unwrap_err();
    assert!(err.to_string().contains("démarrage raté"));
    assert_eq!(released.borrow().as_ref().unwrap().get(), Some(0));
}

#[test]
fn reused_emulator_with_camera_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    let r = Rc::new(running_fake(true));
    let released: RefCell<Option<Rc<Cell<Option<usize>>>>> = RefCell::new(None);
    run_all_with(
        &*r,
        &cfg,
        &|_| {
            // Instance OBS inutile : déjà libérée avant la fenêtre.
            assert_eq!(released.borrow().as_ref().unwrap().get(), Some(0));
            Ok(())
        },
        &no_setup,
        &reused,
        &|_, _| {
            let (cam, seen) = fake_camera(&r);
            *released.borrow_mut() = Some(seen);
            Some(cam)
        },
    )
    .unwrap();
    assert_eq!(kill_calls(&r), 0);
    assert_eq!(
        reuse_warning(true, false),
        Some("La caméra sera active au prochain démarrage de l'émulateur (`riotdroid stop` puis relance).")
    );
    assert_eq!(reuse_warning(true, true), None);
    assert_eq!(reuse_warning(false, false), None);
    assert_eq!(reuse_warning(false, true), None);
}
