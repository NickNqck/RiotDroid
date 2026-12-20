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
    create_shortcut(&r, exe).unwrap();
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
    let p = create_shortcut(&r, Path::new("C:\\a\\riotdroid.exe")).unwrap();
    assert_eq!(p, PathBuf::from("C:\\Users\\x\\Desktop\\RiotDroid.lnk"));
}

#[test]
fn powershell_failure_is_french_error() {
    let r = FakeRunner::new();
    r.expect("powershell", &[], out(1, "", "Accès refusé"));
    let err = create_shortcut(&r, Path::new("C:\\a\\riotdroid.exe")).unwrap_err();
    let text = format!("{err:#}");
    assert!(text.contains("raccourci"), "{text}");
    assert!(text.contains("Accès refusé"), "{text}");
}

#[test]
fn empty_stdout_is_french_error() {
    let r = FakeRunner::new();
    r.expect("powershell", &[], out(0, "  \r\n", ""));
    let err = create_shortcut(&r, Path::new("C:\\a\\riotdroid.exe")).unwrap_err();
    assert!(format!("{err:#}").contains("raccourci"));
}
