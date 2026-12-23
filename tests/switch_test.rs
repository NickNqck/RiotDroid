use riotdroid::accounts::{Account, Registry};
use riotdroid::config::Config;
use riotdroid::menu::Selection;
use riotdroid::runner::{FakeRunner, Output};
use riotdroid::switch::*;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

const PKG: &str = "com.riotgames.mobile.leagueconnect";

fn existing(name: &str) -> Selection {
    Selection::Existing(Account::new(name.to_string(), 0))
}

fn account(name: &str) -> Account {
    Account::new(name.to_string(), 10)
}

fn name_of(sel: &Selection) -> String {
    match sel {
        Selection::Existing(a) => a.name.clone(),
        Selection::New(n) => n.clone(),
    }
}

/// Suit les demandes avec `current` ouvert ; `open` échoue pour les noms de
/// `failing`. Rend les événements et les noms passés à `open`.
fn run(
    current: Option<&str>,
    requests: Vec<Selection>,
    failing: &[&str],
) -> (Vec<SwitchEvent>, Vec<String>) {
    let queue = RefCell::new(VecDeque::from(requests));
    let events = RefCell::new(Vec::new());
    let opened = RefCell::new(Vec::new());
    run_requests(
        &|| queue.borrow_mut().pop_front(),
        current.map(str::to_string),
        &AtomicBool::new(false),
        &|sel| {
            let name = name_of(sel);
            opened.borrow_mut().push(name.clone());
            if failing.contains(&name.as_str()) {
                anyhow::bail!("panne de {name}");
            }
            Ok(account(&name))
        },
        &|ev| events.borrow_mut().push(ev),
    );
    (events.into_inner(), opened.into_inner())
}

#[test]
fn switches_and_notifies() {
    let (events, opened) = run(Some("Test"), vec![existing("Test2")], &[]);
    assert_eq!(
        events,
        vec![
            SwitchEvent::Started("Test2".to_string()),
            SwitchEvent::Opened("Test2".to_string()),
        ]
    );
    assert_eq!(opened, vec!["Test2"]);
}

#[test]
fn same_account_only_focuses() {
    let requests = vec![existing("test"), Selection::New("TEST".to_string())];
    let (events, opened) = run(Some("Test"), requests, &[]);
    assert_eq!(events, vec![SwitchEvent::Focus, SwitchEvent::Focus]);
    assert!(opened.is_empty());
}

#[test]
fn failure_forgets_current_account() {
    let requests = vec![existing("Test2"), existing("Test")];
    let (events, opened) = run(Some("Test"), requests, &["Test2"]);
    assert_eq!(
        events,
        vec![
            SwitchEvent::Started("Test2".to_string()),
            SwitchEvent::Failed("panne de Test2".to_string()),
            SwitchEvent::Started("Test".to_string()),
            SwitchEvent::Opened("Test".to_string()),
        ]
    );
    assert_eq!(opened, vec!["Test2", "Test"]);
}

#[test]
fn same_account_is_reopened_after_a_lost_connection() {
    let queue = RefCell::new(VecDeque::from(vec![existing("Test"), existing("Test")]));
    let events = RefCell::new(Vec::new());
    let lost = AtomicBool::new(true);
    run_requests(
        &|| queue.borrow_mut().pop_front(),
        Some("Test".to_string()),
        &lost,
        &|sel| Ok(account(&name_of(sel))),
        &|ev| events.borrow_mut().push(ev),
    );
    assert_eq!(
        events.into_inner(),
        vec![
            SwitchEvent::Started("Test".to_string()),
            SwitchEvent::Opened("Test".to_string()),
            SwitchEvent::Focus,
        ]
    );
    assert!(!lost.load(Ordering::SeqCst));
}

#[test]
fn lost_connection_is_remembered_until_an_open_succeeds() {
    let queue = RefCell::new(VecDeque::from(vec![existing("Test2")]));
    let lost = AtomicBool::new(true);
    run_requests(
        &|| queue.borrow_mut().pop_front(),
        Some("Test".to_string()),
        &lost,
        &|_| anyhow::bail!("émulateur arrêté"),
        &|_| {},
    );
    assert!(lost.load(Ordering::SeqCst));
}

fn out(stdout: &str) -> Output {
    Output {
        status: 0,
        stdout: stdout.to_string(),
        stderr: String::new(),
    }
}

/// Registre avec « Main » (utilisateur 10) et Android prêt à basculer dessus ;
/// `installed` : sortie de `pm list packages`.
fn android(dir: &Path, installed: &str) -> (PathBuf, FakeRunner) {
    let path = dir.join("comptes.toml");
    Registry {
        accounts: vec![account("Main")],
    }
    .save(&path)
    .unwrap();
    let r = FakeRunner::new();
    r.expect("adb.exe", &["root"], out("restarting adbd as root\n"));
    r.expect("adb.exe", &["id", "-u"], out("0\r\n"));
    r.expect("adb.exe", &["setprop"], out(""));
    r.expect(
        "adb.exe",
        &["get-max-users"],
        out("Maximum supported users: 64\n"),
    );
    r.expect(
        "adb.exe",
        &["list", "users"],
        out("Users:\n\tUserInfo{0:Owner:c13} running\n\tUserInfo{10:Main:410}\n"),
    );
    r.expect("adb.exe", &["switch-user"], out(""));
    r.expect("adb.exe", &["get-current-user"], out("10\n"));
    r.expect(
        "adb.exe",
        &["get-started-user-state"],
        out("RUNNING_UNLOCKED\n"),
    );
    r.expect("adb.exe", &["pm", "list", "packages"], out(installed));
    r.expect("adb.exe", &["resolve-activity"], out("No activity found\n"));
    r.expect("adb.exe", &["monkey"], out(""));
    (path, r)
}

fn args(r: &FakeRunner) -> Vec<String> {
    r.calls()
        .iter()
        .map(|(_, a)| {
            a.iter()
                .map(|s| s.to_string_lossy())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}

fn open(r: &FakeRunner, path: &Path, sel: &Selection) -> anyhow::Result<Account> {
    let shortcut = |_: &str| panic!("aucun raccourci attendu");
    open_account(r, &Config::default(), path, sel, &shortcut, &|| false)
}

#[test]
fn open_account_uses_fresh_registry() {
    let dir = tempfile::tempdir().unwrap();
    let (path, r) = android(dir.path(), &format!("package:{PKG}\n"));
    // La demande porte un autre nom (casse) et pas d'utilisateur Android.
    let got = open(&r, &path, &existing("main")).unwrap();
    assert_eq!(got, account("Main"));
    let calls = args(&r);
    let pos = |what: &str| {
        calls
            .iter()
            .position(|c| c.contains(what))
            .unwrap_or_else(|| panic!("{what} absent : {calls:?}"))
    };
    assert!(pos("am switch-user 10") < pos("resolve-activity"));
}

#[test]
fn missing_app_is_a_failure() {
    let dir = tempfile::tempdir().unwrap();
    let (path, r) = android(dir.path(), "");
    let e = open(&r, &path, &existing("Main")).unwrap_err();
    assert!(
        format!("{e:#}").contains("Riot Mobile n'est pas installé"),
        "{e:#}"
    );
    assert!(!args(&r).iter().any(|c| c.contains("monkey")));
}

#[test]
fn missing_app_is_remembered() {
    let dir = tempfile::tempdir().unwrap();
    let (path, r) = android(dir.path(), "");
    let cfg = Config {
        sdk_dir: dir.path().join("sdk"),
        ..Config::default()
    };
    std::fs::create_dir_all(riotdroid::avd::avd_dir(&cfg)).unwrap();
    riotdroid::app::remember(&cfg, true);
    let shortcut = |_: &str| panic!("aucun raccourci attendu");
    open_account(&r, &cfg, &path, &existing("Main"), &shortcut, &|| false).unwrap_err();
    assert_eq!(riotdroid::app::remembered(&cfg), Some(false));
}

/// La fenêtre se ferme pendant que le compte s'ouvre : Riot Mobile n'est pas
/// lancé.
#[test]
fn closing_during_a_switch_launches_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (path, r) = android(dir.path(), &format!("package:{PKG}\n"));
    let shortcut = |_: &str| panic!("aucun raccourci attendu");
    let closed = || args(&r).iter().any(|c| c.contains("switch-user"));
    let cfg = Config::default();
    open_account(&r, &cfg, &path, &existing("Main"), &shortcut, &closed).unwrap();
    let calls = args(&r);
    assert!(calls.iter().any(|c| c.contains("switch-user")), "{calls:?}");
    assert!(!calls.iter().any(|c| c.contains("monkey")), "{calls:?}");
}
