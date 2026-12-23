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
fn uninstaller_gets_no_argument() {
    assert_eq!(
        parts(launch(&Request::Uninstall, None)),
        expected(&[], None, false)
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
    use riotdroid::instance::{is_open, lock};
    use riotdroid::launcher::jobs::{Job, Warm};
    use riotdroid::launcher::model::Request;
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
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
        Job::start(&script, request, None, None).unwrap()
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
        let error = Job::start(&program, Request::Update, None, None)
            .err()
            .expect("un programme absent doit être une erreur");
        assert!(
            error.to_string().contains(&program.display().to_string()),
            "{error}"
        );
    }

    /// Le vrai `riotdroid`, avec un dossier personnel jetable.
    fn riotdroid(home: &Path, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_riotdroid"));
        command
            .args(args)
            .env("HOME", home)
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("XDG_DATA_HOME", home.join("data"))
            .env_remove("RIOTDROID_TRAVAIL")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    #[test]
    fn riotdroid_holds_the_work_lock_until_it_ends() {
        let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config/RiotDroid");
        std::fs::create_dir_all(&config).unwrap();
        // Configuration refusée : `setup --attendre` ne fait qu'attendre Entrée.
        std::fs::write(config.join("config.toml"), "camera = 3").unwrap();
        let work = dir.path().join("travail.lock");
        let held = lock(&work).unwrap();
        let mut child = riotdroid(dir.path(), &["setup", "--attendre"])
            .env("RIOTDROID_TRAVAIL", &work)
            .spawn()
            .unwrap();
        // Il attend que la fenêtre rende le sien.
        thread::sleep(Duration::from_millis(200));
        assert!(child.try_wait().unwrap().is_none());
        drop(held);
        // Un essai isolé peut tomber sur l'instant où personne ne le tient.
        wait(|| is_open(&work).then_some(()));
        thread::sleep(Duration::from_millis(200));
        assert!(is_open(&work));
        child.stdin.take().unwrap().write_all(b"\n").unwrap();
        assert_eq!(child.wait().unwrap().code(), Some(1));
        assert!(!is_open(&work));
    }

    #[test]
    fn work_is_refused_when_an_account_opened_meanwhile() {
        let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
        let dir = tempfile::tempdir().unwrap();
        let _riot = lock(&dir.path().join("config/RiotDroid/instance.toml")).unwrap();
        let out = riotdroid(dir.path(), &["comptes"])
            .env("RIOTDROID_TRAVAIL", dir.path().join("travail.lock"))
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1));
        let error = String::from_utf8(out.stderr).unwrap();
        assert_eq!(error, "✘ Ferme d'abord Riot Mobile.\n");
        // Dans un terminal, rien ne change.
        let out = riotdroid(dir.path(), &["comptes"]).output().unwrap();
        assert_eq!(out.status.code(), Some(0));
        assert_eq!(out.stdout, "Aucun compte.\n".as_bytes());
    }

    #[test]
    fn work_uses_a_ready_android() {
        let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config/RiotDroid");
        let _riot = lock(&config.join("instance.toml")).unwrap();
        for (phase, code) in [("pret", 0), ("prechauffage", 1), ("ouvert", 1)] {
            std::fs::write(config.join("etat.toml"), format!("phase = \"{phase}\"\n")).unwrap();
            let out = riotdroid(dir.path(), &["comptes"])
                .env("RIOTDROID_TRAVAIL", dir.path().join("travail.lock"))
                .output()
                .unwrap();
            assert_eq!(out.status.code(), Some(code), "{phase} : {out:?}");
        }
    }

    #[test]
    fn job_receives_the_work_lock_only_for_work() {
        let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
        let dir = tempfile::tempdir().unwrap();
        let script = script(dir.path(), "echo \"${RIOTDROID_TRAVAIL-absente}\"");
        for (work, expected) in [(None, "absente\n"), (Some(Path::new("/v")), "/v\n")] {
            let mut job = Job::start(&script, Request::Camera, None, work).unwrap();
            assert_eq!(wait(|| job.poll()), (0, expected.to_string()));
        }
    }

    /// Le programme `prechauffe` : note ses arguments, puis attend la fin de son
    /// entrée.
    fn warm(dir: &TempDir, end: &str) -> Warm {
        let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
        let body = format!(
            "cd '{}'; echo \"$@\" > neuf; mv neuf appel; cat; {end}",
            dir.path().display()
        );
        Warm::start(&script(dir.path(), &body)).unwrap()
    }

    fn call(dir: &TempDir) -> String {
        wait(|| std::fs::read_to_string(dir.path().join("appel")).ok())
    }

    #[test]
    fn warm_android_lasts_until_it_is_released() {
        let dir = tempfile::tempdir().unwrap();
        let mut warm = warm(&dir, "echo un; echo deux >&2; exit 4");
        assert_eq!(call(&dir), "prechauffe\n");
        thread::sleep(Duration::from_millis(200));
        assert_eq!(warm.poll(), None);
        assert!(!warm.is_released());
        warm.release();
        assert!(warm.is_released());
        assert_eq!(wait(|| warm.poll()), (4, "un\ndeux\n".to_string()));
    }

    #[test]
    fn dropped_warm_closes_its_pipe_and_lets_the_program_end() {
        let dir = tempfile::tempdir().unwrap();
        let warm = warm(&dir, "sleep 0.5; echo fin; touch fini");
        call(&dir);
        drop(warm);
        assert!(!dir.path().join("fini").exists());
        wait(|| dir.path().join("fini").exists().then_some(()));
    }

    #[test]
    fn warm_receives_no_marker_and_a_missing_program_is_an_error() {
        std::env::set_var("RIOTDROID_MAJ", "1");
        let dir = tempfile::tempdir().unwrap();
        let mut warm = warm(
            &dir,
            "echo \"${RIOTDROID_MAJ-absente} ${RIOTDROID_TRAVAIL-absente}\"",
        );
        warm.release();
        assert_eq!(wait(|| warm.poll()), (0, "absente absente\n".to_string()));
        assert!(Warm::start(&dir.path().join("absent")).is_err());
    }
}

#[test]
fn new_requests_have_their_command() {
    let rename = Request::Rename {
        account: "Test".to_string(),
        new: "Principal".to_string(),
    };
    assert_eq!(
        parts(launch(&rename, None)),
        expected(
            &["compte", "renommer", "--", "Test", "Principal"],
            None,
            false
        )
    );
    assert_eq!(
        parts(launch(&Request::Shortcut(None), None)),
        expected(&["shortcut"], None, false)
    );
    assert_eq!(
        parts(launch(&Request::Shortcut(Some("Test".to_string())), None)),
        expected(&["shortcut", "--compte=Test"], None, false)
    );
    assert_eq!(
        parts(launch(&Request::CameraRemove, None)),
        expected(&["camera", "desinstaller"], None, false)
    );
    assert_eq!(
        parts(launch(&Request::Stop, None)),
        expected(&["stop"], None, false)
    );
    assert_eq!(
        parts(launch(&Request::Doctor, None)),
        expected(&["doctor"], None, false)
    );
    assert_eq!(
        parts(launch(&Request::Restart("Test".into()), None)),
        expected(&["fermer"], None, false)
    );
}
