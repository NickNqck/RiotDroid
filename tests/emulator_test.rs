use riotdroid::config::Config;
use riotdroid::emulator::*;
use riotdroid::runner::{CommandRunner, FakeRunner, Output};
use riotdroid::sdk::SdkPaths;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::Child;
use std::time::{Duration, Instant};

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
        ..Config::default()
    }
}

fn texts(args: &[OsString]) -> Vec<String> {
    args.iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect()
}

fn no_sleep(_: Duration) {}

#[test]
fn serial_uses_console_port() {
    assert_eq!(serial(&cfg()), "emulator-5554");
    let c = Config {
        console_port: 5600,
        ..cfg()
    };
    assert_eq!(serial(&c), "emulator-5600");
}

#[test]
fn args_match_spec() {
    let a = texts(&emulator_args(&cfg(), Boot::Cold));
    assert_eq!(
        a,
        [
            "-avd",
            "riotdroid",
            "-port",
            "5554",
            "-grpc",
            "8554",
            "-no-window",
            "-no-boot-anim",
            "-gpu",
            "host",
            "-no-audio",
            "-feature",
            "-Vulkan",
            "-no-snapshot"
        ]
    );
}

#[test]
fn args_follow_config() {
    let c = Config {
        avd_name: "autre".into(),
        console_port: 5560,
        grpc_port: 8560,
        ..cfg()
    };
    let a = texts(&emulator_args(&c, Boot::Cold));
    assert_eq!(&a[..6], ["-avd", "autre", "-port", "5560", "-grpc", "8560"]);
}

#[test]
fn adb_devices_parsing() {
    let text = "List of devices attached\r\nemulator-5554\tdevice\r\nABC123\toffline\r\n\r\n";
    assert_eq!(
        parse_adb_devices(text),
        vec![
            ("emulator-5554".to_string(), "device".to_string()),
            ("ABC123".to_string(), "offline".to_string())
        ]
    );
    assert!(parse_adb_devices("List of devices attached\n\n").is_empty());
}

#[test]
fn adb_devices_ignores_daemon_noise() {
    let text = "* daemon not running; starting now at tcp:5037\n* daemon started successfully\nList of devices attached\nemulator-5554\tdevice\n";
    assert_eq!(parse_adb_devices(text).len(), 1);
}

#[test]
fn log_tail_keeps_last_lines() {
    assert_eq!(log_tail("a\nb\nc\nd\n", 2), "c\nd");
    assert_eq!(log_tail("a\r\nb\r\n", 5), "a\nb");
    assert_eq!(log_tail("", 3), "");
    assert_eq!(log_tail("a\nb", 0), "");
    let many: String = (1..=30).map(|i| format!("l{i}\n")).collect();
    let tail = log_tail(&many, 20);
    assert_eq!(tail.lines().count(), 20);
    assert!(tail.starts_with("l11\n") && tail.ends_with("l30"));
}

fn fake_with_devices(devices: &str) -> FakeRunner {
    let r = FakeRunner::new();
    r.expect("adb.exe", &["devices"], out(0, devices));
    r
}

fn clock_fns() -> (Cell<Instant>, Instant) {
    let base = Instant::now();
    (Cell::new(base), base)
}

#[test]
fn running_riotdroid_is_reused() {
    let r = fake_with_devices("List of devices attached\nemulator-5554\tdevice\n");
    r.expect(
        "adb.exe",
        &["-s", "emulator-5554", "emu", "avd", "name"],
        out(0, "riotdroid\r\nOK\r\n"),
    );
    r.expect("adb.exe", &["getprop"], out(0, "1\r\n"));
    let (clock, _) = clock_fns();
    let res = start_with(&r, &cfg(), true, &|d| clock.set(clock.get() + d), &|| {
        clock.get()
    })
    .unwrap();
    assert!(res.is_none());
    assert!(r.spawn_infos().is_empty(), "aucun spawn attendu");
    let calls = r.calls();
    assert!(calls.iter().all(|(p, _)| p.ends_with("adb.exe")));
    assert_eq!(
        texts(&calls[1].1),
        ["-s", "emulator-5554", "emu", "avd", "name"]
    );
    assert_eq!(
        texts(&calls[2].1),
        [
            "-s",
            "emulator-5554",
            "shell",
            "getprop",
            "sys.boot_completed"
        ]
    );
}

#[test]
fn foreign_port_user_gets_clear_error() {
    let r = fake_with_devices("List of devices attached\n\n");
    let (clock, _) = clock_fns();
    let err = start_with(&r, &cfg(), true, &no_sleep, &|| clock.get()).unwrap_err();
    assert!(format!("{err}").contains("déjà utilisé"), "{err}");
    assert!(r.spawn_infos().is_empty());
}

#[test]
fn other_avd_on_our_serial_is_foreign() {
    let r = fake_with_devices("List of devices attached\nemulator-5554\tdevice\n");
    r.expect(
        "adb.exe",
        &["emu", "avd", "name"],
        out(0, "autre\r\nOK\r\n"),
    );
    let (clock, _) = clock_fns();
    let err = start_with(&r, &cfg(), true, &no_sleep, &|| clock.get()).unwrap_err();
    assert!(format!("{err}").contains("déjà utilisé"), "{err}");
}

#[test]
fn port_state_variants() {
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["emu", "avd", "name"],
        out(0, "riotdroid\nOK\n"),
    );
    let dev = vec![("emulator-5554".to_string(), "device".to_string())];
    assert_eq!(port_state(&r, &cfg(), &dev, false), PortState::Free);
    assert_eq!(port_state(&r, &cfg(), &dev, true), PortState::OurEmulator);
    assert_eq!(port_state(&r, &cfg(), &[], true), PortState::Other);
}

#[test]
fn free_ports_spawn_emulator_with_log_and_env() {
    let r = FakeRunner::new();
    r.expect("emulator.exe", &["-avd"], out(0, ""));
    let c = cfg();
    let (clock, _) = clock_fns();
    // FakeRunner ne peut pas créer de Child : spawn échoue, mais l'appel est enregistré.
    let err = start_with(&r, &c, false, &no_sleep, &|| clock.get()).unwrap_err();
    assert!(format!("{err}").contains("spawn"), "{err}");
    let calls = r.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, SdkPaths::new(&c.sdk_dir).emulator);
    assert_eq!(calls[0].1, emulator_args(&c, Boot::Cold));
    let infos = r.spawn_infos();
    assert_eq!(
        infos[0].0.as_deref(),
        Some(c.sdk_dir.join("emulator.log").as_path())
    );
    assert!(infos[0].1.iter().any(|(k, _)| k == "ANDROID_SDK_ROOT"));
    assert!(infos[0].1.iter().any(|(k, _)| k == "ANDROID_AVD_HOME"));
}

/// Délègue à un FakeRunner mais rend `getprop` à partir d'une file.
struct BootRunner {
    inner: FakeRunner,
    props: RefCell<VecDeque<&'static str>>,
    getprops: Cell<u32>,
    /// Nombre d'appels `getprop` qui échouent (Err) avant de lire la file.
    errors: Cell<u32>,
}

impl BootRunner {
    fn new(props: &[&'static str]) -> Self {
        let inner = FakeRunner::new();
        BootRunner {
            inner,
            props: RefCell::new(props.iter().copied().collect()),
            getprops: Cell::new(0),
            errors: Cell::new(0),
        }
    }
}

impl CommandRunner for BootRunner {
    fn run(&self, p: &Path, a: &[&OsStr], e: &[(&str, &OsStr)]) -> anyhow::Result<Output> {
        if a.iter().any(|x| *x == "getprop") {
            self.getprops.set(self.getprops.get() + 1);
            if self.errors.get() > 0 {
                self.errors.set(self.errors.get() - 1);
                return Err(anyhow::anyhow!("device offline"));
            }
            let v = self.props.borrow_mut().pop_front().unwrap_or("");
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
fn boot_wait_succeeds() {
    let r = BootRunner::new(&["", "", "1"]);
    let (clock, _) = clock_fns();
    let sleeps = Cell::new(0u32);
    wait_boot(
        &r,
        &cfg(),
        None,
        &|d| {
            assert_eq!(d, BOOT_POLL);
            sleeps.set(sleeps.get() + 1);
            clock.set(clock.get() + d);
        },
        &|| clock.get(),
    )
    .unwrap();
    assert_eq!(r.getprops.get(), 3);
    assert_eq!(sleeps.get(), 2);
    assert!(r.inner.calls().is_empty(), "pas de wait-for-device");
}

#[test]
fn boot_wait_times_out() {
    let r = BootRunner::new(&[]);
    let (clock, base) = clock_fns();
    let err = wait_boot(&r, &cfg(), None, &|d| clock.set(clock.get() + d), &|| {
        clock.get()
    })
    .unwrap_err();
    let msg = format!("{err}");
    assert!(msg.contains("180 s"), "{msg}");
    assert!(msg.contains("riotdroid doctor"), "{msg}");
    assert!(clock.get() - base >= Duration::from_secs(180));
    assert!(r.getprops.get() >= 2);
}

#[cfg(unix)]
#[test]
fn boot_wait_reports_dead_emulator_with_log_tail() {
    let tmp = tempfile::TempDir::new().unwrap();
    let c = Config {
        sdk_dir: tmp.path().to_path_buf(),
        ..Config::default()
    };
    let log: String = (1..=30).map(|i| format!("ligne {i}\n")).collect();
    std::fs::write(tmp.path().join("emulator.log"), log).unwrap();
    let mut child = std::process::Command::new("sh")
        .arg("-c")
        .arg("exit 3")
        .spawn()
        .unwrap();
    child.wait().unwrap();
    let r = BootRunner::new(&[]);
    let (clock, _) = clock_fns();
    let err = wait_boot(
        &r,
        &c,
        Some(&mut child),
        &|d| clock.set(clock.get() + d),
        &|| clock.get(),
    )
    .unwrap_err();
    let msg = format!("{err}");
    assert!(
        msg.starts_with("L'émulateur s'est arrêté (code 3). Fin du journal :"),
        "{msg}"
    );
    assert!(
        msg.contains("ligne 30") && msg.contains("ligne 11"),
        "{msg}"
    );
    assert!(
        !msg.contains("ligne 10\n") && !msg.ends_with("ligne 10"),
        "{msg}"
    );
}

#[test]
fn stop_without_emulator_is_ok() {
    let r = fake_with_devices("List of devices attached\n\n");
    stop(&r, &cfg()).unwrap();
    assert!(
        r.calls()
            .iter()
            .all(|(_, a)| !texts(a).contains(&"kill".to_string())),
        "emu kill ne doit pas être appelé"
    );
}

#[test]
fn stop_kills_listed_emulator() {
    let r = fake_with_devices("List of devices attached\nemulator-5554\tdevice\n");
    r.expect(
        "adb.exe",
        &["emu", "avd", "name"],
        out(0, "riotdroid\r\nOK\r\n"),
    );
    r.expect(
        "adb.exe",
        &["emu", "kill"],
        out(0, "OK: killing emulator, bye bye\n"),
    );
    stop(&r, &cfg()).unwrap();
    let calls = r.calls();
    assert_eq!(texts(&calls[0].1), ["devices"]);
    assert_eq!(texts(&calls[3].1), ["-s", "emulator-5554", "emu", "kill"]);
}

#[test]
fn stop_reports_kill_failure() {
    let r = fake_with_devices("List of devices attached\nemulator-5554\tdevice\n");
    r.expect(
        "adb.exe",
        &["emu", "avd", "name"],
        out(0, "riotdroid\nOK\n"),
    );
    r.expect("adb.exe", &["emu", "kill"], out(1, ""));
    assert!(stop(&r, &cfg()).is_err());
}

#[test]
fn reused_emulator_still_booting_is_waited_for() {
    let r = BootRunner::new(&["", "1"]);
    r.inner.expect(
        "adb.exe",
        &["devices"],
        out(0, "List of devices attached\nemulator-5554\tdevice\n"),
    );
    r.inner.expect(
        "adb.exe",
        &["emu", "avd", "name"],
        out(0, "riotdroid\r\nOK\r\n"),
    );
    let (clock, _) = clock_fns();
    let res = start_with(&r, &cfg(), true, &|d| clock.set(clock.get() + d), &|| {
        clock.get()
    })
    .unwrap();
    assert!(res.is_none());
    assert_eq!(r.getprops.get(), 2);
}

#[test]
fn stop_leaves_foreign_emulator_alone() {
    let r = fake_with_devices("List of devices attached\nemulator-5554\tdevice\n");
    r.expect(
        "adb.exe",
        &["emu", "avd", "name"],
        out(0, "autre\r\nOK\r\n"),
    );
    r.expect("adb.exe", &["emu", "kill"], out(0, ""));
    stop(&r, &cfg()).unwrap();
    assert!(
        r.calls()
            .iter()
            .all(|(_, a)| !texts(a).contains(&"kill".to_string())),
        "emu kill ne doit pas être appelé"
    );
}

#[test]
fn args_use_configured_gpu() {
    let c = Config {
        gpu: "swiftshader_indirect".into(),
        ..cfg()
    };
    let a = texts(&emulator_args(&c, Boot::Cold));
    let i = a.iter().position(|x| x == "-gpu").unwrap();
    assert_eq!(a[i + 1], "swiftshader_indirect");
}

#[test]
fn busy_ports_with_failing_adb_devices_report_adb_error() {
    // `adb devices` non programmé : FakeRunner renvoie une erreur.
    let r = FakeRunner::new();
    let (clock, _) = clock_fns();
    let err = start_with(&r, &cfg(), true, &no_sleep, &|| clock.get()).unwrap_err();
    let msg = format!("{err:#}");
    assert!(msg.starts_with("adb ne répond pas : "), "{msg}");
    assert!(!msg.contains("déjà utilisé"), "{msg}");
    assert!(r.spawn_infos().is_empty());
}

#[test]
fn busy_ports_with_nonzero_adb_devices_report_adb_error() {
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["devices"],
        Output {
            status: 1,
            stdout: String::new(),
            stderr: "cannot connect to daemon".into(),
        },
    );
    let (clock, _) = clock_fns();
    let err = start_with(&r, &cfg(), true, &no_sleep, &|| clock.get()).unwrap_err();
    let msg = format!("{err:#}");
    assert!(msg.starts_with("adb ne répond pas : "), "{msg}");
    assert!(msg.contains("cannot connect to daemon"), "{msg}");
}

/// Comme BootRunner, mais `spawn` crée un vrai processus `sleep 1`.
#[cfg(unix)]
struct SpawningRunner {
    boot: BootRunner,
}

#[cfg(unix)]
impl CommandRunner for SpawningRunner {
    fn run(&self, p: &Path, a: &[&OsStr], e: &[(&str, &OsStr)]) -> anyhow::Result<Output> {
        self.boot.run(p, a, e)
    }
    fn run_with_stdin(
        &self,
        p: &Path,
        a: &[&OsStr],
        e: &[(&str, &OsStr)],
        s: &str,
    ) -> anyhow::Result<Output> {
        self.boot.run_with_stdin(p, a, e, s)
    }
    fn run_interactive(&self, p: &Path, a: &[&OsStr], e: &[(&str, &OsStr)]) -> anyhow::Result<i32> {
        self.boot.run_interactive(p, a, e)
    }
    fn spawn(
        &self,
        _p: &Path,
        _a: &[&OsStr],
        _e: &[(&str, &OsStr)],
        _l: Option<&Path>,
    ) -> anyhow::Result<Child> {
        Ok(std::process::Command::new("sleep").arg("1").spawn()?)
    }
}

#[cfg(unix)]
#[test]
fn boot_failure_after_spawn_stops_the_emulator() {
    let r = SpawningRunner {
        boot: BootRunner::new(&[]),
    };
    r.boot.inner.expect(
        "adb.exe",
        &["devices"],
        out(0, "List of devices attached\nemulator-5554\tdevice\n"),
    );
    r.boot.inner.expect(
        "adb.exe",
        &["emu", "avd", "name"],
        out(0, "riotdroid\r\nOK\r\n"),
    );
    r.boot
        .inner
        .expect("adb.exe", &["emu", "kill"], out(0, "OK\n"));
    let (clock, _) = clock_fns();
    let err = start_with(&r, &cfg(), false, &|d| clock.set(clock.get() + d), &|| {
        clock.get()
    })
    .unwrap_err();
    assert!(format!("{err}").contains("180 s"), "{err}");
    let kills = r
        .boot
        .inner
        .calls()
        .iter()
        .filter(|(_, a)| texts(a).contains(&"kill".to_string()))
        .count();
    assert_eq!(kills, 1);
}

#[cfg(unix)]
#[test]
fn wait_or_kill_kills_a_process_that_does_not_exit() {
    let mut child = std::process::Command::new("sleep")
        .arg("30")
        .spawn()
        .unwrap();
    let begin = Instant::now();
    wait_or_kill_within(&mut child, Duration::from_millis(200));
    assert!(begin.elapsed() < Duration::from_secs(5));
    assert!(
        child.try_wait().unwrap().is_some(),
        "le processus doit être terminé"
    );
}

#[cfg(unix)]
#[test]
fn wait_or_kill_waits_for_a_process_that_exits() {
    let mut child = std::process::Command::new("sleep")
        .arg("0.2")
        .spawn()
        .unwrap();
    wait_or_kill(&mut child);
    let status = child.try_wait().unwrap().expect("terminé");
    assert!(status.success(), "sorti normalement, pas tué : {status:?}");
}

#[test]
fn exit_wait_is_sixty_seconds() {
    assert_eq!(EXIT_WAIT, Duration::from_secs(60));
}

#[test]
fn stop_is_skipped_without_adb() {
    let tmp = tempfile::TempDir::new().unwrap();
    let c = Config {
        sdk_dir: tmp.path().to_path_buf(),
        ..Config::default()
    };
    let r = FakeRunner::new();
    stop_if_installed(&r, &c).unwrap();
    assert!(r.calls().is_empty());
}

#[test]
fn stop_runs_when_adb_exists() {
    let tmp = tempfile::TempDir::new().unwrap();
    let c = Config {
        sdk_dir: tmp.path().to_path_buf(),
        ..Config::default()
    };
    let adb = SdkPaths::new(&c.sdk_dir).adb;
    std::fs::create_dir_all(adb.parent().unwrap()).unwrap();
    std::fs::write(&adb, "").unwrap();
    let r = fake_with_devices("List of devices attached\n\n");
    stop_if_installed(&r, &c).unwrap();
    assert_eq!(r.calls().len(), 1);
}

#[test]
fn args_include_camera_only_when_set() {
    let none = texts(&emulator_args(&cfg(), Boot::Cold));
    assert!(!none.contains(&"-camera-back".to_string()));
    assert!(!none.contains(&"-camera-front".to_string()));
    let c = Config {
        camera_webcam: Some("webcam1".to_string()),
        ..cfg()
    };
    let args = texts(&emulator_args(&c, Boot::Cold));
    let i = args.iter().position(|a| a == "-camera-back").unwrap();
    assert_eq!(args[i + 1], "webcam1");
    assert_eq!(args[i + 2], "-camera-front");
    assert_eq!(args[i + 3], "webcam1");
    assert_eq!(&args[..none.len()], &none[..]);
}

#[test]
fn no_snapshot_on_every_start() {
    let none = texts(&emulator_args(&cfg(), Boot::Cold));
    assert!(none.contains(&"-no-snapshot".to_string()));
    let with = Config {
        camera_webcam: Some("webcam1".to_string()),
        ..cfg()
    };
    assert!(texts(&emulator_args(&with, Boot::Cold)).contains(&"-no-snapshot".to_string()));
}

#[test]
fn with_running_stops_only_what_it_started() {
    // Émulateur réutilisé (`start` → None) : aucun arrêt.
    let r = FakeRunner::new();
    let c = Config {
        camera_webcam: Some("webcam1".to_string()),
        ..cfg()
    };
    let seen_camera = RefCell::new(Vec::new());
    let start = |_: &dyn CommandRunner, c: &Config| -> anyhow::Result<Option<Child>> {
        seen_camera.borrow_mut().push(c.camera_webcam.clone());
        Ok(None)
    };
    let v = with_running_with(&r, &c, &start, || Ok(42)).unwrap();
    assert_eq!(v, 42);
    assert_eq!(*seen_camera.borrow(), vec![None], "démarrage sans caméra");
    assert!(
        r.calls().is_empty(),
        "aucun arrêt attendu : {:?}",
        r.calls()
    );
}

#[cfg(unix)]
#[test]
fn with_running_stops_started_emulator_even_when_f_fails() {
    let r = fake_with_devices("List of devices attached\nemulator-5554\tdevice\n");
    r.expect(
        "adb.exe",
        &["emu", "avd", "name"],
        out(0, "riotdroid\r\nOK\r\n"),
    );
    r.expect("adb.exe", &["emu", "kill"], out(0, "OK\n"));
    let start = |_: &dyn CommandRunner, _: &Config| -> anyhow::Result<Option<Child>> {
        Ok(Some(
            std::process::Command::new("sleep").arg("0.1").spawn()?,
        ))
    };
    let err = with_running_with(&r, &cfg(), &start, || -> anyhow::Result<()> {
        anyhow::bail!("échec de f")
    })
    .unwrap_err();
    assert_eq!(format!("{err}"), "échec de f");
    let kills = r
        .calls()
        .iter()
        .filter(|(_, a)| texts(a).contains(&"kill".to_string()))
        .count();
    assert_eq!(kills, 1);
}

#[test]
fn with_running_does_not_call_f_when_start_fails() {
    let r = FakeRunner::new();
    let start = |_: &dyn CommandRunner, _: &Config| -> anyhow::Result<Option<Child>> {
        anyhow::bail!("port occupé")
    };
    let called = Cell::new(false);
    let err = with_running_with(&r, &cfg(), &start, || {
        called.set(true);
        Ok(())
    })
    .unwrap_err();
    assert_eq!(format!("{err}"), "port occupé");
    assert!(!called.get());
    assert!(r.calls().is_empty());
}

/// Enregistre les appels bornés (`run_within`) ; `hang` simule un adb bloqué.
struct SyncRunner {
    inner: FakeRunner,
    hang: bool,
    bounded: RefCell<Vec<(Vec<String>, Duration)>>,
}

impl SyncRunner {
    fn new(hang: bool) -> Self {
        let inner = fake_with_devices("List of devices attached\nemulator-5554\tdevice\n");
        inner.expect(
            "adb.exe",
            &["emu", "avd", "name"],
            out(0, "riotdroid\nOK\n"),
        );
        inner.expect("adb.exe", &["emu", "kill"], out(0, "OK\n"));
        Self {
            inner,
            hang,
            bounded: RefCell::new(Vec::new()),
        }
    }

    fn calls(&self) -> Vec<Vec<String>> {
        self.inner.calls().iter().map(|(_, a)| texts(a)).collect()
    }
}

impl CommandRunner for SyncRunner {
    fn run(&self, p: &Path, a: &[&OsStr], e: &[(&str, &OsStr)]) -> anyhow::Result<Output> {
        self.inner.run(p, a, e)
    }
    fn run_within(
        &self,
        p: &Path,
        a: &[&OsStr],
        e: &[(&str, &OsStr)],
        timeout: Duration,
    ) -> anyhow::Result<Option<Output>> {
        let args = a.iter().map(|s| s.to_string_lossy().into_owned()).collect();
        self.bounded.borrow_mut().push((args, timeout));
        let result = self.inner.run(p, a, e);
        if self.hang {
            return Ok(None);
        }
        result.map(Some)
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
        log: Option<&Path>,
    ) -> anyhow::Result<Child> {
        self.inner.spawn(p, a, e, log)
    }
}

const SYNC: [&str; 4] = ["-s", "emulator-5554", "shell", "sync"];
const KILL: [&str; 4] = ["-s", "emulator-5554", "emu", "kill"];

#[test]
fn stop_syncs_android_before_kill_with_a_bound() {
    let r = SyncRunner::new(false);
    r.inner.expect("adb.exe", &["shell", "sync"], out(0, ""));
    stop(&r, &cfg()).unwrap();
    let calls = r.calls();
    assert_eq!(calls[calls.len() - 2], SYNC);
    assert_eq!(calls[calls.len() - 1], KILL);
    let bounded = r.bounded.borrow();
    assert_eq!(bounded.len(), 1);
    assert_eq!(bounded[0].0, SYNC);
    assert!(bounded[0].1 <= Duration::from_secs(10));
}

#[test]
fn stop_kills_even_when_sync_fails_or_hangs() {
    // Non programmé : erreur ; code non nul ; délai dépassé.
    let error = SyncRunner::new(false);
    let status = SyncRunner::new(false);
    status
        .inner
        .expect("adb.exe", &["shell", "sync"], out(1, ""));
    let hang = SyncRunner::new(true);
    for r in [error, status, hang] {
        stop(&r, &cfg()).unwrap();
        assert_eq!(r.calls().last().unwrap(), &KILL);
    }
}

#[test]
fn running_means_one_of_the_ports_is_taken() {
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    let free = {
        let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        socket.local_addr().unwrap().port()
    };
    let cfg = |console_port, grpc_port| Config {
        console_port,
        grpc_port,
        ..Config::default()
    };
    assert!(running(&cfg(port, free)));
    assert!(running(&cfg(free, port)));
    assert!(!running(&cfg(free, free)));
}

/// Configuration dont le dossier d'Android est temporaire ; son appareil est `riotdroid`.
fn temp_cfg(dir: &tempfile::TempDir) -> Config {
    Config {
        sdk_dir: dir.path().to_path_buf(),
        ..Config::default()
    }
}

fn write_profile(cfg: &Config, text: &str) {
    let dir = riotdroid::avd::avd_dir(cfg);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("config.ini"), text).unwrap();
}

fn read_profile(cfg: &Config) -> String {
    std::fs::read_to_string(riotdroid::avd::avd_dir(cfg).join("config.ini")).unwrap()
}

#[test]
fn start_syncs_the_profile_before_launching() {
    let dir = tempfile::tempdir().unwrap();
    let c = temp_cfg(&dir);
    write_profile(&c, "hw.ramSize=2048\n");
    let r = FakeRunner::new();
    r.expect("emulator.exe", &["-avd"], out(0, ""));
    let (clock, _) = clock_fns();
    let _ = start_with(&r, &c, false, &no_sleep, &|| clock.get());
    assert!(read_profile(&c).contains("hw.ramSize=4096\n"));
    assert!(!r.spawn_infos().is_empty(), "le lancement a été tenté");
}

#[test]
fn running_emulator_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let c = temp_cfg(&dir);
    write_profile(&c, "hw.ramSize=2048\n");
    let r = fake_with_devices("List of devices attached\nemulator-5554\tdevice\n");
    r.expect(
        "adb.exe",
        &["-s", "emulator-5554", "emu", "avd", "name"],
        out(0, "riotdroid\r\nOK\r\n"),
    );
    r.expect("adb.exe", &["getprop"], out(0, "1\r\n"));
    let (clock, _) = clock_fns();
    let _ = start_with(&r, &c, true, &|d| clock.set(clock.get() + d), &|| {
        clock.get()
    });
    assert_eq!(read_profile(&c), "hw.ramSize=2048\n");
}

#[test]
fn unwritable_profile_only_warns() {
    let dir = tempfile::tempdir().unwrap();
    let c = temp_cfg(&dir);
    // Un dossier à la place de config.ini : la mise à jour échoue, pas le lancement.
    std::fs::create_dir_all(riotdroid::avd::avd_dir(&c).join("config.ini")).unwrap();
    let r = FakeRunner::new();
    r.expect("emulator.exe", &["-avd"], out(0, ""));
    let (clock, _) = clock_fns();
    let _ = start_with(&r, &c, false, &no_sleep, &|| clock.get());
    assert!(!r.spawn_infos().is_empty(), "le lancement n'est pas bloqué");
}

#[test]
fn boot_is_polled_every_250_ms() {
    assert_eq!(BOOT_POLL, Duration::from_millis(250));
}
