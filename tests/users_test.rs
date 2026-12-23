use riotdroid::config::Config;
use riotdroid::runner::{CommandRunner, FakeRunner, Output};
use riotdroid::users::*;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::OsStr;
use std::path::Path;
use std::process::Child;
use std::time::Duration;

const PKG: &str = "com.riotgames.mobile.leagueconnect";

fn out(status: i32, stdout: &str) -> Output {
    Output {
        status,
        stdout: stdout.to_string(),
        stderr: String::new(),
    }
}

fn cfg() -> Config {
    Config {
        sdk_dir: Path::new("/sdk dir/é").to_path_buf(),
        console_port: 5556,
        ..Config::default()
    }
}

fn texts(r: &FakeRunner) -> Vec<Vec<String>> {
    r.calls()
        .iter()
        .map(|(_, a)| a.iter().map(|s| s.to_string_lossy().into_owned()).collect())
        .collect()
}

/// Ligne de commande après `shell` (vérifie au passage le préfixe `-s emulator-5556 shell`).
fn shell_lines(r: &FakeRunner) -> Vec<String> {
    texts(r)
        .into_iter()
        .map(|a| {
            assert_eq!(&a[..2], ["-s", "emulator-5556"], "{a:?}");
            if a[2] == "shell" {
                a[3..].join(" ")
            } else {
                a[2..].join(" ")
            }
        })
        .collect()
}

/// Répond à `am get-current-user` par une suite de valeurs (la dernière se répète).
struct SeqRunner {
    inner: FakeRunner,
    current: RefCell<VecDeque<&'static str>>,
}

impl SeqRunner {
    fn new(current: &[&'static str]) -> Self {
        SeqRunner {
            inner: FakeRunner::new(),
            current: RefCell::new(current.iter().copied().collect()),
        }
    }
}

impl CommandRunner for SeqRunner {
    fn run(&self, p: &Path, a: &[&OsStr], e: &[(&str, &OsStr)]) -> anyhow::Result<Output> {
        if a.iter().any(|x| *x == "get-current-user") {
            let mut q = self.current.borrow_mut();
            let v = if q.len() > 1 {
                q.pop_front().unwrap()
            } else {
                q.front().copied().unwrap_or("0")
            };
            // Enregistré par le faux exécuteur, avec la valeur du moment.
            self.inner
                .expect("adb.exe", &["get-current-user"], out(0, ""));
            let _ = self.inner.run(p, a, e);
            return Ok(out(0, &format!("{v}\r\n")));
        }
        self.inner.run(p, a, e)
    }
    fn run_with_stdin(
        &self,
        p: &Path,
        a: &[&OsStr],
        e: &[(&str, &OsStr)],
        s: &str,
    ) -> anyhow::Result<Output> {
        self.inner.run_with_stdin(p, a, e, s)
    }
    fn run_interactive(&self, p: &Path, a: &[&OsStr], e: &[(&str, &OsStr)]) -> anyhow::Result<i32> {
        self.inner.run_interactive(p, a, e)
    }
    fn spawn(
        &self,
        p: &Path,
        a: &[&OsStr],
        e: &[(&str, &OsStr)],
        l: Option<&Path>,
    ) -> anyhow::Result<Child> {
        self.inner.spawn(p, a, e, l)
    }
}

#[test]
fn max_users_is_64() {
    assert_eq!(MAX_USERS, 64);
}

#[test]
fn quote_survives_spaces_accents_and_apostrophes() {
    assert_eq!(sh_quote("Mon Smurf"), "'Mon Smurf'");
    assert_eq!(sh_quote("l'Élise"), "'l'\\''Élise'");
    assert_eq!(sh_quote("l'Élise du Nord"), "'l'\\''Élise du Nord'");
    assert_eq!(sh_quote(""), "''");
}

#[test]
fn parses_android_outputs() {
    assert_eq!(
        parse_created_user("Success: created user id 11\n"),
        Some(11)
    );
    assert_eq!(
        parse_created_user("Success: created user id 12\r\n"),
        Some(12)
    );
    assert_eq!(parse_created_user("Error: couldn't create User.\n"), None);
    let users =
        parse_users("Users:\n\tUserInfo{0:Owner:c13} running\n\tUserInfo{10:Mon Smurf:410}\r\n");
    assert_eq!(
        users,
        vec![
            AndroidUser {
                id: 0,
                name: "Owner".to_string(),
                running: true
            },
            AndroidUser {
                id: 10,
                name: "Mon Smurf".to_string(),
                running: false
            },
        ]
    );
    assert_eq!(parse_max_users("Maximum supported users: 64\n"), Some(64));
    assert_eq!(parse_max_users("Maximum supported users: 1\r\n"), Some(1));
    assert_eq!(parse_max_users("garbage"), None);
}

#[test]
fn create_quotes_name_and_finishes_setup() {
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["pm", "create-user"],
        out(0, "Success: created user id 11\n"),
    );
    r.expect("adb.exe", &["settings", "put"], out(0, ""));
    r.expect(
        "adb.exe",
        &["pm", "list", "packages", PKG],
        out(0, &format!("package:{PKG}\n")),
    );
    r.expect(
        "adb.exe",
        &["install-existing"],
        out(0, "Package installed for user: 11\n"),
    );
    assert_eq!(create(&r, &cfg(), "Mon Smurf").unwrap(), 11);
    let calls = texts(&r);
    let create_call = &calls[0];
    let i = create_call.iter().position(|a| a == "create-user").unwrap();
    assert_eq!(create_call[i + 1], "'Mon Smurf'");
    assert_eq!(create_call.len(), i + 2);
    let lines = shell_lines(&r);
    assert_eq!(lines[0], "pm create-user 'Mon Smurf'");
    assert_eq!(
        lines[1],
        "settings put --user 11 secure user_setup_complete 1"
    );
    assert!(lines[2].starts_with("pm list packages"), "{lines:?}");
    assert_eq!(lines[3], format!("pm install-existing --user 11 '{PKG}'"));
    assert_eq!(lines.len(), 4);
}

#[test]
fn create_without_app_skips_install() {
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["pm", "create-user"],
        out(0, "Success: created user id 10\n"),
    );
    r.expect("adb.exe", &["settings", "put"], out(0, ""));
    r.expect("adb.exe", &["pm", "list", "packages", PKG], out(0, ""));
    assert_eq!(create(&r, &cfg(), "l'Élise").unwrap(), 10);
    let lines = shell_lines(&r);
    assert_eq!(lines[0], "pm create-user 'l'\\''Élise'");
    assert!(
        !lines.iter().any(|l| l.contains("install-existing")),
        "{lines:?}"
    );
}

#[test]
fn create_failure_shows_android_output() {
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["pm", "create-user"],
        out(1, "Error: couldn't create User: limit of 4 users reached\n"),
    );
    let e = create(&r, &cfg(), "Mon Smurf").unwrap_err().to_string();
    assert!(e.starts_with("Création du compte impossible : "), "{e}");
    assert!(e.contains("limit of 4 users"), "{e}");
    assert_eq!(texts(&r).len(), 1);
}

fn expect_prepare_ok(r: &FakeRunner, max: &str) {
    r.expect("adb.exe", &["root"], out(0, "restarting adbd as root\n"));
    r.expect("adb.exe", &["id", "-u"], out(0, "0\r\n"));
    r.expect("adb.exe", &["setprop"], out(0, ""));
    r.expect("adb.exe", &["get-max-users"], out(0, max));
}

#[test]
fn prepare_raises_user_limit() {
    let r = FakeRunner::new();
    expect_prepare_ok(&r, "Maximum supported users: 64\n");
    prepare(&r, &cfg()).unwrap();
    assert_eq!(
        shell_lines(&r),
        [
            "root",
            "id -u",
            "setprop fw.max_users 64",
            "pm get-max-users"
        ]
    );
}

#[test]
fn root_refused_is_french_error() {
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["root"],
        out(1, "adbd cannot run as root in production builds\n"),
    );
    let e = prepare(&r, &cfg()).unwrap_err().to_string();
    assert_eq!(
        e,
        "Cette image ne permet pas adb root : relance `riotdroid setup`."
    );
    assert_eq!(texts(&r).len(), 1);
}

#[test]
fn low_user_limit_is_reported() {
    let r = FakeRunner::new();
    expect_prepare_ok(&r, "Maximum supported users: 1\n");
    let e = prepare(&r, &cfg()).unwrap_err().to_string();
    assert_eq!(
        e,
        "Android limite les comptes à 1 : impossible d'en ajouter."
    );
}

#[test]
fn list_parses_users() {
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["pm", "list", "users"],
        out(
            0,
            "Users:\n\tUserInfo{0:Owner:c13} running\n\tUserInfo{11:Élise:410} running\n",
        ),
    );
    let users = list(&r, &cfg()).unwrap();
    assert_eq!(users.len(), 2);
    assert_eq!(users[1].id, 11);
    assert_eq!(users[1].name, "Élise");
    assert!(users[1].running);
    assert_eq!(shell_lines(&r), ["pm list users"]);
}

#[test]
fn remove_refuses_system_users_before_any_command() {
    let r = FakeRunner::new();
    for id in [0, 1, 9] {
        let e = remove(&r, &cfg(), id).unwrap_err().to_string();
        assert!(e.contains(&id.to_string()), "{e}");
    }
    assert!(r.calls().is_empty());
}

#[test]
fn remove_checks_android_answer() {
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["remove-user", "10"],
        out(0, "Success: removed user\n"),
    );
    r.expect(
        "adb.exe",
        &["remove-user", "12"],
        out(0, "Error: couldn't remove user id 12\n"),
    );
    remove(&r, &cfg(), 10).unwrap();
    let e = remove(&r, &cfg(), 12).unwrap_err().to_string();
    assert!(e.contains("couldn't remove user id 12"), "{e}");
    assert_eq!(shell_lines(&r), ["pm remove-user 10", "pm remove-user 12"]);
}

#[test]
fn switch_waits_then_stops_other_accounts() {
    let r = SeqRunner::new(&["0", "10"]);
    r.inner
        .expect("adb.exe", &["switch-user", "10"], out(0, ""));
    r.inner.expect(
        "adb.exe",
        &["am", "get-started-user-state", "10"],
        out(0, "RUNNING_UNLOCKED\r\n"),
    );
    r.inner.expect(
        "adb.exe",
        &["pm", "list", "users"],
        out(
            0,
            "Users:\n\tUserInfo{0:Owner:c13} running\n\tUserInfo{10:Mon Smurf:410} running\n\tUserInfo{11:Élise:410} running\n\tUserInfo{12:Autre:410}\n",
        ),
    );
    r.inner.expect("adb.exe", &["stop-user"], out(0, ""));
    switch_to(&r, &cfg(), 10, Duration::from_secs(5)).unwrap();
    let lines = shell_lines(&r.inner);
    assert_eq!(lines[0], "am switch-user 10");
    assert_eq!(
        lines.iter().filter(|l| *l == "am get-current-user").count(),
        2,
        "{lines:?}"
    );
    let stops: Vec<&String> = lines.iter().filter(|l| l.contains("stop-user")).collect();
    assert_eq!(stops, ["am stop-user 11"]);
    assert_eq!(lines.last().unwrap(), "am stop-user 11");
}

#[test]
fn switch_times_out() {
    let r = SeqRunner::new(&["0"]);
    r.inner.expect("adb.exe", &["switch-user"], out(0, ""));
    r.inner.expect(
        "adb.exe",
        &["get-started-user-state"],
        out(0, "RUNNING_LOCKED\n"),
    );
    let start = std::time::Instant::now();
    let e = switch_to(&r, &cfg(), 10, Duration::from_secs(0))
        .unwrap_err()
        .to_string();
    assert_eq!(e, "Le compte n'a pas démarré dans l'émulateur en 0 s (utilisateur ouvert : 0, état : RUNNING_LOCKED).");
    assert!(start.elapsed() < Duration::from_millis(500));
    assert!(!shell_lines(&r.inner)
        .iter()
        .any(|l| l.contains("stop-user")));
}

#[test]
fn ensure_app_installed_for_user() {
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["--user", "11"],
        out(0, &format!("package:{PKG}\n")),
    );
    assert!(ensure_app(&r, &cfg(), 11).unwrap());
    assert_eq!(
        shell_lines(&r),
        [format!("pm list packages --user 11 '{PKG}'")]
    );
}

#[test]
fn ensure_app_copies_from_owner_or_reports_missing() {
    let r = FakeRunner::new();
    r.expect("adb.exe", &["list", "--user", "11"], out(0, ""));
    r.expect(
        "adb.exe",
        &["install-existing"],
        out(0, "Package installed for user: 11\n"),
    );
    r.expect(
        "adb.exe",
        &["pm", "list", "packages", PKG],
        out(0, &format!("package:{PKG}\n")),
    );
    assert!(ensure_app(&r, &cfg(), 11).unwrap());
    assert_eq!(
        shell_lines(&r).last().unwrap(),
        &format!("pm install-existing --user 11 '{PKG}'")
    );

    let r = FakeRunner::new();
    r.expect("adb.exe", &["list", "--user", "11"], out(0, ""));
    r.expect("adb.exe", &["pm", "list", "packages", PKG], out(0, ""));
    assert!(!ensure_app(&r, &cfg(), 11).unwrap());
    assert!(!shell_lines(&r)
        .iter()
        .any(|l| l.contains("install-existing")));
}

#[test]
fn failed_setup_removes_the_new_user() {
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["pm", "create-user"],
        out(0, "Success: created user id 11\n"),
    );
    r.expect("adb.exe", &["settings", "put"], out(1, "boom\n"));
    r.expect(
        "adb.exe",
        &["remove-user", "11"],
        out(0, "Success: removed user\n"),
    );
    let e = create(&r, &cfg(), "Mon Smurf").unwrap_err().to_string();
    assert!(e.starts_with("Création du compte impossible"), "{e}");
    assert!(e.contains("boom"), "{e}");
    assert!(shell_lines(&r).iter().any(|l| l == "pm remove-user 11"));
}

#[test]
fn failed_stop_does_not_block_switch() {
    let r = SeqRunner::new(&["10"]);
    r.inner
        .expect("adb.exe", &["switch-user", "10"], out(0, ""));
    r.inner.expect(
        "adb.exe",
        &["get-started-user-state"],
        out(0, "RUNNING_UNLOCKED\n"),
    );
    r.inner.expect(
        "adb.exe",
        &["pm", "list", "users"],
        out(
            0,
            "Users:\n\tUserInfo{0:Owner:c13} running\n\tUserInfo{10:A:410} running\n\tUserInfo{11:B:410} running\n\tUserInfo{12:C:410} running\n",
        ),
    );
    r.inner
        .expect("adb.exe", &["stop-user", "11"], out(1, "Error: busy\n"));
    r.inner.expect("adb.exe", &["stop-user"], out(0, ""));
    switch_to(&r, &cfg(), 10, Duration::from_secs(0)).unwrap();
    let lines = shell_lines(&r.inner);
    let stops: Vec<&String> = lines.iter().filter(|l| l.contains("stop-user")).collect();
    assert_eq!(stops, ["am stop-user 11", "am stop-user 12"]);
}

/// Applis actives d'un utilisateur : deux inutiles, et le reste à garder.
const ENABLED: &str = "package:com.google.android.youtube\r\n\
package:com.android.chrome\r\n\
package:com.google.android.gms\r\n\
package:com.google.android.youtube.autre\r\n\
package:com.google.android.tts\r\n";

#[test]
fn lighten_disables_only_the_unneeded_apps_still_enabled() {
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["pm", "list", "packages", "-e"],
        out(0, ENABLED),
    );
    r.expect(
        "adb.exe",
        &["pm disable-user --user 10 com.google.android.youtube; pm disable-user --user 10 com.google.android.tts"],
        out(
            0,
            "Package com.google.android.youtube new state: disabled-user\n\
             Package com.google.android.tts new state: disabled-user\n",
        ),
    );
    lighten(&r, &cfg(), 10).unwrap();
    assert_eq!(r.calls().len(), 2);
    assert_eq!(shell_lines(&r)[0], "pm list packages -e --user 10");
}

#[test]
fn already_light_android_costs_one_command() {
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["pm", "list", "packages", "-e"],
        out(0, "package:com.android.chrome\n"),
    );
    lighten(&r, &cfg(), 0).unwrap();
    assert_eq!(r.calls().len(), 1);
}

#[test]
fn lighten_reports_what_android_refused() {
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["pm", "list", "packages", "-e"],
        out(0, ENABLED),
    );
    r.expect(
        "adb.exe",
        &[],
        out(
            0,
            "Package com.google.android.youtube new state: disabled-user\nException occurred\n",
        ),
    );
    let e = lighten(&r, &cfg(), 10).unwrap_err().to_string();
    assert!(e.contains("Exception occurred"), "{e}");
}

/// Riot Mobile, sa connexion (navigateur, services Google) et Android en dépendent.
#[test]
fn needed_apps_are_never_disabled() {
    for needed in [
        "com.riotgames.mobile.leagueconnect",
        "com.android.chrome",
        "com.google.android.webview",
        "com.google.android.gms",
        "com.google.android.gsf",
        "com.google.android.inputmethod.latin",
        "com.google.android.apps.nexuslauncher",
        "com.android.camera2",
        "com.android.systemui",
    ] {
        assert!(!UNNEEDED_APPS.contains(&needed), "{needed}");
    }
}

#[test]
fn account_is_polled_every_200_ms() {
    assert_eq!(ACCOUNT_POLL, Duration::from_millis(200));
}

#[test]
fn lightened_user_is_not_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let c = Config {
        sdk_dir: dir.path().join("sdk"),
        ..Config::default()
    };
    // Le dossier de l'appareil existe, sinon la mémoire n'est pas écrite.
    std::fs::create_dir_all(riotdroid::avd::avd_dir(&c)).unwrap();
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["pm", "list", "packages", "-e"],
        out(0, ENABLED),
    );
    r.expect(
        "adb.exe",
        &["pm disable-user --user 10 com.google.android.youtube; pm disable-user --user 10 com.google.android.tts"],
        out(
            0,
            "Package com.google.android.youtube new state: disabled-user\n\
             Package com.google.android.tts new state: disabled-user\n",
        ),
    );
    lighten(&r, &c, 10).unwrap();
    assert_eq!(r.calls().len(), 2);
    lighten(&r, &c, 10).unwrap();
    assert_eq!(r.calls().len(), 2, "déjà allégé : rien à relire");
    // Un autre utilisateur, lui, est relu.
    let autre = FakeRunner::new();
    autre.expect(
        "adb.exe",
        &["pm", "list", "packages", "-e"],
        out(0, ENABLED),
    );
    autre.expect(
        "adb.exe",
        &["pm disable-user --user 11 com.google.android.youtube; pm disable-user --user 11 com.google.android.tts"],
        out(0, "new state: disabled-user\nnew state: disabled-user\n"),
    );
    lighten(&autre, &c, 11).unwrap();
    assert_eq!(autre.calls().len(), 2, "un nouveau compte est allégé");
}
