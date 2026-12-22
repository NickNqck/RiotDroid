use riotdroid::launcher::jobs::{launch, Launch};
use riotdroid::launcher::model::Request;
use std::ffi::OsString;
use std::path::Path;

fn expected(
    args: &[&str],
    stdin: Option<&str>,
    console: bool,
) -> (Vec<OsString>, Option<String>, bool) {
    (
        args.iter().map(OsString::from).collect(),
        stdin.map(str::to_string),
        console,
    )
}

fn parts(launch: Launch) -> (Vec<OsString>, Option<String>, bool) {
    (launch.args, launch.stdin, launch.console)
}

#[test]
fn open_and_create_attach_the_name_to_its_option() {
    assert_eq!(
        parts(launch(&Request::Open("-x".to_string()), None)),
        expected(&["--compte=-x"], None, false)
    );
    assert_eq!(
        parts(launch(&Request::Create("Test3".to_string()), None)),
        expected(&["--nouveau=Test3"], None, false)
    );
}

#[test]
fn remove_types_the_exact_name() {
    assert_eq!(
        parts(launch(&Request::Remove("Test".to_string()), None)),
        expected(
            &["compte", "supprimer", "--", "Test"],
            Some("Test\n"),
            false
        )
    );
}

#[test]
fn install_passes_the_file_after_the_separator() {
    assert_eq!(
        parts(launch(
            &Request::InstallApp,
            Some(Path::new(r"E:\a b.apkm"))
        )),
        expected(&["install", "--", r"E:\a b.apkm"], None, false)
    );
}

#[test]
fn camera_and_update_need_no_console() {
    assert_eq!(
        parts(launch(&Request::Camera, None)),
        expected(&["camera", "installer"], None, false)
    );
    assert_eq!(
        parts(launch(&Request::Update, None)),
        expected(&["maj"], None, false)
    );
}

#[test]
fn setup_alone_opens_a_console() {
    assert_eq!(
        parts(launch(&Request::Setup, None)),
        expected(&["setup", "--attendre"], None, true)
    );
}

/// Les programmes témoins sont des scripts shell, et Windows ne permet pas de
/// déplacer le dossier de configuration de `riotdroid.exe`.
#[cfg(unix)]
mod job {
    use riotdroid::launcher::jobs::Job;
    use riotdroid::launcher::model::Request;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, PoisonError};
    use std::thread;
    use std::time::{Duration, Instant};
    use tempfile::TempDir;

    /// Un script écrit pendant qu'un autre test lance le sien resterait ouvert
    /// en écriture dans ce programme (« Text file busy ») : un à la fois.
    static SPAWN: Mutex<()> = Mutex::new(());

    /// Écrit le script dans `dir` et le lance.
    fn start(dir: &TempDir, body: &str, request: Request) -> Job {
        let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
        let script = script(dir.path(), body);
        Job::start(&script, request, None).unwrap()
    }

    fn script(dir: &Path, body: &str) -> PathBuf {
        let path = dir.join("temoin.sh");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    /// Attend au plus 30 s.
    fn wait<T>(mut ready: impl FnMut() -> Option<T>) -> T {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if let Some(value) = ready() {
                return value;
            }
            assert!(Instant::now() < deadline, "rien après 30 s");
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn job_returns_code_and_output() {
        let dir = tempfile::tempdir().unwrap();
        // Le vrai `riotdroid`, avec un dossier personnel jetable.
        let body = format!(
            "HOME='{home}' XDG_CONFIG_HOME='{home}/config' XDG_DATA_HOME='{home}/data' \
             exec '{program}' \"$@\"",
            home = dir.path().display(),
            program = env!("CARGO_BIN_EXE_riotdroid"),
        );
        let mut job = start(&dir, &body, Request::Open("Inconnu".to_string()));
        let (code, output) = wait(|| job.poll());
        assert_eq!(code, 1, "{output}");
        assert!(output.contains("✘ Compte « Inconnu » inconnu"), "{output}");
        assert_eq!(job.request, Request::Open("Inconnu".to_string()));
    }

    #[test]
    fn job_feeds_the_exact_name() {
        let dir = tempfile::tempdir().unwrap();
        // `cat` ne finit qu'à la fin de l'entrée.
        let body = format!("cat > '{}/recu'", dir.path().display());
        let mut job = start(&dir, &body, Request::Remove("Test".to_string()));
        assert_eq!(wait(|| job.poll()), (0, String::new()));
        let received = std::fs::read_to_string(dir.path().join("recu")).unwrap();
        assert_eq!(received, "Test\n");
    }

    #[test]
    fn job_without_input_reads_the_end_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut job = start(&dir, "cat; echo fini >&2; exit 3", Request::Update);
        assert_eq!(wait(|| job.poll()), (3, "fini\n".to_string()));
    }

    #[test]
    fn job_keeps_both_outputs_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let body = "echo un; echo deux >&2; echo trois; printf '\\377'";
        let mut job = start(&dir, body, Request::Update);
        assert_eq!(
            wait(|| job.poll()),
            (0, "un\ndeux\ntrois\n\u{fffd}".to_string())
        );
    }

    #[test]
    fn job_hides_the_update_marker() {
        std::env::set_var("RIOTDROID_MAJ", "1");
        let dir = tempfile::tempdir().unwrap();
        let body = "echo \"${RIOTDROID_MAJ-absente}\"";
        let mut job = start(&dir, body, Request::Update);
        assert_eq!(wait(|| job.poll()), (0, "absente\n".to_string()));
    }

    #[test]
    fn dropped_job_leaves_the_program_running() {
        let dir = tempfile::tempdir().unwrap();
        let witness = dir.path().join("temoin");
        // `set -e` : une sortie cassée arrêterait le script avant le témoin.
        let body = format!(
            "set -e\nsleep 1\ni=0\nwhile [ $i -lt 1000 ]; do echo ligne $i; i=$((i+1)); done\n\
             echo fini > '{}'",
            witness.display()
        );
        drop(start(&dir, &body, Request::Update));
        assert!(!witness.exists());
        wait(|| witness.exists().then_some(()));
    }

    #[test]
    fn missing_program_is_an_error() {
        let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("absent");
        let error = Job::start(&program, Request::Update, None)
            .err()
            .expect("un programme absent doit être une erreur");
        assert!(
            error.to_string().contains(&program.display().to_string()),
            "{error}"
        );
    }
}
