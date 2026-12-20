use riotdroid::config::Config;
use riotdroid::flow::{needs_setup, run_all_with};
use riotdroid::runner::{CommandRunner, FakeRunner, Output};
use std::cell::RefCell;
use std::path::Path;
use std::process::Child;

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
    r.expect("adb.exe", &["am", "start"], out(0, "Starting\n"));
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
    let r = running_fake(false);
    run_all_with(&r, &cfg, &|_| Ok(()), &no_setup, &started).unwrap();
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
    r.expect("adb.exe", &["pm", "list", "packages"], out(0, ""));
    r.expect("adb.exe", &["am", "start"], out(0, ""));
    // `adb devices` non programmé : stop échoue.
    let err = run_all_with(
        &r,
        &cfg,
        &|_| Err(anyhow::anyhow!("fenêtre cassée")),
        &no_setup,
        &started,
    )
    .unwrap_err();
    assert!(err.to_string().contains("fenêtre cassée"));
}

#[test]
fn reused_emulator_is_left_running() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    let r = running_fake(true);
    run_all_with(&r, &cfg, &|_| Ok(()), &no_setup, &reused).unwrap();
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
        )
    }));
    assert!(res.is_err());
    assert_eq!(kill_calls(&r), 1);
}
