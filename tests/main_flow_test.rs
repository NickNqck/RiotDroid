use riotdroid::accounts::Account;
use riotdroid::camera::ActiveCamera;
use riotdroid::config::Config;
use riotdroid::flow::{needs_setup, ready_text, reuse_warning, run_all_with, Hooks, StartFn};
use riotdroid::menu::Selection;
use riotdroid::prerequis::Ready;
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

/// Lancements de Riot Mobile.
fn launch_calls(r: &FakeRunner) -> usize {
    r.calls()
        .iter()
        .filter(|(_, a)| a.iter().any(|s| s == "monkey"))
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
    // Activité non résolue : le lancement retombe sur `monkey`.
    r.expect(
        "adb.exe",
        &["resolve-activity"],
        out(0, "No activity found\n"),
    );
    r.expect("adb.exe", &["monkey"], out(0, "Events injected: 1\n"));
    r
}

fn no_setup(_: &dyn CommandRunner, _: &Config) -> anyhow::Result<Ready> {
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

fn main_account() -> Account {
    Account::new("Main".to_string(), 10)
}

fn main_sel() -> Selection {
    Selection::Existing(main_account())
}

fn choose_main() -> Option<Selection> {
    Some(main_sel())
}

/// Le compte « Main » choisi dès qu'Android est prêt.
fn hooks<'a>(
    window: &'a dyn Fn(&Config) -> anyhow::Result<()>,
    closing: &'a dyn Fn(),
) -> Hooks<'a> {
    Hooks {
        starting: &|| {},
        choose: &choose_main,
        closed: &|| false,
        window,
        closing,
    }
}

/// Ouverture de compte factice : rend toujours le compte « Main ».
fn fake_enter(_: &dyn CommandRunner, _: &Config, _: &Selection) -> anyhow::Result<Account> {
    Ok(main_account())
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
        &hooks(&|_| panic!("la fenêtre ne doit pas s'ouvrir"), &|| {}),
        &no_setup,
        &started,
        &no_camera,
        &fake_enter,
    )
    .unwrap_err();
    assert_eq!(format!("{err:#}"), riotdroid::app::NOT_INSTALLED);
    assert_eq!(kill_calls(&r), 1);
}

#[cfg(unix)]
#[test]
fn refused_account_remembers_the_missing_app() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    riotdroid::app::remember(&cfg, true);
    let r = running_fake(true);
    run_all_with(
        &r,
        &cfg,
        &hooks(&|_| panic!("la fenêtre ne doit pas s'ouvrir"), &|| {}),
        &no_setup,
        &started,
        &no_camera,
        &|_, _, _| Err(anyhow::anyhow!(riotdroid::app::NOT_INSTALLED)),
    )
    .unwrap_err();
    assert_eq!(riotdroid::app::remembered(&cfg), Some(false));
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
        &hooks(&|_| Err(anyhow::anyhow!("fenêtre cassée")), &|| {}),
        &no_setup,
        &started,
        &no_camera,
        &fake_enter,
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
    run_all_with(
        &r,
        &cfg,
        &hooks(&|_| Ok(()), &|| {}),
        &no_setup,
        &started,
        &no_camera,
        &fake_enter,
    )
    .unwrap();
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
        &hooks(&|_| panic!("la fenêtre ne doit pas s'ouvrir"), &|| {}),
        &no_setup,
        &started,
        &no_camera,
        &fake_enter,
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
    r.expect(
        "adb.exe",
        &["resolve-activity"],
        out(0, "No activity found\n"),
    );
    r.expect("adb.exe", &["monkey"], out(0, ""));
    // `adb devices` non programmé : stop échoue.
    let err = run_all_with(
        &r,
        &cfg,
        &hooks(&|_| Err(anyhow::anyhow!("fenêtre cassée")), &|| {}),
        &no_setup,
        &started,
        &no_camera,
        &fake_enter,
    )
    .unwrap_err();
    assert!(err.to_string().contains("fenêtre cassée"));
}

#[test]
fn reused_emulator_is_left_running() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    let r = running_fake(true);
    run_all_with(
        &r,
        &cfg,
        &hooks(&|_| Ok(()), &|| {}),
        &no_setup,
        &reused,
        &no_camera,
        &fake_enter,
    )
    .unwrap();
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
        &hooks(
            &|_| {
                order.borrow_mut().push("window");
                Ok(())
            },
            &|| {},
        ),
        &|_, _| {
            order.borrow_mut().push("setup");
            Ok(Ready::Continue)
        },
        &|_, _| {
            order.borrow_mut().push("start");
            Ok(None)
        },
        &no_camera,
        &fake_enter,
    )
    .unwrap();
    assert_eq!(*order.borrow(), ["setup", "start", "window"]);
}

#[test]
fn reboot_request_stops_before_start() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    let r = FakeRunner::new();
    std::fs::remove_dir_all(riotdroid::avd::avd_dir(&cfg)).unwrap();
    let ready = run_all_with(
        &r,
        &cfg,
        &hooks(&|_| panic!("pas de fenêtre"), &|| {}),
        &|_, _| Ok(Ready::Reboot),
        &|_, _| panic!("pas de start"),
        &|_, _| panic!("pas de caméra"),
        &fake_enter,
    )
    .unwrap();
    assert_eq!(ready, Ready::Reboot);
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
        &hooks(&|_| panic!("pas de fenêtre"), &|| {}),
        &|_, _| Err(anyhow::anyhow!("setup raté")),
        &|_, _| panic!("pas de start"),
        &|_, _| panic!("pas de caméra"),
        &fake_enter,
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
            &hooks(&|_| panic!("fenêtre en panique"), &|| {}),
            &no_setup,
            &started,
            &no_camera,
            &fake_enter,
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
        &hooks(
            &|c| {
                // La fenêtre reçoit la config d'origine.
                assert_eq!(c.camera_webcam, None);
                Ok(())
            },
            &|| {},
        ),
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
        &fake_enter,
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
        &hooks(
            &|_| {
                order.borrow_mut().push("window");
                Ok(())
            },
            &|| {},
        ),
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
        &fake_enter,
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
        &hooks(&|_| Ok(()), &|| {}),
        &|_, _| {
            order.borrow_mut().push("setup");
            Ok(Ready::Continue)
        },
        &|_, _| {
            order.borrow_mut().push("start");
            Ok(None)
        },
        &|_, _| {
            order.borrow_mut().push("camera");
            None
        },
        &fake_enter,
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
    run_all_with(
        &*r,
        &cfg,
        &hooks(&|_| Ok(()), &|| {}),
        &no_setup,
        &started,
        &|_, _| {
            let (cam, seen) = fake_camera(&r);
            *released.borrow_mut() = Some(seen);
            Some(cam)
        },
        &fake_enter,
    )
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
        &hooks(&|_| Err(anyhow::anyhow!("fenêtre cassée")), &|| {}),
        &no_setup,
        &started,
        &|_, _| {
            let (cam, seen) = fake_camera(&r);
            *released.borrow_mut() = Some(seen);
            Some(cam)
        },
        &fake_enter,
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
        &hooks(&|_| panic!("pas de fenêtre"), &|| {}),
        &no_setup,
        &|_, _| Err(anyhow::anyhow!("démarrage raté")),
        &|_, _| {
            let (cam, seen) = fake_camera(&r);
            *released.borrow_mut() = Some(seen);
            Some(cam)
        },
        &fake_enter,
    )
    .unwrap_err();
    assert!(err.to_string().contains("démarrage raté"));
    assert_eq!(released.borrow().as_ref().unwrap().get(), Some(0));
}

#[test]
fn camera_success_only_when_the_emulator_started_with_it() {
    assert_eq!(
        ready_text(true, true),
        Some(
            "Caméra prête : un cadre vert suivra la souris dès que Riot Mobile ouvrira la caméra."
        )
    );
    assert_eq!(ready_text(true, false), None);
    assert_eq!(ready_text(false, true), None);
    assert_eq!(ready_text(false, false), None);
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
        &hooks(
            &|_| {
                // Caméra inutile : déjà libérée avant la fenêtre.
                assert_eq!(released.borrow().as_ref().unwrap().get(), Some(0));
                Ok(())
            },
            &|| {},
        ),
        &no_setup,
        &reused,
        &|_, _| {
            let (cam, seen) = fake_camera(&r);
            *released.borrow_mut() = Some(seen);
            Some(cam)
        },
        &fake_enter,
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

#[test]
fn account_title_reaches_window() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    assert_eq!(cfg.account_name, None);
    let r = running_fake(true);
    let seen = RefCell::new(None);
    run_all_with(
        &r,
        &cfg,
        &hooks(
            &|c| {
                *seen.borrow_mut() = Some(c.account_name.clone());
                Ok(())
            },
            &|| {},
        ),
        &no_setup,
        &reused,
        &no_camera,
        &fake_enter,
    )
    .unwrap();
    assert_eq!(*seen.borrow(), Some(Some("Main".to_string())));
}

#[test]
fn enter_runs_after_start_and_before_launch() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    let r = running_fake(true);
    let order = RefCell::new(Vec::new());
    // `launch` a eu lieu si `monkey` a déjà été appelé.
    let launched = |r: &FakeRunner| {
        r.calls()
            .iter()
            .any(|(_, a)| a.iter().any(|s| s == "monkey"))
    };
    run_all_with(
        &r,
        &cfg,
        &hooks(
            &|_| {
                if launched(&r) {
                    order.borrow_mut().push("launch");
                }
                order.borrow_mut().push("window");
                Ok(())
            },
            &|| {},
        ),
        &no_setup,
        &|_, _| {
            order.borrow_mut().push("start");
            Ok(None)
        },
        &no_camera,
        &|_, _, sel| {
            assert_eq!(sel, &main_sel());
            assert!(!launched(&r), "enter avant launch");
            order.borrow_mut().push("enter");
            Ok(main_account())
        },
    )
    .unwrap();
    assert_eq!(*order.borrow(), ["start", "enter", "launch", "window"]);
}

#[cfg(unix)]
#[test]
fn enter_error_stops_emulator_and_releases_camera() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    let r = Rc::new(running_fake(true));
    let order = Rc::new(RefCell::new(Vec::new()));
    let (o1, o2, o3) = (Rc::clone(&order), Rc::clone(&order), Rc::clone(&order));
    let r2 = Rc::clone(&r);
    let err = run_all_with(
        &*r,
        &cfg,
        &hooks(&|_| panic!("la fenêtre ne doit pas s'ouvrir"), &|| {}),
        &no_setup,
        &move |rr, c| {
            o1.borrow_mut().push("start".to_string());
            started(rr, c)
        },
        &move |_, _| {
            let (o, r) = (Rc::clone(&o2), Rc::clone(&r2));
            Some(ActiveCamera::new(
                "webcam1".to_string(),
                Box::new(move || {
                    if kill_calls(&r) == 1 {
                        o.borrow_mut().push("emu kill".to_string());
                    }
                    o.borrow_mut().push("release".to_string());
                }),
            ))
        },
        &move |_, _, _| {
            o3.borrow_mut().push("enter".to_string());
            Err(anyhow::anyhow!("compte introuvable"))
        },
    )
    .unwrap_err();
    assert!(err.to_string().contains("compte introuvable"), "{err:#}");
    assert_eq!(*order.borrow(), ["start", "enter", "emu kill", "release"]);
    assert!(
        !r.calls()
            .iter()
            .any(|(_, a)| a.iter().any(|s| s == "monkey")),
        "Riot Mobile ne doit pas être lancé"
    );
}

/// Les autres RiotDroid sont prévenus de la fermeture avant l'arrêt d'Android,
/// même quand la fenêtre n'a jamais été ouverte.
#[cfg(unix)]
#[test]
fn closing_is_announced_before_emulator_stops() {
    for installed in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let cfg = installed_cfg(dir.path());
        let r = running_fake(installed);
        let kills_at_closing = RefCell::new(Vec::new());
        let _ = run_all_with(
            &r,
            &cfg,
            &hooks(&|_| anyhow::bail!("fenêtre en panne"), &|| {
                kills_at_closing.borrow_mut().push(kill_calls(&r))
            }),
            &no_setup,
            &started,
            &no_camera,
            &fake_enter,
        );
        assert_eq!(kill_calls(&r), 1);
        assert_eq!(kills_at_closing.borrow().first(), Some(&0));
    }
}

#[test]
fn closing_is_announced_when_startup_fails() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    let closed = Cell::new(false);
    let result = run_all_with(
        &FakeRunner::new(),
        &cfg,
        &hooks(&|_| panic!("pas de fenêtre"), &|| closed.set(true)),
        &no_setup,
        &|_, _| anyhow::bail!("démarrage impossible"),
        &no_camera,
        &fake_enter,
    );
    assert!(result.is_err());
    assert!(closed.get());
}

/// Fenêtre fermée pendant le chargement : rien n'est ouvert, Android s'éteint.
#[cfg(unix)]
#[test]
fn no_choice_stops_android_without_entering() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    let r = running_fake(true);
    let closed = Cell::new(false);
    let ready = run_all_with(
        &r,
        &cfg,
        &Hooks {
            starting: &|| {},
            choose: &|| None,
            closed: &|| panic!("aucun compte n'a été ouvert"),
            window: &|_| panic!("pas de fenêtre"),
            closing: &|| closed.set(true),
        },
        &no_setup,
        &started,
        &no_camera,
        &|_, _, _| panic!("aucun compte ne doit être ouvert"),
    )
    .unwrap();
    assert_eq!(ready, Ready::Continue);
    assert_eq!(kill_calls(&r), 1);
    assert!(closed.get());
}

/// Ferme la fenêtre pendant « Ouverture de… » et vérifie que Riot Mobile n'est
/// pas lancé ; rend le nombre d'arrêts d'Android.
fn close_while_entering(start: &StartFn<'_>) -> usize {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    let r = running_fake(true);
    let window_closed = Cell::new(false);
    let window_run = Cell::new(false);
    let closing = Cell::new(false);
    let ready = run_all_with(
        &r,
        &cfg,
        &Hooks {
            starting: &|| {},
            choose: &choose_main,
            closed: &|| window_closed.get(),
            window: &|_| {
                window_run.set(true);
                Ok(())
            },
            closing: &|| closing.set(true),
        },
        &no_setup,
        start,
        &no_camera,
        &|_, _, _| {
            window_closed.set(true);
            Ok(main_account())
        },
    )
    .unwrap();
    assert_eq!(launch_calls(&r), 0, "Riot Mobile ne doit pas être lancé");
    assert!(!window_run.get(), "la fenêtre ne doit pas reprendre");
    assert_eq!(ready, Ready::Continue);
    assert!(closing.get());
    kill_calls(&r)
}

#[cfg(unix)]
#[test]
fn closing_while_entering_launches_nothing() {
    assert_eq!(close_while_entering(&started), 1);
}

#[test]
fn closing_while_entering_leaves_reused_android_running() {
    assert_eq!(close_while_entering(&reused), 0);
}

#[test]
fn hooks_run_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    let r = running_fake(true);
    let order = RefCell::new(Vec::new());
    let note = |what| order.borrow_mut().push(what);
    run_all_with(
        &r,
        &cfg,
        &Hooks {
            starting: &|| note("starting"),
            choose: &|| {
                note("choose");
                choose_main()
            },
            closed: &|| {
                note("closed");
                assert_eq!(launch_calls(&r), 0, "vérifié avant le lancement");
                false
            },
            window: &|_| {
                note("window");
                assert_eq!(launch_calls(&r), 1, "Riot Mobile déjà lancé");
                Ok(())
            },
            closing: &|| note("closing"),
        },
        &no_setup,
        &|_, _| {
            note("start");
            Ok(None)
        },
        &no_camera,
        &|_, _, sel| {
            assert_eq!(sel, &main_sel());
            note("enter");
            Ok(main_account())
        },
    )
    .unwrap();
    let mut order = order.into_inner();
    // La fermeture peut être annoncée deux fois.
    order.dedup();
    assert_eq!(
        order,
        ["starting", "start", "choose", "enter", "closed", "window", "closing"]
    );
}

#[test]
fn reboot_shows_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = installed_cfg(dir.path());
    std::fs::remove_dir_all(riotdroid::avd::avd_dir(&cfg)).unwrap();
    let ready = run_all_with(
        &FakeRunner::new(),
        &cfg,
        &Hooks {
            starting: &|| panic!("rien ne démarre"),
            choose: &|| panic!("pas de compte à choisir"),
            closed: &|| panic!("pas de compte ouvert"),
            window: &|_| panic!("pas de fenêtre"),
            closing: &|| {},
        },
        &|_, _| Ok(Ready::Reboot),
        &|_, _| panic!("pas de start"),
        &|_, _| panic!("pas de caméra"),
        &fake_enter,
    )
    .unwrap();
    assert_eq!(ready, Ready::Reboot);
}

/// Avec la caméra, l'émulateur démarre avec une webcam : la veille doit être marquée
/// pour cette même webcam, sinon elle ne sert jamais.
#[cfg(unix)]
#[test]
fn hibernation_is_kept_with_the_camera() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = Config {
        veille: true,
        ..installed_cfg(dir.path())
    };
    std::fs::write(
        cfg.sdk_dir.join("emulator").join("source.properties"),
        "Pkg.Revision=37.3.10\n",
    )
    .unwrap();
    let avd = riotdroid::avd::avd_dir(&cfg);
    std::fs::create_dir_all(avd.join("snapshots").join("riotdroid")).unwrap();
    let r = Rc::new(running_fake(true));
    r.expect("adb.exe", &["snapshot", "save"], out(0, "OK\n"));
    // Android va bien : il écrit sur son disque et son heure est celle du PC.
    r.expect("adb.exe", &["shell", "sync"], out(0, ""));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    r.expect("adb.exe", &["date"], out(0, &format!("{now}\n")));
    run_all_with(
        &*r,
        &cfg,
        &hooks(&|_| Ok(()), &|| {}),
        &no_setup,
        &started,
        &|_, _| Some(fake_camera(&r).0),
        &fake_enter,
    )
    .unwrap();
    let with_webcam = Config {
        camera_webcam: Some("webcam1".into()),
        ..cfg.clone()
    };
    assert_eq!(
        riotdroid::hibernate::take(&with_webcam),
        riotdroid::emulator::Boot::Resume
    );
}

/// Un Android repris de veille puis bloqué : un seul redémarrage à froid, sans que
/// l'utilisateur ait à recliquer.
#[cfg(unix)]
fn resumed_then(fails: usize, resumed: bool) -> (anyhow::Result<Ready>, usize, usize, bool) {
    let dir = tempfile::tempdir().unwrap();
    let cfg = Config {
        veille: true,
        ..installed_cfg(dir.path())
    };
    std::fs::write(
        cfg.sdk_dir.join("emulator").join("source.properties"),
        "Pkg.Revision=37.3.10\n",
    )
    .unwrap();
    let avd = riotdroid::avd::avd_dir(&cfg);
    std::fs::create_dir_all(avd.join("snapshots").join("riotdroid")).unwrap();
    if resumed {
        riotdroid::hibernate::seal(&cfg).unwrap();
    }
    let r = running_fake(true);
    let (starts, enters, windows) = (Cell::new(0), Cell::new(0), Cell::new(0));
    let start = |r: &dyn CommandRunner, cfg: &Config| {
        starts.set(starts.get() + 1);
        // Comme le vrai : la marque ne sert qu'une fois.
        riotdroid::hibernate::take(cfg);
        started(r, cfg)
    };
    let enter = |_: &dyn CommandRunner, _: &Config, _: &Selection| {
        enters.set(enters.get() + 1);
        if enters.get() <= fails {
            anyhow::bail!("Android ne répond plus");
        }
        Ok(main_account())
    };
    let window = |_: &Config| {
        windows.set(windows.get() + 1);
        Ok(())
    };
    let result = run_all_with(
        &r,
        &cfg,
        &hooks(&window, &|| {}),
        &no_setup,
        &start,
        &no_camera,
        &enter,
    );
    (
        result,
        starts.get(),
        windows.get(),
        avd.join("veille.toml").exists(),
    )
}

#[cfg(unix)]
#[test]
fn account_blocked_after_a_resume_boots_cold_once() {
    let (result, starts, windows, _) = resumed_then(1, true);
    assert!(result.is_ok(), "{result:?}");
    assert_eq!((starts, windows), (2, 1));
    // Encore raté à froid : l'erreur est montrée, sans troisième démarrage.
    let (result, starts, windows, marked) = resumed_then(9, true);
    assert!(result.unwrap_err().to_string().contains("ne répond plus"));
    assert_eq!((starts, windows, marked), (2, 0, false));
}

#[cfg(unix)]
#[test]
fn account_error_after_a_cold_boot_is_not_retried() {
    let (result, starts, _, _) = resumed_then(1, false);
    assert!(result.is_err());
    assert_eq!(starts, 1);
}
