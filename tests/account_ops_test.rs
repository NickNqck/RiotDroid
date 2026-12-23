use riotdroid::account_ops::*;
use riotdroid::accounts::{Account, Registry};
use riotdroid::app::NOT_INSTALLED;
use riotdroid::config::Config;
use riotdroid::menu::Selection;
use riotdroid::runner::{FakeRunner, Output};
use std::cell::RefCell;
use std::path::{Path, PathBuf};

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

/// Lignes de commande après `-s emulator-5556` (et `shell` s'il y est).
fn lines(r: &FakeRunner) -> Vec<String> {
    r.calls()
        .iter()
        .map(|(_, a)| {
            let a: Vec<String> = a.iter().map(|s| s.to_string_lossy().into_owned()).collect();
            if a.get(2).map(String::as_str) == Some("shell") {
                a[3..].join(" ")
            } else {
                a[2..].join(" ")
            }
        })
        .collect()
}

fn expect_prepare_ok(r: &FakeRunner) {
    r.expect("adb.exe", &["root"], out(0, "restarting adbd as root\n"));
    r.expect("adb.exe", &["id", "-u"], out(0, "0\r\n"));
    r.expect("adb.exe", &["setprop"], out(0, ""));
    r.expect(
        "adb.exe",
        &["get-max-users"],
        out(0, "Maximum supported users: 64\n"),
    );
}

fn expect_create_ok(r: &FakeRunner, id: u32) {
    r.expect(
        "adb.exe",
        &["pm", "create-user"],
        out(0, &format!("Success: created user id {id}\n")),
    );
    r.expect("adb.exe", &["settings", "put"], out(0, ""));
    // Utilisateurs Android, si le test ne les a pas déjà programmés.
    expect_users(r, &[]);
    // Riot Mobile pas encore installé pour le propriétaire.
    r.expect("adb.exe", &["pm", "list", "packages", PKG], out(0, ""));
}

fn registry_with(dir: &Path, accounts: &[(&str, u32)]) -> PathBuf {
    let path = dir.join("comptes.toml");
    let reg = Registry {
        accounts: accounts
            .iter()
            .map(|(n, u)| Account::new(n.to_string(), *u))
            .collect(),
    };
    reg.save(&path).unwrap();
    path
}

fn no_shortcut(_: &str) -> anyhow::Result<PathBuf> {
    panic!("aucun raccourci attendu");
}

#[test]
fn bad_name_never_starts_the_emulator() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("comptes.toml");
    let r = FakeRunner::new();
    let e = add(&r, &cfg(), &path, "a/b", &no_shortcut).unwrap_err();
    assert!(format!("{e:#}").contains("Nom de compte invalide"), "{e:#}");
    assert!(r.calls().is_empty());
    assert!(!path.exists());
}

#[test]
fn duplicate_name_never_starts_the_emulator() {
    let dir = tempfile::tempdir().unwrap();
    let path = registry_with(dir.path(), &[("Main", 10)]);
    let r = FakeRunner::new();
    let e = add(&r, &cfg(), &path, "MAIN", &no_shortcut).unwrap_err();
    assert!(format!("{e:#}").contains("existe déjà"), "{e:#}");
    assert!(r.calls().is_empty());
    let e = check_new_name(&path, "main").unwrap_err();
    assert!(format!("{e:#}").contains("existe déjà"), "{e:#}");
}

#[test]
fn broken_registry_is_reported_before_the_emulator() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("comptes.toml");
    std::fs::write(&path, "pas du toml [[[").unwrap();
    let r = FakeRunner::new();
    let e = add(&r, &cfg(), &path, "Main", &no_shortcut).unwrap_err();
    assert!(format!("{e:#}").contains("illisible"), "{e:#}");
    assert!(r.calls().is_empty());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "pas du toml [[[");
}

#[test]
fn add_registers_after_android_success() {
    let dir = tempfile::tempdir().unwrap();
    let path = registry_with(dir.path(), &[("Autre", 11)]);
    let r = FakeRunner::new();
    expect_prepare_ok(&r);
    expect_users(&r, &[(11, "Autre")]);
    expect_create_ok(&r, 12);
    let asked = RefCell::new(Vec::new());
    let shortcut = |n: &str| -> anyhow::Result<PathBuf> {
        asked.borrow_mut().push(n.to_string());
        Ok(PathBuf::from("C:\\x.lnk"))
    };
    let acc = add(&r, &cfg(), &path, "Mon Smurf", &shortcut).unwrap();
    assert_eq!(acc, Account::new("Mon Smurf".to_string(), 12));
    let reg = Registry::load(&path).unwrap();
    assert_eq!(reg.accounts.len(), 2);
    assert_eq!(reg.find("Autre").unwrap().user, 11);
    assert_eq!(reg.find("Mon Smurf").unwrap().user, 12);
    assert_eq!(*asked.borrow(), vec!["Mon Smurf".to_string()]);
    let l = lines(&r);
    assert_eq!(l[0], "root");
    assert!(
        l.contains(&"pm create-user 'Mon Smurf'".to_string()),
        "{l:?}"
    );
}

#[test]
fn shortcut_failure_is_only_a_warning() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("comptes.toml");
    let r = FakeRunner::new();
    expect_prepare_ok(&r);
    expect_create_ok(&r, 10);
    let failing = |_: &str| -> anyhow::Result<PathBuf> { anyhow::bail!("Accès refusé") };
    add(&r, &cfg(), &path, "Main", &failing).unwrap();
    assert_eq!(
        Registry::load(&path).unwrap().find("Main").unwrap().user,
        10
    );
}

#[test]
fn android_failure_leaves_registry_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let path = registry_with(dir.path(), &[("Autre", 11)]);
    let before = std::fs::read_to_string(&path).unwrap();
    let r = FakeRunner::new();
    expect_prepare_ok(&r);
    expect_users(&r, &[(11, "Autre")]);
    r.expect(
        "adb.exe",
        &["pm", "create-user"],
        out(
            0,
            "Error: couldn't create User: Cannot add more users. limit of 4 users\n",
        ),
    );
    let e = add(&r, &cfg(), &path, "Main", &no_shortcut).unwrap_err();
    assert!(format!("{e:#}").contains("limit of 4 users"), "{e:#}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
}

#[test]
fn limit_not_raised_leaves_registry_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let path = registry_with(dir.path(), &[("Autre", 11)]);
    let before = std::fs::read_to_string(&path).unwrap();
    let r = FakeRunner::new();
    r.expect("adb.exe", &["root"], out(0, "restarting adbd as root\n"));
    r.expect("adb.exe", &["id", "-u"], out(0, "0\r\n"));
    r.expect("adb.exe", &["setprop"], out(0, ""));
    r.expect(
        "adb.exe",
        &["get-max-users"],
        out(0, "Maximum supported users: 1\n"),
    );
    let e = add(&r, &cfg(), &path, "Main", &no_shortcut).unwrap_err();
    assert!(format!("{e:#}").contains('1'), "{e:#}");
    assert!(!lines(&r).iter().any(|l| l.contains("create-user")));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
}

#[test]
fn registry_broken_during_creation_is_not_overwritten_and_cites_id() {
    let dir = tempfile::tempdir().unwrap();
    let path = registry_with(dir.path(), &[("Autre", 11)]);
    let r = FakeRunner::new();
    expect_prepare_ok(&r);
    expect_users(&r, &[(11, "Autre")]);
    expect_create_ok(&r, 12);
    // Le fichier s'abîme pendant `pm create-user` (après les vérifications
    // du nom) : l'erreur cite l'id créé et le fichier n'est pas écrasé.
    let p2 = path.clone();
    let shortcut = |_: &str| -> anyhow::Result<PathBuf> { panic!("pas de raccourci") };
    let broken = "[[compte]]\nnom = 3\n";
    let e = add_with_hook(&r, &path, "Main", &shortcut, || {
        std::fs::write(&p2, broken).unwrap()
    });
    let text = format!("{e:#}");
    assert!(text.contains("12"), "{text}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);
}

/// Lance `add` en abîmant le registre au moment de `pm create-user`.
fn add_with_hook(
    r: &FakeRunner,
    path: &Path,
    name: &str,
    shortcut: &ShortcutFn,
    hook: impl Fn(),
) -> anyhow::Error {
    struct Hooked<'a, F: Fn()> {
        inner: &'a FakeRunner,
        hook: F,
    }
    impl<F: Fn()> riotdroid::runner::CommandRunner for Hooked<'_, F> {
        fn run(
            &self,
            p: &Path,
            a: &[&std::ffi::OsStr],
            e: &[(&str, &std::ffi::OsStr)],
        ) -> anyhow::Result<Output> {
            if a.iter().any(|x| *x == "create-user") {
                (self.hook)();
            }
            self.inner.run(p, a, e)
        }
        fn run_with_stdin(
            &self,
            p: &Path,
            a: &[&std::ffi::OsStr],
            e: &[(&str, &std::ffi::OsStr)],
            s: &str,
        ) -> anyhow::Result<Output> {
            self.inner.run_with_stdin(p, a, e, s)
        }
        fn run_interactive(
            &self,
            p: &Path,
            a: &[&std::ffi::OsStr],
            e: &[(&str, &std::ffi::OsStr)],
        ) -> anyhow::Result<i32> {
            self.inner.run_interactive(p, a, e)
        }
        fn spawn(
            &self,
            p: &Path,
            a: &[&std::ffi::OsStr],
            e: &[(&str, &std::ffi::OsStr)],
            l: Option<&Path>,
        ) -> anyhow::Result<std::process::Child> {
            self.inner.spawn(p, a, e, l)
        }
    }
    let h = Hooked { inner: r, hook };
    add(&h, &cfg(), path, name, shortcut).unwrap_err()
}

#[test]
fn remove_needs_exact_name() {
    let dir = tempfile::tempdir().unwrap();
    let path = registry_with(dir.path(), &[("Main", 10), ("Autre", 11)]);
    let unshortcuts = RefCell::new(Vec::new());
    let unshortcut = |n: &str| -> anyhow::Result<()> {
        unshortcuts.borrow_mut().push(n.to_string());
        Ok(())
    };

    // Refus : rien n'est touché, l'émulateur n'est pas contacté.
    let r = FakeRunner::new();
    let prompts = RefCell::new(Vec::new());
    let no = |p: &str| {
        prompts.borrow_mut().push(p.to_string());
        false
    };
    remove(&r, &cfg(), &path, "main", &no, &unshortcut).unwrap();
    assert!(r.calls().is_empty());
    assert_eq!(Registry::load(&path).unwrap().accounts.len(), 2);
    assert!(unshortcuts.borrow().is_empty());
    // La question cite le nom exact du registre, pas la saisie.
    assert_eq!(
        prompts.borrow()[0],
        "Supprimer le compte « Main » et toutes ses données ? Tape son nom pour confirmer : "
    );

    // Accord : pm remove-user 10, compte retiré, raccourci retiré.
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["list", "users"],
        out(
            0,
            "Users:\n\tUserInfo{0:Owner:c13} running\n\tUserInfo{10:Main:410}\n\tUserInfo{11:Autre:410}\n",
        ),
    );
    r.expect(
        "adb.exe",
        &["remove-user"],
        out(0, "Success: removed user\n"),
    );
    remove(&r, &cfg(), &path, "Main", &|_| true, &unshortcut).unwrap();
    assert!(lines(&r).contains(&"pm remove-user 10".to_string()));
    assert!(lines(&r).contains(&"emu avd snapshot delete riotdroid".to_string()));
    let reg = Registry::load(&path).unwrap();
    assert!(reg.find("Main").is_none());
    assert_eq!(reg.find("Autre").unwrap().user, 11);
    assert_eq!(*unshortcuts.borrow(), vec!["Main".to_string()]);
}

#[test]
fn typed_confirmation_is_exact() {
    assert!(typed_confirms("Mon Smurf", "Mon Smurf"));
    assert!(typed_confirms("Mon Smurf\r\n", "Mon Smurf"));
    assert!(!typed_confirms("mon smurf", "Mon Smurf"));
    assert!(!typed_confirms("Mon Smurf ", "Mon Smurf"));
    assert!(!typed_confirms("", "Mon Smurf"));
}

#[test]
fn remove_unknown_account_touches_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = registry_with(dir.path(), &[("Main", 10)]);
    let r = FakeRunner::new();
    let e = remove(&r, &cfg(), &path, "Zed", &|_| true, &|_| Ok(())).unwrap_err();
    assert_eq!(format!("{e:#}"), "Compte « Zed » inconnu.");
    assert!(r.calls().is_empty());
}

#[test]
fn remove_already_missing_user_still_unregisters() {
    let dir = tempfile::tempdir().unwrap();
    let path = registry_with(dir.path(), &[("Main", 10), ("Autre", 11)]);
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["list", "users"],
        out(
            0,
            "Users:\n\tUserInfo{0:Owner:c13} running\n\tUserInfo{11:Autre:410}\n",
        ),
    );
    let failing = |_: &str| -> anyhow::Result<()> { anyhow::bail!("Accès refusé") };
    remove(&r, &cfg(), &path, "Main", &|_| true, &failing).unwrap();
    assert!(!lines(&r).iter().any(|l| l.contains("remove-user")));
    let reg = Registry::load(&path).unwrap();
    assert!(reg.find("Main").is_none());
    assert!(reg.find("Autre").is_some());
}

#[test]
fn remove_android_failure_keeps_registry() {
    let dir = tempfile::tempdir().unwrap();
    let path = registry_with(dir.path(), &[("Main", 10)]);
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["list", "users"],
        out(0, "Users:\n\tUserInfo{10:Main:410}\n"),
    );
    r.expect(
        "adb.exe",
        &["remove-user"],
        out(0, "Error: couldn't remove user id 10\n"),
    );
    remove(&r, &cfg(), &path, "Main", &|_| true, &|_| {
        panic!("pas de raccourci")
    })
    .unwrap_err();
    assert!(Registry::load(&path).unwrap().find("Main").is_some());
}

#[test]
fn missing_android_user_is_explained() {
    let dir = tempfile::tempdir().unwrap();
    let path = registry_with(dir.path(), &[("Mon Smurf", 10)]);
    let r = FakeRunner::new();
    expect_prepare_ok(&r);
    r.expect(
        "adb.exe",
        &["list", "users"],
        out(0, "Users:\n\tUserInfo{0:Owner:c13} running\n"),
    );
    let sel = Selection::Existing(Account::new("Mon Smurf".to_string(), 10));
    let e = format!(
        "{:#}",
        enter(&r, &cfg(), &path, &sel, &no_shortcut).unwrap_err()
    );
    assert_eq!(
        e,
        "Le compte « Mon Smurf » n'existe plus dans l'émulateur : supprime-le avec \
         `riotdroid compte supprimer \"Mon Smurf\"` puis recrée-le."
    );
    assert!(!lines(&r).iter().any(|l| l.contains("switch-user")));
}

fn expect_switch_ok(r: &FakeRunner, id: u32) {
    r.expect(
        "adb.exe",
        &["list", "users"],
        out(
            0,
            &format!("Users:\n\tUserInfo{{0:Owner:c13}} running\n\tUserInfo{{{id}:Main:410}}\n"),
        ),
    );
    r.expect("adb.exe", &["switch-user"], out(0, ""));
    r.expect("adb.exe", &["get-current-user"], out(0, &format!("{id}\n")));
    r.expect(
        "adb.exe",
        &["get-started-user-state"],
        out(0, "RUNNING_UNLOCKED\n"),
    );
}

#[test]
fn enter_switches_then_checks_app() {
    let dir = tempfile::tempdir().unwrap();
    let path = registry_with(dir.path(), &[("Main", 10)]);
    let r = FakeRunner::new();
    expect_prepare_ok(&r);
    expect_switch_ok(&r, 10);
    r.expect(
        "adb.exe",
        &["packages", "--user", "10"],
        out(0, &format!("package:{PKG}\n")),
    );
    let acc = Account::new("Main".to_string(), 10);
    let got = enter(
        &r,
        &cfg(),
        &path,
        &Selection::Existing(acc.clone()),
        &no_shortcut,
    )
    .unwrap();
    assert_eq!(got, acc);
    let l = lines(&r);
    let pos = |what: &str| {
        l.iter()
            .position(|x| x.starts_with(what))
            .unwrap_or_else(|| panic!("{what} absent : {l:?}"))
    };
    assert_eq!(pos("root"), 0);
    assert!(pos("setprop fw.max_users 64") < pos("am switch-user 10"));
    assert!(pos("am switch-user 10") < pos("pm list packages --user 10"));
    assert!(!l
        .iter()
        .any(|x| x.contains("monkey") || x.contains("vending")));
}

#[test]
fn enter_without_app_is_not_installed() {
    let dir = tempfile::tempdir().unwrap();
    let path = registry_with(dir.path(), &[("Main", 10)]);
    let r = FakeRunner::new();
    expect_prepare_ok(&r);
    expect_switch_ok(&r, 10);
    r.expect("adb.exe", &["packages", "--user", "10"], out(0, ""));
    r.expect("adb.exe", &["pm", "list", "packages", PKG], out(0, ""));
    let acc = Account::new("Main".to_string(), 10);
    let e = enter(&r, &cfg(), &path, &Selection::Existing(acc), &no_shortcut).unwrap_err();
    assert_eq!(format!("{e:#}"), NOT_INSTALLED);
    assert!(!lines(&r).iter().any(|x| x.contains("vending")));
}

#[test]
fn enter_new_creates_registers_and_switches() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("comptes.toml");
    let r = FakeRunner::new();
    expect_prepare_ok(&r);
    expect_create_ok(&r, 10);
    expect_switch_ok(&r, 10);
    r.expect(
        "adb.exe",
        &["packages", "--user", "10"],
        out(0, &format!("package:{PKG}\n")),
    );
    let asked = RefCell::new(Vec::new());
    let shortcut = |n: &str| -> anyhow::Result<PathBuf> {
        asked.borrow_mut().push(n.to_string());
        Ok(PathBuf::from("C:\\x.lnk"))
    };
    let acc = enter(
        &r,
        &cfg(),
        &path,
        &Selection::New("Élise".to_string()),
        &shortcut,
    )
    .unwrap();
    assert_eq!(acc.user, 10);
    assert_eq!(
        Registry::load(&path).unwrap().find("Élise").unwrap().user,
        10
    );
    assert_eq!(*asked.borrow(), vec!["Élise".to_string()]);
    let l = lines(&r);
    // L'émulateur n'est pas relancé : un seul `adb root`.
    assert_eq!(l.iter().filter(|x| *x == "root").count(), 1);
    let create = l
        .iter()
        .position(|x| x.starts_with("pm create-user"))
        .unwrap();
    let switch = l
        .iter()
        .position(|x| x.starts_with("am switch-user"))
        .unwrap();
    assert!(create < switch, "{l:?}");
}

/// Android : propriétaire, puis les utilisateurs donnés (id, nom).
fn expect_users(r: &FakeRunner, users: &[(u32, &str)]) {
    let mut text = "Users:\n\tUserInfo{0:Owner:c13} running\n".to_string();
    for (id, name) in users {
        text.push_str(&format!("\tUserInfo{{{id}:{name}:410}}\n"));
    }
    r.expect("adb.exe", &["list", "users"], out(0, &text));
}

fn remove_user_calls(r: &FakeRunner) -> usize {
    lines(r)
        .iter()
        .filter(|l| l.contains("remove-user"))
        .count()
}

#[test]
fn remove_never_erases_a_user_that_reused_the_id() {
    // Appareil recréé : l'id 10 de « Main » est maintenant celui de « Smurf ».
    let dir = tempfile::tempdir().unwrap();
    let path = registry_with(dir.path(), &[("Main", 10)]);
    let r = FakeRunner::new();
    expect_users(&r, &[(10, "Smurf")]);
    r.expect(
        "adb.exe",
        &["remove-user"],
        out(0, "Success: removed user\n"),
    );
    remove(&r, &cfg(), &path, "Main", &|_| true, &|_| Ok(())).unwrap();
    assert_eq!(remove_user_calls(&r), 0);
    assert!(Registry::load(&path).unwrap().find("Main").is_none());
}

#[test]
fn enter_refuses_a_user_that_reused_the_id() {
    let dir = tempfile::tempdir().unwrap();
    let path = registry_with(dir.path(), &[("Main", 10)]);
    let r = FakeRunner::new();
    expect_prepare_ok(&r);
    expect_users(&r, &[(10, "Smurf")]);
    let sel = Selection::Existing(Account::new("Main".to_string(), 10));
    let e = format!(
        "{:#}",
        enter(&r, &cfg(), &path, &sel, &no_shortcut).unwrap_err()
    );
    assert_eq!(
        e,
        "Le compte « Main » n'existe plus dans l'émulateur : supprime-le avec \
         `riotdroid compte supprimer \"Main\"` puis recrée-le."
    );
    assert!(!lines(&r).iter().any(|l| l.contains("switch-user")));
    assert_eq!(remove_user_calls(&r), 0);
}

#[test]
fn add_refuses_while_a_stale_account_could_share_the_new_id() {
    // « Main » (10) n'existe plus dans Android : le prochain utilisateur
    // créé recevrait l'id 10.
    let dir = tempfile::tempdir().unwrap();
    let path = registry_with(dir.path(), &[("Main", 10)]);
    let before = std::fs::read_to_string(&path).unwrap();
    let r = FakeRunner::new();
    expect_prepare_ok(&r);
    expect_users(&r, &[]);
    expect_create_ok(&r, 10);
    let e = format!(
        "{:#}",
        add(&r, &cfg(), &path, "Smurf", &no_shortcut).unwrap_err()
    );
    assert_eq!(
        e,
        "Le compte « Main » n'existe plus dans l'émulateur (utilisateur Android 10) : \
         supprime-le avec `riotdroid compte supprimer \"Main\"` avant d'ajouter un compte."
    );
    assert!(!lines(&r).iter().any(|l| l.contains("create-user")));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
}

#[test]
fn full_user_limit_is_clear_before_create() {
    let dir = tempfile::tempdir().unwrap();
    let path = registry_with(dir.path(), &[("A", 10), ("B", 11)]);
    let before = std::fs::read_to_string(&path).unwrap();
    let r = FakeRunner::new();
    r.expect("adb.exe", &["root"], out(0, "restarting adbd as root\n"));
    r.expect("adb.exe", &["id", "-u"], out(0, "0\r\n"));
    r.expect("adb.exe", &["setprop"], out(0, ""));
    r.expect(
        "adb.exe",
        &["get-max-users"],
        out(0, "Maximum supported users: 3\n"),
    );
    expect_users(&r, &[(10, "A"), (11, "B")]);
    expect_create_ok(&r, 12);
    let e = format!(
        "{:#}",
        add(&r, &cfg(), &path, "C", &no_shortcut).unwrap_err()
    );
    assert_eq!(
        e,
        "Android limite les comptes à 2 : supprime un compte ou réduis le nombre de comptes."
    );
    assert!(!lines(&r).iter().any(|l| l.contains("create-user")));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
}

#[test]
fn enter_lightens_android_before_switching() {
    let dir = tempfile::tempdir().unwrap();
    let path = registry_with(dir.path(), &[("Main", 10)]);
    let r = FakeRunner::new();
    expect_prepare_ok(&r);
    expect_users(&r, &[(10, "Main")]);
    r.expect(
        "adb.exe",
        &["pm", "list", "packages", "-e"],
        out(0, "package:com.google.android.youtube\n"),
    );
    for user in [0, 10] {
        r.expect(
            "adb.exe",
            &[&format!(
                "pm disable-user --user {user} com.google.android.youtube"
            )],
            // Un refus d'Android n'empêche pas d'ouvrir le compte.
            out(1, ""),
        );
    }
    expect_switch_ok(&r, 10);
    r.expect(
        "adb.exe",
        &["pm", "list", "packages"],
        out(0, &format!("package:{PKG}\n")),
    );
    let sel = Selection::Existing(Account::new("Main".to_string(), 10));
    enter(&r, &cfg(), &path, &sel, &no_shortcut).unwrap();
    let lines = lines(&r);
    let at = |text: &str| lines.iter().position(|l| l == text).expect(text);
    let switch = at("am switch-user 10");
    assert!(at("pm disable-user --user 0 com.google.android.youtube") < switch);
    assert!(at("pm disable-user --user 10 com.google.android.youtube") < switch);
}

#[test]
fn rename_keeps_the_android_name_and_moves_the_shortcut() {
    let dir = tempfile::tempdir().unwrap();
    let path = registry_with(dir.path(), &[("Test", 10)]);
    let moved = RefCell::new(Vec::new());
    let shortcuts = |old: &str, new: &str| -> anyhow::Result<()> {
        moved.borrow_mut().push((old.to_string(), new.to_string()));
        Ok(())
    };
    let renamed = rename(&path, "Test", "Principal", &shortcuts).unwrap();
    assert_eq!(
        (renamed.name.as_str(), renamed.user, renamed.android_name()),
        ("Principal", 10, "Test")
    );
    assert_eq!(
        *moved.borrow(),
        vec![("Test".to_string(), "Principal".to_string())]
    );
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("nom_android = \"Test\""), "{text}");
}

#[test]
fn rename_survives_a_shortcut_failure() {
    let dir = tempfile::tempdir().unwrap();
    let path = registry_with(dir.path(), &[("Test", 10)]);
    let failing = |_: &str, _: &str| -> anyhow::Result<()> { anyhow::bail!("PowerShell absent") };
    let renamed = rename(&path, "Test", "Principal", &failing).unwrap();
    assert_eq!(renamed.name, "Principal");
    let reg = Registry::load(&path).unwrap();
    assert!(reg.find("Principal").is_some());
    assert!(reg.find("Test").is_none());
}

#[test]
fn remove_finds_the_android_user_under_its_old_name() {
    let dir = tempfile::tempdir().unwrap();
    let path = registry_with(dir.path(), &[("Test", 10)]);
    rename_on_disk(&path, "Test", "Principal");
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["list", "users"],
        out(
            0,
            "Users:\n\tUserInfo{0:Owner:c13} running\n\tUserInfo{10:Test:410}\n",
        ),
    );
    r.expect(
        "adb.exe",
        &["remove-user"],
        out(0, "Success: removed user\n"),
    );
    let unshortcut = |_: &str| -> anyhow::Result<()> { Ok(()) };
    remove(&r, &cfg(), &path, "Principal", &|_| true, &unshortcut).unwrap();
    assert_eq!(remove_user_calls(&r), 1);
}

/// Renomme sans raccourci, pour préparer un registre.
fn rename_on_disk(path: &Path, old: &str, new: &str) {
    let no = |_: &str, _: &str| -> anyhow::Result<()> { Ok(()) };
    rename(path, old, new, &no).unwrap();
}
