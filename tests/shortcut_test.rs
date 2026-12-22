use riotdroid::runner::{FakeRunner, Output};
use riotdroid::shortcut::*;
use std::path::{Path, PathBuf};

fn out(status: i32, stdout: &str, stderr: &str) -> Output {
    Output {
        status,
        stdout: stdout.to_string(),
        stderr: stderr.to_string(),
    }
}

#[test]
fn exe_path_is_passed_by_environment_only() {
    let exe = Path::new("C:\\Users\\Jean Élise\\OneDrive\\Bureau dev\\riotdroid.exe");
    let r = FakeRunner::new();
    r.expect("powershell", &[], out(0, "C:\\x\\RiotDroid.lnk\r\n", ""));
    create_shortcut(&r, exe, None).unwrap();
    let calls = r.calls();
    assert_eq!(calls.len(), 1);
    let args: Vec<String> = calls[0]
        .1
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let path = exe.to_string_lossy();
    for a in &args {
        assert!(
            !a.contains(&*path),
            "le chemin ne doit pas être dans argv : {a}"
        );
    }
    assert!(args.contains(&SHORTCUT_SCRIPT.to_string()));
    assert!(args.iter().any(|a| a == "-NoProfile"));
    assert!(args.iter().any(|a| a == "-ExecutionPolicy"));
    assert!(args.iter().any(|a| a == "Bypass"));
    let envs = r.run_envs();
    assert_eq!(envs.len(), 1);
    let found = envs[0].iter().find(|(k, _)| k == "RIOTDROID_EXE").unwrap();
    assert_eq!(found.1, exe.as_os_str());
    assert!(!SHORTCUT_SCRIPT.contains(&*path));
}

#[test]
fn script_uses_real_desktop_folder() {
    assert!(SHORTCUT_SCRIPT.contains("GetFolderPath('Desktop')"));
    assert!(SHORTCUT_SCRIPT.contains("$env:RIOTDROID_EXE"));
    assert!(!SHORTCUT_SCRIPT.contains("$args"));
    assert!(SHORTCUT_SCRIPT.contains(SHORTCUT_NAME));
    assert!(SHORTCUT_SCRIPT.contains("WorkingDirectory"));
    assert!(SHORTCUT_SCRIPT.contains("IconLocation"));
    assert!(SHORTCUT_SCRIPT.contains("RiotDroid — Riot Mobile sur le PC"));
}

#[test]
fn returns_lnk_path_from_stdout() {
    let r = FakeRunner::new();
    r.expect(
        "powershell",
        &[],
        out(0, "C:\\Users\\x\\Desktop\\RiotDroid.lnk\r\n", ""),
    );
    let p = create_shortcut(&r, Path::new("C:\\a\\riotdroid.exe"), None).unwrap();
    assert_eq!(p, PathBuf::from("C:\\Users\\x\\Desktop\\RiotDroid.lnk"));
}

#[test]
fn powershell_failure_is_french_error() {
    let r = FakeRunner::new();
    r.expect("powershell", &[], out(1, "", "Accès refusé"));
    let err = create_shortcut(&r, Path::new("C:\\a\\riotdroid.exe"), None).unwrap_err();
    let text = format!("{err:#}");
    assert!(text.contains("raccourci"), "{text}");
    assert!(text.contains("Accès refusé"), "{text}");
}

#[test]
fn empty_stdout_is_french_error() {
    let r = FakeRunner::new();
    r.expect("powershell", &[], out(0, "  \r\n", ""));
    let err = create_shortcut(&r, Path::new("C:\\a\\riotdroid.exe"), None).unwrap_err();
    assert!(format!("{err:#}").contains("raccourci"));
}

fn arg_texts(r: &FakeRunner) -> Vec<String> {
    r.calls()[0]
        .1
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect()
}

#[test]
fn account_shortcut_name_and_env() {
    assert_eq!(
        shortcut_name(Some("Mon Smurf")),
        "RiotDroid - Mon Smurf.lnk"
    );
    assert_eq!(shortcut_name(Some("Élise")), "RiotDroid - Élise.lnk");
    let r = FakeRunner::new();
    r.expect(
        "powershell",
        &[],
        out(0, "C:\\x\\RiotDroid - Mon Smurf.lnk\r\n", ""),
    );
    let p = create_shortcut(&r, Path::new("C:\\a\\riotdroid.exe"), Some("Mon Smurf")).unwrap();
    assert_eq!(p, PathBuf::from("C:\\x\\RiotDroid - Mon Smurf.lnk"));
    let args = arg_texts(&r);
    for a in &args {
        assert!(
            !a.contains("Mon Smurf"),
            "le nom ne doit pas être dans argv : {a}"
        );
    }
    let script = args.iter().find(|a| a.contains("CreateShortcut")).unwrap();
    assert!(script.contains("--compte"), "{script}");
    assert!(script.contains("$env:RIOTDROID_ACCOUNT"), "{script}");
    assert!(script.contains("'RiotDroid - '"), "{script}");
    let envs = r.run_envs();
    let found = envs[0]
        .iter()
        .find(|(k, _)| k == ACCOUNT_ENV)
        .expect("RIOTDROID_ACCOUNT");
    assert_eq!(found.1, std::ffi::OsStr::new("Mon Smurf"));
    assert!(envs[0].iter().any(|(k, _)| k == "RIOTDROID_EXE"));
}

#[test]
fn menu_shortcut_has_no_account() {
    assert_eq!(shortcut_name(None), "RiotDroid.lnk");
    let r = FakeRunner::new();
    r.expect("powershell", &[], out(0, "C:\\x\\RiotDroid.lnk\r\n", ""));
    create_shortcut(&r, Path::new("C:\\a\\riotdroid.exe"), None).unwrap();
    let envs = r.run_envs();
    assert!(!envs[0].iter().any(|(k, _)| k == ACCOUNT_ENV));
    let args = arg_texts(&r);
    assert!(args.contains(&SHORTCUT_SCRIPT.to_string()));
    assert!(!SHORTCUT_SCRIPT.contains("RIOTDROID_ACCOUNT"));
    assert!(!SHORTCUT_SCRIPT.contains("--compte"));
}

#[test]
fn remove_shortcut_uses_literal_path_and_env() {
    let r = FakeRunner::new();
    r.expect("powershell", &[], out(0, "", ""));
    remove_shortcut(&r, "Mon Smurf").unwrap();
    let args = arg_texts(&r);
    for a in &args {
        assert!(!a.contains("Mon Smurf"), "{a}");
    }
    let script = args.iter().find(|a| a.contains("Remove-Item")).unwrap();
    assert!(script.contains("-LiteralPath"), "{script}");
    assert!(script.contains("GetFolderPath('Desktop')"), "{script}");
    let envs = r.run_envs();
    let found = envs[0].iter().find(|(k, _)| k == ACCOUNT_ENV).unwrap();
    assert_eq!(found.1, std::ffi::OsStr::new("Mon Smurf"));
}

#[test]
fn remove_shortcut_failure_is_french_error() {
    let r = FakeRunner::new();
    r.expect("powershell", &[], out(1, "", "Accès refusé"));
    let e = format!("{:#}", remove_shortcut(&r, "Main").unwrap_err());
    assert!(e.contains("raccourci"), "{e}");
    assert!(e.contains("Accès refusé"), "{e}");
}

#[test]
fn account_shortcuts_lists_names_from_the_real_desktop() {
    let r = FakeRunner::new();
    r.expect(
        "powershell",
        &[],
        out(0, "\u{feff}Test\r\nÉlise\r\n\r\n", ""),
    );
    assert_eq!(account_shortcuts(&r).unwrap(), ["Test", "Élise"]);
    let args = arg_texts(&r);
    assert!(args.contains(&LIST_SHORTCUTS_SCRIPT.to_string()));
    assert!(LIST_SHORTCUTS_SCRIPT.contains("GetFolderPath('Desktop')"));
    assert!(LIST_SHORTCUTS_SCRIPT.contains("'RiotDroid - *.lnk'"));
    assert!(LIST_SHORTCUTS_SCRIPT.contains("UTF8"));
}

#[test]
fn account_shortcuts_failure_is_french_error() {
    let r = FakeRunner::new();
    r.expect("powershell", &[], out(1, "", "Accès refusé"));
    let e = format!("{:#}", account_shortcuts(&r).unwrap_err());
    assert!(e.contains("raccourci"), "{e}");
    assert!(e.contains("Accès refusé"), "{e}");
}

#[test]
fn remove_menu_shortcut_only_targets_the_menu() {
    let r = FakeRunner::new();
    r.expect("powershell", &[], out(0, "", ""));
    remove_menu_shortcut(&r).unwrap();
    assert!(arg_texts(&r).contains(&REMOVE_MENU_SHORTCUT_SCRIPT.to_string()));
    assert!(REMOVE_MENU_SHORTCUT_SCRIPT.contains("'RiotDroid.lnk'"));
    assert!(REMOVE_MENU_SHORTCUT_SCRIPT.contains("-LiteralPath"));
    assert!(REMOVE_MENU_SHORTCUT_SCRIPT.contains("GetFolderPath('Desktop')"));

    let r = FakeRunner::new();
    r.expect("powershell", &[], out(1, "", "Accès refusé"));
    let e = format!("{:#}", remove_menu_shortcut(&r).unwrap_err());
    assert!(e.contains("Accès refusé"), "{e}");
}

/// La cible donnée au script pour chaque raccourci : menu, puis compte.
fn targets(exe: &Path) -> Vec<PathBuf> {
    [None, Some("Test")]
        .into_iter()
        .map(|account| {
            let r = FakeRunner::new();
            r.expect("powershell", &[], out(0, "C:\\x\\RiotDroid.lnk\r\n", ""));
            create_shortcut(&r, exe, account).unwrap();
            let envs = r.run_envs();
            let (_, target) = envs[0].iter().find(|(k, _)| k == EXE_ENV).unwrap();
            PathBuf::from(target)
        })
        .collect()
}

#[test]
fn shortcuts_open_the_window_program_next_to_the_exe() {
    let tmp = tempfile::tempdir().unwrap();
    let exe = tmp.path().join("riotdroid.exe");
    let window = tmp.path().join("riotdroidw.exe");
    std::fs::write(&window, "").unwrap();
    assert_eq!(window_program(&exe), window);
    assert_eq!(targets(&exe), [window.clone(), window]);
}

#[test]
fn shortcuts_open_the_exe_when_it_is_alone() {
    let tmp = tempfile::tempdir().unwrap();
    let exe = tmp.path().join("riotdroid.exe");
    // Un dossier de ce nom n'est pas le programme.
    std::fs::create_dir(tmp.path().join(WINDOW_PROGRAM)).unwrap();
    assert_eq!(window_program(&exe), exe);
    assert_eq!(targets(&exe), [exe.clone(), exe]);
}
