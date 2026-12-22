use riotdroid::accounts::{Account, Registry};
use riotdroid::app::remember;
use riotdroid::avd::avd_dir;
use riotdroid::camera_install::InstallState;
use riotdroid::config::Config;
use riotdroid::instance::Instance;
use riotdroid::launcher::facts::{camera_state, read_facts, Sources};
use riotdroid::state::{Phase, Publisher, State};
use tempfile::TempDir;

/// Dossier temporaire avec les fichiers lus et un SDK vide.
fn files() -> (TempDir, Sources, Config) {
    let dir = tempfile::tempdir().unwrap();
    let sources = Sources {
        accounts: dir.path().join("comptes.toml"),
        state: dir.path().join("etat.toml"),
        instance: dir.path().join("instance.toml"),
    };
    let cfg = Config {
        sdk_dir: dir.path().join("sdk"),
        ..Config::default()
    };
    (dir, sources, cfg)
}

#[test]
fn registry_is_read() {
    let (_dir, sources, cfg) = files();
    let mut reg = Registry::default();
    reg.add(Account {
        name: "Élodie".to_string(),
        user: 10,
    })
    .unwrap();
    reg.save(&sources.accounts).unwrap();
    assert_eq!(read_facts(&sources, &cfg, None).accounts, Ok(reg));
}

#[test]
fn unreadable_registry_is_an_error_and_stays_untouched() {
    let (_dir, sources, cfg) = files();
    std::fs::write(&sources.accounts, "@@@").unwrap();
    let error = read_facts(&sources, &cfg, None).accounts.unwrap_err();
    assert!(error.contains("comptes.toml illisible"), "{error}");
    assert_eq!(std::fs::read_to_string(&sources.accounts).unwrap(), "@@@");
}

#[test]
fn missing_files_give_no_account_and_no_state() {
    let (_dir, sources, cfg) = files();
    let facts = read_facts(&sources, &cfg, None);
    assert_eq!(facts.accounts, Ok(Registry::default()));
    assert_eq!(facts.state, None);
    assert_eq!(facts.camera, None);
    assert!(!sources.accounts.exists());
}

#[test]
fn empty_sdk_needs_setup() {
    let (_dir, sources, cfg) = files();
    assert!(read_facts(&sources, &cfg, None).needs_setup);
}

#[test]
fn state_and_camera_are_passed_on() {
    let (_dir, sources, cfg) = files();
    // Verrou tenu, comme par un RiotDroid ouvert.
    let _instance = Instance::start(&sources.instance).unwrap();
    let state = State {
        phase: Phase::Open,
        account: Some("Test".to_string()),
        message: None,
    };
    Publisher::new(sources.state.clone()).publish(&state);
    let facts = read_facts(&sources, &cfg, Some(InstallState::Outdated));
    assert_eq!(facts.state, Some(state));
    assert_eq!(facts.camera, Some(InstallState::Outdated));
}

#[test]
fn camera_is_not_looked_at_when_disabled() {
    let cfg = Config {
        camera: false,
        ..Config::default()
    };
    assert_eq!(camera_state(&cfg), None);
}

#[cfg(not(windows))]
#[test]
fn camera_exists_only_on_windows() {
    let cfg = Config {
        camera: true,
        ..Config::default()
    };
    assert_eq!(camera_state(&cfg), None);
}

#[test]
fn remembered_app_is_passed_on() {
    let (_dir, sources, cfg) = files();
    assert_eq!(read_facts(&sources, &cfg, None).app, None);
    std::fs::create_dir_all(avd_dir(&cfg)).unwrap();
    remember(&cfg, false);
    assert_eq!(read_facts(&sources, &cfg, None).app, Some(false));
}
