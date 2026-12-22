//! Lancement de la caméra avec un faux assistant. Un seul test : la fermeture
//! de la caméra est globale au programme.
#![cfg(unix)]

use riotdroid::camera::{prepare_camera_with, wait_webcam};
use riotdroid::camera_install::{DLL_NAME, HELPER_NAME};
use riotdroid::config::Config;
use riotdroid::runner::{CommandRunner, Output, SystemRunner};
use std::cell::{Cell, RefCell};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// L'assistant est un script `sh` ; la webcam apparaît après `hidden` essais.
struct Helper {
    script: &'static str,
    hidden: Cell<u32>,
    /// La liste des webcams se fige.
    hangs: bool,
    listings: Cell<u32>,
    spawned: RefCell<Vec<(PathBuf, Vec<String>)>>,
    pid: Cell<u32>,
}

impl Helper {
    fn new(script: &'static str, hidden: u32) -> Self {
        Self {
            script,
            hidden: Cell::new(hidden),
            hangs: false,
            listings: Cell::new(0),
            spawned: RefCell::default(),
            pid: Cell::new(0),
        }
    }

    fn alive(&self) -> bool {
        Path::new("/proc").join(self.pid.get().to_string()).exists()
    }
}

impl CommandRunner for Helper {
    fn run(&self, _: &Path, _: &[&OsStr], _: &[(&str, &OsStr)]) -> anyhow::Result<Output> {
        let list = if self.hidden.get() == 0 {
            "Camera 'RiotDroid Camera' can be specified by label as 'webcam1' or by id as 'x'\n"
        } else {
            self.hidden.set(self.hidden.get() - 1);
            ""
        };
        Ok(Output {
            status: 0,
            stdout: list.to_string(),
            stderr: String::new(),
        })
    }

    fn run_within(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &[(&str, &OsStr)],
        timeout: Duration,
    ) -> anyhow::Result<Option<Output>> {
        self.listings.set(self.listings.get() + 1);
        assert_eq!(timeout, Duration::from_secs(10));
        if !self.hangs {
            return self.run(program, args, env).map(Some);
        }
        // Un vrai processus figé, avec un délai raccourci.
        let args = [OsStr::new("-c"), OsStr::new("sleep 30")];
        SystemRunner.run_within(Path::new("sh"), &args, &[], Duration::from_millis(200))
    }

    fn run_with_stdin(
        &self,
        _: &Path,
        _: &[&OsStr],
        _: &[(&str, &OsStr)],
        _: &str,
    ) -> anyhow::Result<Output> {
        unreachable!()
    }

    fn run_interactive(&self, _: &Path, _: &[&OsStr], _: &[(&str, &OsStr)]) -> anyhow::Result<i32> {
        unreachable!()
    }

    fn spawn(
        &self,
        _: &Path,
        _: &[&OsStr],
        _: &[(&str, &OsStr)],
        _: Option<&Path>,
    ) -> anyhow::Result<Child> {
        unreachable!()
    }

    fn spawn_piped(&self, program: &Path, args: &[&OsStr]) -> anyhow::Result<Child> {
        self.spawned.borrow_mut().push((
            program.to_path_buf(),
            args.iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect(),
        ));
        let child = Command::new("sh")
            .args(["-c", self.script])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        self.pid.set(child.id());
        Ok(child)
    }
}

#[test]
fn helper_lives_exactly_as_long_as_the_camera() {
    let dir = tempfile::TempDir::new().unwrap();
    std::fs::write(
        dir.path().join(DLL_NAME),
        include_bytes!("../native/camera/bin/RiotDroidCam.dll"),
    )
    .unwrap();
    std::fs::write(
        dir.path().join(HELPER_NAME),
        include_bytes!("../native/camera/bin/riotdroid-camera.exe"),
    )
    .unwrap();
    let cfg = Config::default();
    // Horloge avancée par les attentes, sans dormir.
    let start = Instant::now();
    let waited = Cell::new(Duration::ZERO);
    let sleep = |d: Duration| waited.set(waited.get() + d);
    let now = || start + waited.get();
    let prepare = |r: &Helper| prepare_camera_with(r, &cfg, Some(dir.path()), &sleep, &now);

    // Webcam vue au troisième essai : l'assistant tourne jusqu'à la fin.
    let r = Helper::new("echo PRET; exec cat >/dev/null", 2);
    let camera = prepare(&r).expect("caméra prête");
    assert_eq!(camera.webcam, "webcam1");
    assert_eq!(waited.get(), Duration::from_millis(1000));
    assert_eq!(
        *r.spawned.borrow(),
        [(
            dir.path().join(HELPER_NAME),
            vec!["--zone".to_string(), "400".to_string()]
        )]
    );
    assert!(r.alive());
    drop(camera);
    assert!(!r.alive());

    // Webcam jamais vue : abandon après 5 s, assistant fermé.
    waited.set(Duration::ZERO);
    let r = Helper::new("echo PRET; exec cat >/dev/null", u32::MAX);
    assert!(prepare(&r).is_none());
    assert_eq!(waited.get(), Duration::from_secs(5));
    assert!(!r.alive());

    // Assistant en erreur : fermé, sans chercher la webcam.
    waited.set(Duration::ZERO);
    let r = Helper::new("echo 'ERREUR Non.'; exec cat >/dev/null", 0);
    assert!(prepare(&r).is_none());
    assert_eq!(waited.get(), Duration::ZERO);
    assert!(!r.alive());

    // Liste figée : abandon au premier essai, assistant fermé.
    let mut r = Helper::new("echo PRET; exec cat >/dev/null", 0);
    r.hangs = true;
    let began = Instant::now();
    assert!(prepare(&r).is_none());
    assert!(began.elapsed() < Duration::from_secs(5));
    assert_eq!(r.listings.get(), 1);
    assert!(!r.alive());
    assert_eq!(
        wait_webcam(&r, &cfg, &sleep, &now),
        Err("La webcam RiotDroid n'apparaît pas dans l'émulateur. Relance « riotdroid camera installer ».".to_string())
    );
}
