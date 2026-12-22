use riotdroid::accounts::{Account, Registry};
use riotdroid::camera_install::{DLL_NAME, HELPER_NAME};
use riotdroid::config::Config;
use riotdroid::emulator::EXIT_WAIT;
use riotdroid::installation::*;
use riotdroid::runner::{FakeRunner, Output};
use riotdroid::sdk::SdkPaths;
use riotdroid::shortcut::*;
use std::cell::Cell;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tempfile::TempDir;

fn out(status: i32, stdout: &str) -> Output {
    Output {
        status,
        stdout: stdout.to_string(),
        stderr: String::new(),
    }
}

fn accounts(names: &[&str]) -> Registry {
    Registry {
        accounts: names
            .iter()
            .enumerate()
            .map(|(i, name)| Account {
                name: name.to_string(),
                user: 10 + i as u32,
            })
            .collect(),
    }
}

fn file(path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, "x").unwrap();
}

/// PowerShell qui réussit tout ; `desktop` = noms des raccourcis de comptes.
fn powershell_ok(r: &FakeRunner, desktop: &str) {
    r.expect("powershell", &[LIST_SHORTCUTS_SCRIPT], out(0, desktop));
    r.expect("powershell", &[SHORTCUT_SCRIPT], out(0, "menu.lnk"));
    r.expect("powershell", &[ACCOUNT_SHORTCUT_SCRIPT], out(0, "c.lnk"));
    r.expect("powershell", &[REMOVE_MENU_SHORTCUT_SCRIPT], out(0, ""));
    r.expect("powershell", &[REMOVE_SHORTCUT_SCRIPT], out(0, ""));
    r.expect("powershell", &[PATH_SCRIPT], out(0, ""));
}

/// (script, environnement) de chaque appel PowerShell.
fn scripts(r: &FakeRunner) -> Vec<(String, Vec<(String, String)>)> {
    r.calls()
        .iter()
        .zip(r.run_envs())
        .map(|((_, args), env)| {
            (
                args.last().unwrap().to_string_lossy().into_owned(),
                env.into_iter()
                    .map(|(k, v)| (k, v.to_string_lossy().into_owned()))
                    .collect(),
            )
        })
        .collect()
}

fn env_values(r: &FakeRunner, script: &str, key: &str) -> Vec<String> {
    scripts(r)
        .into_iter()
        .filter(|(s, _)| s == script)
        .flat_map(|(_, env)| env)
        .filter(|(k, _)| k == key)
        .map(|(_, v)| v)
        .collect()
}

struct Pc {
    _tmp: TempDir,
    exe: PathBuf,
    cfg: Config,
    data: DataDirs,
    camera: PathBuf,
    other: PathBuf,
}

/// Un PC factice : programme, données, sans SDK ni caméra.
fn pc() -> Pc {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let exe = root
        .join("Programs")
        .join("RiotDroid")
        .join("riotdroid.exe");
    file(&exe);
    let data = DataDirs {
        local: root.join("local").join("RiotDroid"),
        roaming: root.join("roaming").join("RiotDroid"),
    };
    file(&data.local.join("java").join("temoin"));
    file(&data.roaming.join("comptes.toml"));
    let cfg = Config {
        sdk_dir: data.local.join("sdk"),
        ..Config::default()
    };
    Pc {
        exe,
        cfg,
        data,
        camera: root.join("camera"),
        other: root.join("ailleurs"),
        _tmp: tmp,
    }
}

fn uninstall(pc: &Pc, r: &FakeRunner, reg: &Registry, erase: bool) -> Vec<String> {
    let erase = erase.then_some(&pc.data);
    before_uninstall_with(r, &pc.cfg, &pc.exe, reg, erase, Some(&pc.camera))
}

#[test]
fn installed_dir_needs_the_uninstaller() {
    let pc = pc();
    assert_eq!(installed_dir(&pc.exe), None);
    let dir = pc.exe.parent().unwrap();
    file(&dir.join(UNINSTALLER));
    assert_eq!(installed_dir(&pc.exe), Some(dir.to_path_buf()));
}

#[test]
fn after_install_repoints_existing_shortcuts_only() {
    let pc = pc();
    let r = FakeRunner::new();
    powershell_ok(&r, "test\r\nInconnu\r\n");
    let done = after_install(&r, &pc.exe, &accounts(&["Test", "Test2"]), None).unwrap();
    assert!(matches!(done, After::Done));
    assert_eq!(env_values(&r, SHORTCUT_SCRIPT, EXE_ENV).len(), 1);
    // Nom exact du registre ; rien pour Test2 (pas de raccourci) ni Inconnu.
    assert_eq!(
        env_values(&r, ACCOUNT_SHORTCUT_SCRIPT, ACCOUNT_ENV),
        ["Test"]
    );
}

#[test]
fn after_install_adds_the_command() {
    let pc = pc();
    let r = FakeRunner::new();
    powershell_ok(&r, "");
    after_install(&r, &pc.exe, &accounts(&[]), None).unwrap();
    let dir = pc.exe.parent().unwrap().to_string_lossy().into_owned();
    assert_eq!(
        env_values(&r, PATH_SCRIPT, "RIOTDROID_DIR"),
        std::slice::from_ref(&dir)
    );
    assert_eq!(env_values(&r, PATH_SCRIPT, "RIOTDROID_ADD"), ["1"]);
    assert!(!PATH_SCRIPT.contains(&dir));
    assert!(PATH_SCRIPT.contains("DoNotExpandEnvironmentNames"));
    assert!(PATH_SCRIPT.contains("'ExpandString'"));
}

#[test]
fn after_install_tries_everything_after_a_failure() {
    let pc = pc();
    let r = FakeRunner::new();
    r.expect("powershell", &[SHORTCUT_SCRIPT], out(1, ""));
    powershell_ok(&r, "Test\r\n");
    let e = after_install(&r, &pc.exe, &accounts(&["Test"]), None);
    let e = format!("{:#}", e.err().expect("échec partiel"));
    assert!(e.contains("raccourci"), "{e}");
    assert_eq!(
        env_values(&r, ACCOUNT_SHORTCUT_SCRIPT, ACCOUNT_ENV),
        ["Test"]
    );
    assert_eq!(env_values(&r, PATH_SCRIPT, "RIOTDROID_ADD"), ["1"]);
}

#[test]
fn after_install_reports_a_cargo_copy() {
    let pc = pc();
    let home = pc.other.clone();
    let copy = home.join(".cargo").join("bin").join("riotdroid.exe");
    file(&copy);
    let r = FakeRunner::new();
    powershell_ok(&r, "");
    match after_install(&r, &pc.exe, &accounts(&[]), Some(&home)).unwrap() {
        After::OtherCopy(found) => assert_eq!(found, copy),
        After::Done => panic!("copie de cargo non signalée"),
    }
    assert!(copy.is_file(), "le fichier est laissé");
}

#[test]
fn uninstall_keeps_data_by_default() {
    let pc = pc();
    let r = FakeRunner::new();
    powershell_ok(&r, "Ancien\r\n");
    let warnings = uninstall(&pc, &r, &accounts(&["Test"]), false);
    assert_eq!(warnings, Vec::<String>::new());
    assert!(pc.data.local.join("java").join("temoin").is_file());
    assert!(pc.data.roaming.join("comptes.toml").is_file());
    // Menu, comptes du registre et raccourcis restés sur le bureau.
    assert_eq!(
        env_values(&r, REMOVE_SHORTCUT_SCRIPT, ACCOUNT_ENV),
        ["Test", "Ancien"]
    );
    assert!(scripts(&r)
        .iter()
        .any(|(s, _)| s == REMOVE_MENU_SHORTCUT_SCRIPT));
    assert_eq!(env_values(&r, PATH_SCRIPT, "RIOTDROID_ADD"), ["0"]);
    // Sans SDK ni caméra : ni adb ni demande administrateur.
    assert!(r
        .calls()
        .iter()
        .all(|(p, _)| p.to_string_lossy().contains("powershell")));
}

#[test]
fn uninstall_erases_only_the_two_folders() {
    let mut pc = pc();
    pc.cfg.sdk_dir = pc.other.join("sdk");
    file(&pc.cfg.sdk_dir.join("temoin"));
    let voisin = pc.data.local.parent().unwrap().join("voisin");
    file(&voisin);
    let r = FakeRunner::new();
    powershell_ok(&r, "");
    let warnings = uninstall(&pc, &r, &accounts(&[]), true);
    assert!(!pc.data.local.exists());
    assert!(!pc.data.roaming.exists());
    assert!(voisin.is_file());
    assert!(pc.cfg.sdk_dir.join("temoin").is_file());
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    let sdk = pc.cfg.sdk_dir.to_string_lossy();
    assert!(warnings[0].contains(&*sdk), "{warnings:?}");
    assert!(warnings[0].contains("données des comptes"), "{warnings:?}");
    assert!(!warnings[0].contains("Java"), "{warnings:?}");
}

#[test]
fn external_sdk_warning_mentions_the_private_java_beside_it() {
    let mut pc = pc();
    pc.cfg.sdk_dir = pc.other.join("sdk");
    file(&pc.cfg.sdk_dir.join("temoin"));
    let java = pc.other.join("java");
    file(&java.join(".riotdroid"));
    let r = FakeRunner::new();
    powershell_ok(&r, "");
    let warnings = uninstall(&pc, &r, &accounts(&[]), true);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].contains(&*java.to_string_lossy()),
        "{warnings:?}"
    );
    assert!(java.join(".riotdroid").is_file());
}

#[test]
fn adb_server_is_left_alone_for_an_external_sdk() {
    let mut pc = pc();
    pc.cfg.sdk_dir = pc.other.join("sdk");
    file(&SdkPaths::new(&pc.cfg.sdk_dir).adb);
    let r = FakeRunner::new();
    powershell_ok(&r, "");
    r.expect("adb", &["devices"], out(0, "List of devices attached\n"));
    r.expect("adb", &["kill-server"], out(0, ""));
    uninstall(&pc, &r, &accounts(&[]), true);
    assert!(r.calls().iter().all(|(_, args)| args[0] != "kill-server"));
}

/// Efface avec une fausse horloge : le dossier reste bloqué pendant `locked`.
fn erase_locked_for(locked: Duration) -> (anyhow::Result<()>, Duration) {
    let start = Instant::now();
    let elapsed = Cell::new(Duration::ZERO);
    let remove = |_: &Path| {
        if elapsed.get() < locked {
            Err(std::io::Error::from(ErrorKind::PermissionDenied))
        } else {
            Ok(())
        }
    };
    let sleep = |d: Duration| elapsed.set(elapsed.get() + d);
    let now = || start + elapsed.get();
    let done = erase_folder_with(Path::new("donnees"), &remove, &sleep, &now);
    (done, elapsed.get())
}

#[test]
fn erase_waits_as_long_as_the_emulator_may_take_to_exit() {
    let (done, _) = erase_locked_for(EXIT_WAIT - Duration::from_secs(1));
    done.unwrap();
}

#[test]
fn erase_gives_up_after_the_deadline() {
    let (done, waited) = erase_locked_for(Duration::from_secs(3600));
    let e = format!("{:#}", done.unwrap_err());
    assert!(e.contains("donnees"), "{e}");
    assert!(waited >= EXIT_WAIT && waited < EXIT_WAIT + Duration::from_secs(2));
}

#[test]
fn erase_does_not_wait_when_nothing_is_locked() {
    let (done, waited) = erase_locked_for(Duration::ZERO);
    done.unwrap();
    assert_eq!(waited, Duration::ZERO);
}

#[test]
fn unreadable_config_warns_about_a_custom_sdk_only_when_erasing() {
    let error = anyhow::anyhow!("Configuration invalide : config.toml");
    let erasing = unreadable_config_warning(&error, true);
    assert!(erasing.contains("config.toml"), "{erasing}");
    assert!(
        erasing.contains("des données peuvent y rester"),
        "{erasing}"
    );
    let keeping = unreadable_config_warning(&error, false);
    assert!(keeping.contains("config.toml"), "{keeping}");
    assert!(!keeping.contains("peuvent y rester"), "{keeping}");
}

#[test]
fn uninstall_without_android_or_data_is_silent() {
    let pc = pc();
    std::fs::remove_dir_all(&pc.data.local).unwrap();
    std::fs::remove_dir_all(&pc.data.roaming).unwrap();
    let r = FakeRunner::new();
    powershell_ok(&r, "");
    assert_eq!(
        uninstall(&pc, &r, &accounts(&[]), true),
        Vec::<String>::new()
    );
}

#[test]
fn uninstall_stops_adb_before_erasing() {
    let pc = pc();
    file(&SdkPaths::new(&pc.cfg.sdk_dir).adb);
    let r = FakeRunner::new();
    powershell_ok(&r, "");
    r.expect("adb", &["devices"], out(0, "List of devices attached\n"));
    r.expect("adb", &["kill-server"], out(0, ""));
    assert_eq!(
        uninstall(&pc, &r, &accounts(&[]), true),
        Vec::<String>::new()
    );
    let calls = r.calls();
    assert_eq!(calls[0].1, ["devices"], "l'émulateur d'abord");
    assert_eq!(calls.last().unwrap().1, ["kill-server"]);
    assert!(!pc.data.local.exists());
}

#[test]
fn uninstall_continues_after_a_failure() {
    let pc = pc();
    file(&pc.camera.join(DLL_NAME));
    file(&pc.camera.join(HELPER_NAME));
    let r = FakeRunner::new();
    powershell_ok(&r, "");
    // Tout autre PowerShell, ici la demande administrateur, est refusé.
    r.expect("powershell", &[], out(1, ""));
    let warnings = uninstall(&pc, &r, &accounts(&["Test"]), true);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("caméra"), "{warnings:?}");
    assert_eq!(
        env_values(&r, REMOVE_SHORTCUT_SCRIPT, ACCOUNT_ENV),
        ["Test"]
    );
    assert_eq!(env_values(&r, PATH_SCRIPT, "RIOTDROID_ADD"), ["0"]);
    assert!(!pc.data.local.exists());
}
