use riotdroid::config::Config;
use riotdroid::obs::*;
use riotdroid::runner::{CommandRunner, FakeRunner, Output};
use std::cell::Cell;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Child;

fn os(v: &[&str]) -> Vec<OsString> {
    v.iter().map(OsString::from).collect()
}

#[test]
fn args_isolate_riotdroid_instance() {
    assert_eq!(
        obs_args(),
        os(&[
            "--multi",
            "--collection",
            "RiotDroid",
            "--profile",
            "RiotDroid",
            "--scene",
            "RiotDroid Caméra",
            "--startvirtualcam",
            "--minimize-to-tray",
            "--disable-missing-files-check",
            "--disable-updater",
        ])
    );
}

#[test]
fn close_args_soft_then_force() {
    assert_eq!(close_args(42, false), os(&["/PID", "42"]));
    assert_eq!(close_args(42, true), os(&["/F", "/PID", "42"]));
}

/// Vérifie, au moment de `spawn_in`, que les fichiers RiotDroid sont déjà écrits.
struct FilesFirst {
    inner: FakeRunner,
    obs_dir: PathBuf,
    files_seen: Cell<bool>,
}

impl CommandRunner for FilesFirst {
    fn run(&self, p: &Path, a: &[&OsStr], e: &[(&str, &OsStr)]) -> anyhow::Result<Output> {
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
    fn spawn_in(
        &self,
        p: &Path,
        a: &[&OsStr],
        e: &[(&str, &OsStr)],
        cwd: &Path,
    ) -> anyhow::Result<Child> {
        let scenes = self.obs_dir.join("basic/scenes/RiotDroid.json");
        let profile = self.obs_dir.join("basic/profiles/RiotDroid/basic.ini");
        self.files_seen.set(scenes.is_file() && profile.is_file());
        self.inner.spawn_in(p, a, e, cwd)
    }
}

#[test]
fn obs_is_launched_in_its_folder_after_writing_files() {
    let tmp = tempfile::tempdir().unwrap();
    let obs_dir = tmp.path().join("obs-studio");
    let bin = tmp
        .path()
        .join("Program Files é")
        .join("obs-studio")
        .join("bin")
        .join("64bit");
    let cfg = Config {
        obs_path: bin.join("obs64.exe"),
        ..Config::default()
    };
    let r = FilesFirst {
        inner: FakeRunner::new(),
        obs_dir: obs_dir.clone(),
        files_seen: Cell::new(false),
    };
    // FakeRunner ne crée pas de processus : launch renvoie l'erreur de spawn_in.
    assert!(launch(&r, &cfg, &obs_dir, Some("\\\\.\\DISPLAY1")).is_err());
    assert!(
        r.files_seen.get(),
        "fichiers RiotDroid absents au lancement d'OBS"
    );
    let calls = r.inner.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, cfg.obs_path);
    assert_eq!(calls[0].1, obs_args());
    assert_eq!(r.inner.spawn_in_cwds(), vec![bin]);
    // L'écran principal donné arrive dans la collection.
    let json = std::fs::read_to_string(obs_dir.join("basic/scenes/RiotDroid.json")).unwrap();
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    let screen = v["sources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "monitor_capture")
        .unwrap()
        .clone();
    assert_eq!(screen["settings"]["monitor_id"], "\\\\.\\DISPLAY1");
}

#[cfg(unix)]
mod unix {
    use super::*;
    use riotdroid::runner::SystemRunner;
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, Instant};

    /// Vrais processus pour `spawn_in`, `taskkill` programmé (sans effet) sinon.
    struct RealSpawn {
        fake: FakeRunner,
    }

    impl CommandRunner for RealSpawn {
        fn run(&self, p: &Path, a: &[&OsStr], e: &[(&str, &OsStr)]) -> anyhow::Result<Output> {
            self.fake.run(p, a, e)
        }
        fn run_with_stdin(
            &self,
            p: &Path,
            a: &[&OsStr],
            e: &[(&str, &OsStr)],
            s: &str,
        ) -> anyhow::Result<Output> {
            self.fake.run_with_stdin(p, a, e, s)
        }
        fn run_interactive(
            &self,
            p: &Path,
            a: &[&OsStr],
            e: &[(&str, &OsStr)],
        ) -> anyhow::Result<i32> {
            self.fake.run_interactive(p, a, e)
        }
        fn spawn(
            &self,
            p: &Path,
            a: &[&OsStr],
            e: &[(&str, &OsStr)],
            l: Option<&Path>,
        ) -> anyhow::Result<Child> {
            self.fake.spawn(p, a, e, l)
        }
        fn spawn_in(
            &self,
            p: &Path,
            a: &[&OsStr],
            e: &[(&str, &OsStr)],
            cwd: &Path,
        ) -> anyhow::Result<Child> {
            SystemRunner.spawn_in(p, a, e, cwd)
        }
    }

    const USER_INI: &str = "[General]\r\nName=x\r\n[Basic]\r\nProfile=Stream\r\nProfileDir=Stream\r\nSceneCollection=Jeux\r\nSceneCollectionFile=Jeux\r\n";

    /// Faux `obs64.exe` : ignore les arguments d'OBS et dort `secs` secondes.
    fn fake_obs(dir: &Path, secs: &str) -> PathBuf {
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let exe = bin.join("obs64.exe");
        std::fs::write(&exe, format!("#!/bin/sh\nexec sleep {secs}\n")).unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        exe
    }

    fn taskkill_ok(r: &FakeRunner) {
        let ok = Output {
            status: 0,
            stdout: String::new(),
            stderr: String::new(),
        };
        r.expect("taskkill", &["/F"], ok.clone());
        r.expect("taskkill", &["/PID"], ok);
    }

    fn pid_alive(pid: u32) -> bool {
        Path::new(&format!("/proc/{pid}")).exists()
    }

    #[test]
    fn close_restores_user_choice_and_reaps_child() {
        let tmp = tempfile::tempdir().unwrap();
        let obs_dir = tmp.path().join("obs-studio");
        std::fs::create_dir_all(&obs_dir).unwrap();
        let user_ini = obs_dir.join("user.ini");
        std::fs::write(&user_ini, USER_INI).unwrap();
        let cfg = Config {
            obs_path: fake_obs(tmp.path(), "30"),
            ..Config::default()
        };
        let r = RealSpawn {
            fake: FakeRunner::new(),
        };
        taskkill_ok(&r.fake);

        let inst = launch(&r, &cfg, &obs_dir, None).unwrap();
        // L'instance RiotDroid note sa collection et son profil dans user.ini.
        std::fs::write(
            &user_ini,
            USER_INI
                .replace("Stream", "RiotDroid")
                .replace("Jeux", "RiotDroid"),
        )
        .unwrap();

        let started = Instant::now();
        close(&r, inst, Duration::from_millis(300));
        assert!(started.elapsed() < Duration::from_secs(10));

        let calls: Vec<Vec<OsString>> = r.fake.calls().into_iter().map(|(_, a)| a).collect();
        assert_eq!(calls.len(), 2, "{calls:?}");
        let pid = calls[0][1].to_string_lossy().parse::<u32>().unwrap();
        assert_eq!(calls[0], close_args(pid, false));
        assert_eq!(calls[1], close_args(pid, true));
        // Enfant tué et attendu (pas de zombie).
        assert!(!pid_alive(pid), "le processus {pid} existe encore");
        assert_eq!(std::fs::read_to_string(&user_ini).unwrap(), USER_INI);
    }

    #[test]
    fn soft_close_that_works_skips_force() {
        let tmp = tempfile::tempdir().unwrap();
        let obs_dir = tmp.path().join("obs-studio");
        std::fs::create_dir_all(&obs_dir).unwrap();
        let cfg = Config {
            obs_path: fake_obs(tmp.path(), "0.1"),
            ..Config::default()
        };
        let r = RealSpawn {
            fake: FakeRunner::new(),
        };
        taskkill_ok(&r.fake);

        let inst = launch(&r, &cfg, &obs_dir, None).unwrap();
        close(&r, inst, Duration::from_secs(5));

        let calls: Vec<Vec<OsString>> = r.fake.calls().into_iter().map(|(_, a)| a).collect();
        assert_eq!(calls.len(), 1, "{calls:?}");
        assert!(!calls[0].iter().any(|a| a == "/F"));
    }
}
