use riotdroid::runner::{CommandRunner, FakeRunner, Output, SystemRunner};
use std::ffi::{OsStr, OsString};
use std::path::Path;

fn out(stdout: &str) -> Output {
    Output {
        status: 0,
        stdout: stdout.to_string(),
        stderr: String::new(),
    }
}

#[test]
fn runner_passes_path_with_spaces_as_single_arg() {
    let fake = FakeRunner::new();
    fake.expect("sdkmanager.bat", &[], out("ok"));
    let path = "C:\\Users\\Jean Élise\\sdk";
    let arg = OsString::from(path);
    fake.run(
        Path::new("C:\\sdk\\cmdline-tools\\bin\\sdkmanager.bat"),
        &[OsStr::new("--sdk_root"), arg.as_os_str()],
        &[],
    )
    .unwrap();
    let calls = fake.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1.len(), 2);
    assert_eq!(calls[0].1[1], OsString::from(path));
}

#[test]
fn fake_returns_programmed_output_by_suffix_and_args() {
    let fake = FakeRunner::new();
    fake.expect("adb", &["devices"], out("liste"));
    fake.expect("adb", &["shell"], out("shell"));
    let r = fake
        .run(
            Path::new("/x/platform-tools/adb"),
            &[OsStr::new("shell"), OsStr::new("ls")],
            &[],
        )
        .unwrap();
    assert_eq!(r.stdout, "shell");
    let r = fake
        .run(Path::new("/x/adb"), &[OsStr::new("devices")], &[])
        .unwrap();
    assert_eq!(r.stdout, "liste");
}

#[test]
fn fake_unexpected_call_is_an_error_and_recorded() {
    let fake = FakeRunner::new();
    assert!(fake.run(Path::new("inconnu"), &[], &[]).is_err());
    assert_eq!(fake.calls().len(), 1);
}

#[test]
fn fake_run_with_stdin_and_interactive_are_recorded() {
    let fake = FakeRunner::new();
    fake.expect("tool", &[], out("x"));
    let r = fake
        .run_with_stdin(Path::new("tool"), &[], &[], "entrée")
        .unwrap();
    assert_eq!(r.stdout, "x");
    assert_eq!(
        fake.run_interactive(Path::new("tool"), &[], &[]).unwrap(),
        0
    );
    assert_eq!(fake.calls().len(), 2);
    assert_eq!(fake.stdin_calls(), vec!["entrée".to_string()]);
}

#[cfg(windows)]
#[test]
fn system_runner_captures_stdout() {
    let r = SystemRunner
        .run(
            Path::new("cmd"),
            &[OsStr::new("/C"), OsStr::new("echo bonjour")],
            &[],
        )
        .unwrap();
    assert_eq!(r.stdout.trim(), "bonjour");
    assert_eq!(r.status, 0);
}

#[cfg(unix)]
#[test]
fn system_runner_captures_stdout_unix() {
    let r = SystemRunner
        .run(
            Path::new("sh"),
            &[OsStr::new("-c"), OsStr::new("echo bonjour")],
            &[],
        )
        .unwrap();
    assert_eq!(r.stdout.trim(), "bonjour");
    assert_eq!(r.status, 0);
}

#[cfg(unix)]
#[test]
fn system_runner_passes_env_and_stdin_unix() {
    let r = SystemRunner
        .run_with_stdin(
            Path::new("sh"),
            &[OsStr::new("-c"), OsStr::new("read l; echo \"$l $RD_TEST\"")],
            &[("RD_TEST", OsStr::new("é x"))],
            "salut\n",
        )
        .unwrap();
    assert_eq!(r.stdout.trim(), "salut é x");
}

#[cfg(unix)]
#[test]
fn system_runner_reports_nonzero_status_unix() {
    let r = SystemRunner
        .run(
            Path::new("sh"),
            &[OsStr::new("-c"), OsStr::new("echo err >&2; exit 3")],
            &[],
        )
        .unwrap();
    assert_eq!(r.status, 3);
    assert_eq!(r.stderr.trim(), "err");
}

#[cfg(unix)]
#[test]
fn spawn_redirects_output_to_log_and_truncates() {
    use riotdroid::runner::{CommandRunner, SystemRunner};
    use std::ffi::OsStr;
    use std::path::Path;
    let tmp = tempfile::TempDir::new().unwrap();
    let log = tmp.path().join("journal é.log");
    std::fs::write(&log, "ancien contenu très long").unwrap();
    let args = [OsStr::new("-c"), OsStr::new("echo sortie; echo erreur >&2")];
    let mut child = SystemRunner
        .spawn(Path::new("sh"), &args, &[], Some(&log))
        .unwrap();
    child.wait().unwrap();
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(text.contains("sortie") && text.contains("erreur"), "{text}");
    assert!(!text.contains("ancien"), "{text}");
}

#[cfg(unix)]
#[test]
fn spawn_piped_redirects_input_and_output() {
    use std::io::{Read, Write};
    let mut child = SystemRunner
        .spawn_piped(Path::new("cat"), &[])
        .expect("cat lancé");
    child.stdin.take().unwrap().write_all(b"PRET\n").unwrap();
    let mut text = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    child.wait().unwrap();
    assert_eq!(text, "PRET\n");
}
