//! Mise en veille d'Android : marque, empreinte, reprise unique, enregistrement.

use riotdroid::avd::avd_dir;
use riotdroid::config::Config;
use riotdroid::emulator::{boot_wait, emulator_args, start_with, Boot};
use riotdroid::hibernate::{self, SAVE_WITHIN};
use riotdroid::runner::{FakeRunner, Output};
use std::path::Path;
use std::time::{Duration, Instant};

fn out(status: i32, stdout: &str) -> Output {
    Output {
        status,
        stdout: stdout.to_string(),
        stderr: String::new(),
    }
}

/// Un SDK avec un émulateur récent, une configuration d'appareil et un instantané présent.
fn setup(dir: &Path) -> Config {
    let cfg = Config {
        sdk_dir: dir.join("sdk"),
        veille: true,
        ..Config::default()
    };
    std::fs::create_dir_all(cfg.sdk_dir.join("emulator")).unwrap();
    std::fs::write(
        cfg.sdk_dir.join("emulator").join("source.properties"),
        "Pkg.Revision=37.3.10\n",
    )
    .unwrap();
    std::fs::create_dir_all(avd_dir(&cfg)).unwrap();
    std::fs::write(avd_dir(&cfg).join("config.ini"), "hw.ramSize=4096\n").unwrap();
    std::fs::create_dir_all(avd_dir(&cfg).join("snapshots").join("riotdroid")).unwrap();
    // Comme au démarrage réel : le profil est déjà à jour avant la fermeture.
    riotdroid::avd::sync_profile(&cfg).unwrap();
    cfg
}

fn mark_exists(cfg: &Config) -> bool {
    avd_dir(cfg).join("veille.toml").exists()
}

#[test]
fn clean_close_then_resume() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = setup(dir.path());
    hibernate::seal(&cfg).unwrap();
    assert_eq!(hibernate::take(&cfg), Boot::Resume);
    assert_eq!(hibernate::take(&cfg), Boot::Cold, "une seule reprise");
}

#[test]
fn mark_is_gone_before_the_emulator_starts() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = setup(dir.path());
    hibernate::seal(&cfg).unwrap();
    let _ = hibernate::take(&cfg);
    assert!(!mark_exists(&cfg));
}

#[test]
fn crash_after_resume_boots_cold() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = setup(dir.path());
    hibernate::seal(&cfg).unwrap();
    assert_eq!(hibernate::take(&cfg), Boot::Resume);
    // RiotDroid planté pendant la session : pas de seal, donc démarrage à froid.
    assert_eq!(hibernate::take(&cfg), Boot::Cold);
}

#[test]
fn any_change_boots_cold() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = setup(dir.path());
    hibernate::seal(&cfg).unwrap();
    let webcam = Config {
        camera_webcam: Some("Webcam".into()),
        ..cfg.clone()
    };
    assert_eq!(hibernate::take(&webcam), Boot::Cold, "webcam changée");
    hibernate::seal(&cfg).unwrap();
    std::fs::write(avd_dir(&cfg).join("config.ini"), "hw.ramSize=2048\n").unwrap();
    assert_eq!(hibernate::take(&cfg), Boot::Cold, "config.ini changé");
    hibernate::seal(&cfg).unwrap();
    std::fs::write(
        cfg.sdk_dir.join("emulator").join("source.properties"),
        "Pkg.Revision=37.4.0\n",
    )
    .unwrap();
    assert_eq!(hibernate::take(&cfg), Boot::Cold, "émulateur mis à jour");
}

#[test]
fn software_rendering_old_emulator_or_unticked_never_saves() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = setup(dir.path());
    let software = Config {
        gpu: "swiftshader_indirect".into(),
        ..cfg.clone()
    };
    assert!(!hibernate::allowed(&software));
    let unticked = Config {
        veille: false,
        ..cfg.clone()
    };
    assert!(!hibernate::allowed(&unticked));
    std::fs::write(
        cfg.sdk_dir.join("emulator").join("source.properties"),
        "Pkg.Revision=37.3.9\n",
    )
    .unwrap();
    assert!(!hibernate::allowed(&cfg), "émulateur trop ancien");
    // Rien n'est scellé quand la veille n'est pas permise.
    hibernate::seal(&software).unwrap();
    assert!(!mark_exists(&cfg));
}

#[test]
fn failed_save_is_not_sealed() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = setup(dir.path());
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["snapshot", "save"],
        out(1, "KO: disque plein\n"),
    );
    assert!(hibernate::save(&r, &cfg).is_err());
    let r = FakeRunner::new();
    r.expect("adb.exe", &["snapshot", "save"], out(0, "OK\n"));
    assert!(hibernate::save(&r, &cfg).is_ok());
}

#[test]
fn save_is_bounded_to_sixty_seconds() {
    assert_eq!(SAVE_WITHIN, Duration::from_secs(60));
}

#[cfg(unix)]
#[test]
fn killed_emulator_is_not_sealed() {
    let mut child = std::process::Command::new("sleep")
        .arg("30")
        .spawn()
        .unwrap();
    // Le délai passé, le processus est tué : pas un arrêt propre.
    assert!(!riotdroid::emulator::wait_or_kill_within(
        &mut child,
        Duration::from_millis(200)
    ));
}

#[test]
fn removing_an_account_drops_the_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = setup(dir.path());
    hibernate::seal(&cfg).unwrap();
    hibernate::forget(&FakeRunner::new(), &cfg);
    assert!(!mark_exists(&cfg));
    assert!(!avd_dir(&cfg).join("snapshots").join("riotdroid").exists());
    assert_eq!(hibernate::take(&cfg), Boot::Cold);
}

#[test]
fn resume_uses_only_our_snapshot_and_saves_nothing_on_exit() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = setup(dir.path());
    let args: Vec<String> = emulator_args(&cfg, Boot::Resume)
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert!(args.windows(2).any(|w| w == ["-snapshot", "riotdroid"]));
    assert!(args.contains(&"-no-snapshot-save".to_string()));
    assert!(args.contains(&"-feature".to_string()));
    assert!(args.contains(&"-Vulkan".to_string()));
    assert!(!args.contains(&"-no-snapshot".to_string()));
}

#[test]
fn failed_resume_falls_back_to_cold_once() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = setup(dir.path());
    hibernate::seal(&cfg).unwrap();
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["devices"],
        out(0, "List of devices attached\n"),
    );
    r.expect("adb.exe", &["getprop"], out(0, "0\n"));
    let base = Instant::now();
    let clock = std::cell::Cell::new(base);
    let _ = start_with(&r, &cfg, false, &|d| clock.set(clock.get() + d), &|| {
        clock.get()
    });
    let emulator_calls: Vec<String> = r
        .calls()
        .iter()
        .filter(|(p, _)| format!("{p:?}").contains("emulator"))
        .map(|(_, a)| {
            a.iter()
                .map(|s| s.to_string_lossy())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    assert_eq!(
        emulator_calls.len(),
        2,
        "une reprise puis un seul redémarrage à froid"
    );
    assert!(
        emulator_calls[0].contains("-snapshot riotdroid"),
        "{emulator_calls:?}"
    );
    assert!(
        emulator_calls[1].contains("-no-snapshot"),
        "{emulator_calls:?}"
    );
    assert!(
        !emulator_calls[1].contains("-snapshot riotdroid"),
        "{emulator_calls:?}"
    );
}

#[test]
fn ctrl_c_and_stop_do_not_save() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = setup(dir.path());
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["devices"],
        out(0, "List of devices attached\n"),
    );
    riotdroid::emulator::stop(&r, &cfg).unwrap();
    assert!(
        !r.calls().iter().any(|(_, a)| a.iter().any(|s| s == "save")),
        "arrêter l'émulateur ne l'enregistre pas"
    );
}

/// Les ports font partie des arguments de l'émulateur, donc de l'empreinte.
#[test]
fn changed_ports_boot_cold() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = setup(dir.path());
    hibernate::seal(&cfg).unwrap();
    let ports = Config {
        grpc_port: 9000,
        ..cfg
    };
    assert_eq!(hibernate::take(&ports), Boot::Cold);
}

/// Case décochée : l'instantané ne garde pas des gigaoctets pour rien.
#[test]
fn unticking_frees_the_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = Config {
        veille: false,
        ..setup(dir.path())
    };
    assert_eq!(hibernate::take(&cfg), Boot::Cold);
    assert!(!avd_dir(&cfg).join("snapshots").join("riotdroid").exists());
}

/// L'instantané garde aussi le disque : l'émulateur doit l'effacer lui-même.
#[test]
fn forgetting_asks_the_emulator_to_delete_the_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = setup(dir.path());
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["snapshot", "delete", "riotdroid"],
        out(0, "OK\n"),
    );
    hibernate::forget(&r, &cfg);
    assert_eq!(r.calls().len(), 1);
}

/// Essayée sur un vrai PC le 23/12/2026 : Android se fige après une reprise.
#[test]
fn hibernation_is_off_by_default() {
    assert!(!Config::default().veille);
}

/// Une reprise bloquée ne fait pas attendre tout le délai d'un démarrage à froid.
#[test]
fn a_stuck_resume_gives_up_quickly() {
    let cfg = Config::default();
    assert_eq!(boot_wait(&cfg, Boot::Cold), Duration::from_secs(180));
    assert_eq!(boot_wait(&cfg, Boot::Resume), Duration::from_secs(40));
    let short = Config {
        boot_timeout_secs: 20,
        ..cfg
    };
    assert_eq!(boot_wait(&short, Boot::Resume), Duration::from_secs(20));
}

/// L'heure d'Android doit avancer comme celle du PC, sinon il est figé.
#[test]
fn a_frozen_android_is_seen() {
    assert!(hibernate::keeps_time(100, 140, 1000, 1041));
    assert!(!hibernate::keeps_time(100, 105, 1000, 1041));
}

#[cfg(unix)]
fn pc_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

/// Ferme avec enregistrement, l'heure d'Android ayant `late` secondes de retard.
#[cfg(unix)]
fn close_with_clock(late: i64) -> (bool, Vec<String>, bool) {
    let dir = tempfile::tempdir().unwrap();
    let cfg = setup(dir.path());
    let r = FakeRunner::new();
    r.expect("adb.exe", &["shell", "sync"], out(0, ""));
    r.expect(
        "adb.exe",
        &["date"],
        out(0, &format!("{}\n", pc_now() - late)),
    );
    r.expect("adb.exe", &["snapshot", "save"], out(0, "OK\n"));
    r.expect("adb.exe", &["snapshot", "delete"], out(0, "OK\n"));
    r.expect(
        "adb.exe",
        &["devices"],
        out(0, "List of devices attached\n"),
    );
    let mut child = std::process::Command::new("true").spawn().unwrap();
    let kept = hibernate::close(&r, &cfg, &mut child, true);
    let calls = r
        .calls()
        .iter()
        .map(|(_, a)| {
            let words: Vec<_> = a.iter().map(|s| s.to_string_lossy()).collect();
            words.join(" ")
        })
        .collect();
    (kept, calls, hibernate::kept(&cfg))
}

/// Un Android figé, enregistré tel quel, serait repris figé à chaque ouverture.
#[cfg(unix)]
#[test]
fn a_frozen_android_is_never_saved() {
    let (kept, calls, snapshot) = close_with_clock(40);
    assert!(!kept);
    assert!(!calls.iter().any(|c| c.contains("save")), "{calls:?}");
    assert!(!snapshot, "l'ancien instantané est effacé");

    let (kept, calls, snapshot) = close_with_clock(1);
    assert!(kept && snapshot, "{calls:?}");
}

/// Un Android figé peut ne jamais répondre à adb : chaque lecture est bornée.
#[test]
fn waiting_for_android_never_hangs() {
    struct Hanging(std::cell::RefCell<Vec<Duration>>);
    impl riotdroid::runner::CommandRunner for Hanging {
        fn run(
            &self,
            _: &Path,
            args: &[&std::ffi::OsStr],
            _: &[(&str, &std::ffi::OsStr)],
        ) -> anyhow::Result<Output> {
            panic!("sans limite de temps : {args:?}");
        }
        fn run_within(
            &self,
            _: &Path,
            _: &[&std::ffi::OsStr],
            _: &[(&str, &std::ffi::OsStr)],
            timeout: Duration,
        ) -> anyhow::Result<Option<Output>> {
            self.0.borrow_mut().push(timeout);
            Ok(None)
        }
        fn run_with_stdin(
            &self,
            _: &Path,
            _: &[&std::ffi::OsStr],
            _: &[(&str, &std::ffi::OsStr)],
            _: &str,
        ) -> anyhow::Result<Output> {
            unreachable!()
        }
        fn run_interactive(
            &self,
            _: &Path,
            _: &[&std::ffi::OsStr],
            _: &[(&str, &std::ffi::OsStr)],
        ) -> anyhow::Result<i32> {
            unreachable!()
        }
        fn spawn(
            &self,
            _: &Path,
            _: &[&std::ffi::OsStr],
            _: &[(&str, &std::ffi::OsStr)],
            _: Option<&Path>,
        ) -> anyhow::Result<std::process::Child> {
            unreachable!()
        }
    }
    let r = Hanging(Default::default());
    let clock = std::cell::Cell::new(Instant::now());
    let error = riotdroid::emulator::wait_boot(
        &r,
        &Config::default(),
        None,
        &|d| clock.set(clock.get() + d.max(Duration::from_secs(5))),
        &|| clock.get(),
    );
    assert!(error.is_err());
    assert!(r.0.borrow().iter().all(|t| *t <= Duration::from_secs(10)));
}

/// L'instantané garde les cœurs et la mémoire d'avant : il ne sert plus, et cela se
/// sait avant même que le nouveau profil soit écrit.
#[test]
fn other_cores_or_memory_boot_cold() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = setup(dir.path());
    hibernate::seal(&cfg).unwrap();
    assert!(hibernate::ready(&cfg));
    for changed in [
        Config {
            memoire: 8,
            ..cfg.clone()
        },
        Config {
            coeurs: 2,
            memoire: 2,
            ..cfg.clone()
        },
    ] {
        assert!(!hibernate::ready(&changed));
    }
}
