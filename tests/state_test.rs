use riotdroid::accounts::Account;
use riotdroid::instance::Instance;
use riotdroid::menu::Selection;
use riotdroid::state::{published, read, Phase, Publisher, State};
use riotdroid::window::OpenAccount;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tempfile::TempDir;

/// Dossier temporaire avec les chemins de `etat.toml` et `instance.toml`.
fn files() -> (TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("etat.toml");
    let instance = dir.path().join("instance.toml");
    (dir, state, instance)
}

/// Verrou tenu, comme par un RiotDroid ouvert.
fn hold(instance: &std::path::Path) -> Instance {
    Instance::start(instance).unwrap()
}

fn state(phase: Phase, account: Option<&str>, message: Option<&str>) -> State {
    State {
        phase,
        account: account.map(str::to_string),
        message: message.map(str::to_string),
    }
}

#[test]
fn round_trip() {
    let (_dir, file, instance) = files();
    let _held = hold(&instance);
    let publisher = Publisher::new(file.clone());
    for phase in [
        Phase::Starting,
        Phase::Opening,
        Phase::Open,
        Phase::Closing,
        Phase::Failed,
    ] {
        let sent = state(phase, Some("Élodie"), Some("Première ligne\nSeconde"));
        publisher.publish(&sent);
        assert_eq!(read(&file, &instance), Some(sent));
    }
}

#[test]
fn preload_phases_round_trip_without_an_account() {
    for (phase, word) in [(Phase::Warming, "prechauffage"), (Phase::Ready, "pret")] {
        let (_dir, file, instance) = files();
        let held = hold(&instance);
        let sent = state(phase, None, None);
        Publisher::new(file.clone()).publish(&sent);
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(text, format!("phase = \"{word}\"\n"));
        assert_eq!(read(&file, &instance), Some(sent));
        drop(held);
        assert_eq!(read(&file, &instance), None);
    }
}

#[test]
fn preload_and_failure_are_not_sessions() {
    for (phase, session) in [
        (Phase::Warming, false),
        (Phase::Ready, false),
        (Phase::Starting, true),
        (Phase::Opening, true),
        (Phase::Open, true),
        (Phase::Closing, true),
        (Phase::Failed, false),
    ] {
        assert_eq!(phase.is_session(), session, "{phase:?}");
    }
}

#[test]
fn file_uses_french_words() {
    let (_dir, file, _instance) = files();
    let publisher = Publisher::new(file.clone());
    for (phase, word) in [
        (Phase::Starting, "demarrage"),
        (Phase::Opening, "ouverture"),
        (Phase::Open, "ouvert"),
        (Phase::Closing, "fermeture"),
        (Phase::Failed, "echec"),
    ] {
        publisher.publish(&state(phase, Some("Test"), None));
        let text = std::fs::read_to_string(&file).unwrap();
        let table: toml::Table = toml::from_str(&text).unwrap();
        assert_eq!(table["phase"].as_str(), Some(word));
        assert_eq!(table["compte"].as_str(), Some("Test"));
        assert!(!table.contains_key("message"), "{text}");
    }
}

#[test]
fn absent_file_is_none() {
    let (_dir, file, instance) = files();
    assert_eq!(read(&file, &instance), None);
    assert!(!instance.with_extension("lock").exists());
}

#[test]
fn killed_owner_is_none() {
    let (_dir, file, instance) = files();
    drop(hold(&instance));
    Publisher::new(file.clone()).publish(&state(Phase::Open, Some("Test"), None));
    assert_eq!(read(&file, &instance), None);
    assert!(!file.exists());
}

#[test]
fn failure_outlives_its_owner() {
    let (_dir, file, instance) = files();
    drop(hold(&instance));
    let sent = state(Phase::Failed, Some("Test"), Some("adb: x"));
    Publisher::new(file.clone()).publish(&sent);
    assert_eq!(read(&file, &instance), Some(sent));
    assert!(file.exists());
}

#[test]
fn failure_does_not_probe_the_lock() {
    let (_dir, file, instance) = files();
    Publisher::new(file.clone()).publish(&state(Phase::Failed, None, Some("x")));
    assert!(read(&file, &instance).is_some());
    assert!(!instance.with_extension("lock").exists());
}

#[test]
fn unknown_phase_is_starting() {
    let (_dir, file, instance) = files();
    let _held = hold(&instance);
    std::fs::write(&file, "phase = \"danse\"\n").unwrap();
    assert_eq!(
        read(&file, &instance),
        Some(state(Phase::Starting, None, None))
    );
}

#[test]
fn garbage_is_starting_if_held() {
    let (_dir, file, instance) = files();
    std::fs::write(&file, "@@@").unwrap();
    let held = hold(&instance);
    assert_eq!(
        read(&file, &instance),
        Some(state(Phase::Starting, None, None))
    );
    drop(held);
    assert_eq!(read(&file, &instance), None);
}

#[test]
fn publish_never_panics() {
    let dir = tempfile::tempdir().unwrap();
    let blocked = dir.path().join("dossier");
    std::fs::write(&blocked, "un fichier").unwrap();
    let publisher = Publisher::new(blocked.join("etat.toml"));
    publisher.publish(&state(Phase::Open, None, None));
    publisher.clear();
    assert_eq!(std::fs::read_to_string(&blocked).unwrap(), "un fichier");
}

#[test]
fn clear_removes_the_file() {
    let (_dir, file, _instance) = files();
    let publisher = Publisher::new(file.clone());
    publisher.publish(&state(Phase::Open, None, None));
    publisher.clear();
    assert!(!file.exists());
}

/// Ouvre « Test » avec `open` entouré par `published` ; rend le résultat, l'état
/// vu pendant l'ouverture et l'état laissé après.
fn open_published(
    open: fn() -> anyhow::Result<Account>,
    closed: bool,
) -> (anyhow::Result<Account>, Option<State>, Option<State>) {
    let (_dir, file, instance) = files();
    let _held = hold(&instance);
    let during = Arc::new(Mutex::new(None));
    let inner: OpenAccount = {
        let (during, file, instance) = (during.clone(), file.clone(), instance.clone());
        Arc::new(move |_: &Selection| {
            *during.lock().unwrap() = read(&file, &instance);
            open()
        })
    };
    let result = published(
        inner,
        Publisher::new(file.clone()),
        Arc::new(move || closed),
    )(&Selection::New("Test".into()));
    let during = during.lock().unwrap().take();
    (result, during, read(&file, &instance))
}

fn opened() -> anyhow::Result<Account> {
    Ok(Account {
        name: "Test".into(),
        user: 10,
    })
}

/// Fenêtre fermée pendant le changement : le compte n'est pas annoncé ouvert.
#[test]
fn published_open_after_closing() {
    let (result, _, after) = open_published(opened, true);
    assert_eq!(result.unwrap().name, "Test");
    assert_eq!(after, Some(state(Phase::Opening, Some("Test"), None)));
}

#[test]
fn published_open_success() {
    let (result, during, after) = open_published(opened, false);
    assert_eq!(result.unwrap().name, "Test");
    assert_eq!(during, Some(state(Phase::Opening, Some("Test"), None)));
    assert_eq!(after, Some(state(Phase::Open, Some("Test"), None)));
}

#[test]
fn published_open_failure() {
    let (result, during, after) = open_published(|| Err(anyhow::anyhow!("adb: x")), false);
    assert_eq!(result.unwrap_err().to_string(), "adb: x");
    assert_eq!(during, Some(state(Phase::Opening, Some("Test"), None)));
    assert_eq!(after, Some(state(Phase::Open, None, Some("adb: x"))));
}
