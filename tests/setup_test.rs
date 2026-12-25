use riotdroid::avd::*;
use riotdroid::camera_install::InstallState;
use riotdroid::config::Config;
use riotdroid::doctor::Check;
use riotdroid::prerequis::Ready;
use riotdroid::runner::CommandRunner;
use riotdroid::runner::{FakeRunner, Output};
use riotdroid::sdk::SdkPaths;
use riotdroid::setup::*;
use std::cell::{Cell, RefCell};
use std::ffi::OsStr;
use std::ffi::OsString;
use std::path::Path;
use std::process::Child;
use tempfile::TempDir;

fn out(status: i32, stdout: &str, stderr: &str) -> Output {
    Output {
        status,
        stdout: stdout.to_string(),
        stderr: stderr.to_string(),
    }
}

fn cfg_in(dir: &Path) -> Config {
    Config {
        sdk_dir: dir.to_path_buf(),
        ..Config::default()
    }
}

fn install_fake_tools(cfg: &Config) {
    let p = SdkPaths::new(&cfg.sdk_dir);
    std::fs::create_dir_all(p.sdkmanager.parent().unwrap()).unwrap();
    std::fs::write(&p.sdkmanager, "").unwrap();
}

fn make_avd(cfg: &Config, ini: &str) {
    let d = cfg.sdk_dir.join("avd").join("riotdroid.avd");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("config.ini"), ini).unwrap();
    std::fs::write(cfg.sdk_dir.join("avd").join("riotdroid.ini"), "path=x\n").unwrap();
}

const ACCEL_OK: &str = "accel:\n0\nWHPX(10.0.22631) is installed and usable.\naccel\n";

fn accel_ok(r: &FakeRunner) {
    r.expect("emulator.exe", &["-accel-check"], out(0, ACCEL_OK, ""));
}

fn healthy() -> Vec<Check> {
    vec![Check::Ok("ok".into())]
}

fn ok_shortcut(_: &dyn CommandRunner) -> anyhow::Result<Option<std::path::PathBuf>> {
    Ok(Some(std::path::PathBuf::from("C:\\Bureau\\RiotDroid.lnk")))
}

/// L'installateur a demandé s'il fallait ce raccourci : refusé, il ne revient pas.
#[test]
fn installed_copy_leaves_the_desktop_alone() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("riotdroid.exe");
    let r = FakeRunner::new();
    r.expect("powershell", &[], out(0, "C:\\Bureau\\RiotDroid.lnk\n", ""));
    let lnk = desktop_shortcut(&r, &exe).unwrap();
    assert_eq!(lnk.unwrap().to_str(), Some("C:\\Bureau\\RiotDroid.lnk"));
    assert_eq!(r.calls().len(), 1);

    std::fs::write(dir.path().join("Desinstaller.exe"), "").unwrap();
    let r = FakeRunner::new();
    assert_eq!(desktop_shortcut(&r, &exe).unwrap(), None);
    assert!(r.calls().is_empty());
}

/// Réponse à la question de migration : oui (jamais posée sans appareil virtuel).
fn yes(_: &str) -> bool {
    true
}

fn no_fetch(_: &Config) -> anyhow::Result<()> {
    panic!("fetch_tools ne doit pas être appelé");
}

fn no_camera(_: &dyn CommandRunner) -> anyhow::Result<()> {
    panic!("la caméra ne doit pas être installée");
}

/// L'accélération reste inutilisable : rien n'est activé.
fn no_fix(_: &dyn CommandRunner) -> anyhow::Result<Ready> {
    Ok(Ready::Continue)
}

fn no_app(_: &dyn CommandRunner) {}

const LIST_ALL: &str = "Installed packages:\n  Path | Version | Description | Location\n  ------- | ------- | ------- | -------\n  emulator | 34.2.16 | Android Emulator | emulator\n  platform-tools | 35.0.2 | Platform-Tools | platform-tools\n  system-images;android-34;google_apis;x86_64 | 12 | Google APIs Intel x86_64 Atom System Image | system-images/android-34/google_apis/x86_64\n";

fn strs(args: &[OsString]) -> Vec<String> {
    args.iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect()
}

#[test]
fn patch_replaces_and_appends() {
    let out = patch_config_ini(
        "hw.ramSize=2048\r\nabi.type=x86_64\r\n",
        &[("hw.ramSize", "4096"), ("hw.keyboard", "yes")],
    );
    assert_eq!(out, "hw.ramSize=4096\nabi.type=x86_64\nhw.keyboard=yes\n");
}

#[test]
fn patch_keeps_other_lines_and_order() {
    let out = patch_config_ini("a=1\n\n# note\nb = 2\nc=3", &[("b", "9")]);
    assert_eq!(out, "a=1\n\n# note\nb=9\nc=3\n");
}

#[test]
fn avd_overrides_match_constraints() {
    assert_eq!(
        AVD_OVERRIDES,
        [
            ("disk.dataPartition.size", "8G"),
            ("hw.keyboard", "yes"),
            ("hw.gpu.enabled", "yes"),
            ("hw.gpu.mode", "host"),
            ("PlayStore.enabled", "no"),
        ]
    );
}

#[test]
fn installed_packages_parsing() {
    let text = "Installed packages:\r\n  Path                 | Version | Description        | Location\r\n  -------              | ------- | -------            | -------\r\n  emulator             | 34.2.16 | Android Emulator   | emulator\r\n  platform-tools       | 35.0.2  | Platform-Tools     | platform-tools\r\n\r\nAvailable Packages:\r\n  Path | Version\r\n  build-tools;1.0 | 1.0\r\n";
    assert_eq!(
        parse_installed_packages(text),
        vec!["emulator".to_string(), "platform-tools".to_string()]
    );
}

#[test]
fn installed_packages_parsing_splits_on_lone_cr() {
    // Barre de progression terminée par \r, collée à l'en-tête.
    let text = "[=======================================] 100% Computing updates...      \rInstalled packages:\r\n  Path | Version | Description | Location\r\n  ------- | ------- | ------- | -------\r\n  emulator | 34.2.16 | Android Emulator | emulator\r\n  platform-tools | 35.0.2 | Platform-Tools | platform-tools\r\n";
    assert_eq!(
        parse_installed_packages(text),
        vec!["emulator".to_string(), "platform-tools".to_string()]
    );
    let lone =
        "Installed packages:\r  Path | V\r  ---- | -\r  emulator | 1\r  platform-tools | 2\r";
    assert_eq!(
        parse_installed_packages(lone),
        vec!["emulator".to_string(), "platform-tools".to_string()]
    );
}

#[test]
fn installed_packages_empty() {
    assert!(parse_installed_packages("Installed packages:\n").is_empty());
    assert!(parse_installed_packages("").is_empty());
}

#[test]
fn sdk_env_values() {
    let cfg = Config {
        sdk_dir: "/a b/é/sdk".into(),
        ..Config::default()
    };
    let env = sdk_env(&cfg);
    let get = |k: &str| env.iter().find(|(n, _)| *n == k).unwrap().1.clone();
    assert_eq!(get("ANDROID_SDK_ROOT"), OsString::from("/a b/é/sdk"));
    assert_eq!(get("ANDROID_HOME"), OsString::from("/a b/é/sdk"));
    assert_eq!(
        Path::new(&get("ANDROID_AVD_HOME")),
        Path::new("/a b/é/sdk").join("avd")
    );
}

#[test]
fn doctor_failure_stops_setup() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    let r = FakeRunner::new();
    let doctor = || {
        vec![
            Check::Ok("fine".into()),
            Check::Fail {
                what: "Java manquant".into(),
                fix: "x".into(),
            },
            Check::Fail {
                what: "Disque plein".into(),
                fix: "y".into(),
            },
        ]
    };
    let err = run_setup_with(
        &r,
        &cfg,
        &doctor,
        &no_fetch,
        None,
        &ok_shortcut,
        &yes,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap_err();
    let msg = format!("{err:#}");
    assert!(msg.contains("Java manquant") && msg.contains("Disque plein"));
    assert!(r.calls().is_empty());
}

#[test]
fn warning_does_not_stop_setup() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    install_fake_tools(&cfg);
    make_avd(&cfg, "");
    let r = FakeRunner::new();
    r.expect("sdkmanager.bat", &["--licenses"], out(0, "", ""));
    r.expect(
        "sdkmanager.bat",
        &["--list_installed"],
        out(0, LIST_ALL, ""),
    );
    accel_ok(&r);
    let doctor = || {
        vec![
            Check::Ok("ok".into()),
            Check::Warn {
                what: "Avertissement".into(),
                fix: "x".into(),
            },
        ]
    };
    run_setup_with(
        &r,
        &cfg,
        &doctor,
        &no_fetch,
        None,
        &ok_shortcut,
        &yes,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap();
}

#[test]
fn absent_tools_trigger_fetch() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    let r = FakeRunner::new();
    r.expect("sdkmanager.bat", &["--licenses"], out(0, "", ""));
    r.expect(
        "sdkmanager.bat",
        &["--list_installed"],
        out(0, LIST_ALL, ""),
    );
    accel_ok(&r);
    make_avd(&cfg, "hw.ramSize=2048\n");
    let fetched = Cell::new(0);
    let fetch = |c: &Config| {
        fetched.set(fetched.get() + 1);
        install_fake_tools(c);
        Ok(())
    };
    run_setup_with(
        &r,
        &cfg,
        &healthy,
        &fetch,
        None,
        &ok_shortcut,
        &yes,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap();
    assert_eq!(fetched.get(), 1);
}

#[test]
fn present_tools_skip_fetch() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    install_fake_tools(&cfg);
    make_avd(&cfg, "");
    let r = FakeRunner::new();
    r.expect("sdkmanager.bat", &["--licenses"], out(0, "", ""));
    r.expect(
        "sdkmanager.bat",
        &["--list_installed"],
        out(0, LIST_ALL, ""),
    );
    accel_ok(&r);
    run_setup_with(
        &r,
        &cfg,
        &healthy,
        &no_fetch,
        None,
        &ok_shortcut,
        &yes,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap();
}

#[test]
fn setup_never_auto_accepts_licenses() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    install_fake_tools(&cfg);
    make_avd(&cfg, "");
    let r = FakeRunner::new();
    r.expect("sdkmanager.bat", &["--licenses"], out(0, "", ""));
    r.expect(
        "sdkmanager.bat",
        &["--list_installed"],
        out(0, LIST_ALL, ""),
    );
    accel_ok(&r);
    run_setup_with(
        &r,
        &cfg,
        &healthy,
        &no_fetch,
        None,
        &ok_shortcut,
        &yes,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap();
    // run_interactive est enregistré comme run(), donc on vérifie par la liste
    // d'appels : l'appel --licenses existe, et aucun stdin n'a été fourni.
    let calls = r.calls();
    let lic: Vec<_> = calls
        .iter()
        .filter(|(_, a)| strs(a).contains(&"--licenses".to_string()))
        .collect();
    assert_eq!(lic.len(), 1);
    assert!(r.stdin_calls().is_empty());
}

#[test]
fn licenses_use_inherited_stdio_runner() {
    // Un runner dont run() échoue pour --licenses : seul run_interactive passe.
    use riotdroid::runner::CommandRunner;
    use std::ffi::OsStr;
    use std::path::PathBuf;
    use std::process::Child;
    struct Strict {
        inner: FakeRunner,
        interactive: Cell<u32>,
    }
    impl CommandRunner for Strict {
        fn run(&self, p: &Path, a: &[&OsStr], e: &[(&str, &OsStr)]) -> anyhow::Result<Output> {
            assert!(
                !a.iter().any(|x| *x == "--licenses"),
                "run() avec --licenses"
            );
            self.inner.run(p, a, e)
        }
        fn run_with_stdin(
            &self,
            p: &Path,
            a: &[&OsStr],
            e: &[(&str, &OsStr)],
            s: &str,
        ) -> anyhow::Result<Output> {
            assert!(!a.iter().any(|x| *x == "--licenses"));
            self.inner.run_with_stdin(p, a, e, s)
        }
        fn run_interactive(
            &self,
            p: &Path,
            a: &[&OsStr],
            e: &[(&str, &OsStr)],
        ) -> anyhow::Result<i32> {
            if a.iter().any(|x| *x == "--licenses") {
                self.interactive.set(self.interactive.get() + 1);
            }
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
    let _: Option<PathBuf> = None;
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    install_fake_tools(&cfg);
    make_avd(&cfg, "");
    let s = Strict {
        inner: FakeRunner::new(),
        interactive: Cell::new(0),
    };
    s.inner
        .expect("sdkmanager.bat", &["--licenses"], out(0, "", ""));
    s.inner.expect(
        "sdkmanager.bat",
        &["--list_installed"],
        out(0, LIST_ALL, ""),
    );
    accel_ok(&s.inner);
    run_setup_with(
        &s,
        &cfg,
        &healthy,
        &no_fetch,
        None,
        &ok_shortcut,
        &yes,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap();
    assert_eq!(s.interactive.get(), 1);
}

#[test]
fn refused_licenses_stop_setup() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    install_fake_tools(&cfg);
    let r = FakeRunner::new();
    r.expect("sdkmanager.bat", &["--licenses"], out(1, "", ""));
    let err = run_setup_with(
        &r,
        &cfg,
        &healthy,
        &no_fetch,
        None,
        &ok_shortcut,
        &yes,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap_err();
    assert_eq!(
        format!("{err:#}"),
        "sdkmanager a échoué ou les licences n'ont pas été acceptées (code 1). Installation arrêtée."
    );
    assert!(!r
        .calls()
        .iter()
        .any(|(_, a)| strs(a).contains(&"create".to_string())));
    assert_eq!(r.calls().len(), 1);
}

#[test]
fn installs_only_missing_packages_with_separate_args() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    install_fake_tools(&cfg);
    make_avd(&cfg, "");
    let r = FakeRunner::new();
    let root = format!("--sdk_root={}", cfg.sdk_dir.display());
    r.expect("sdkmanager.bat", &["--licenses"], out(0, "", ""));
    r.expect(
        "sdkmanager.bat",
        &["--list_installed"],
        out(0, "Installed packages:\n  Path | V | D | L\n  ---- | - | - | -\n  emulator | 1 | x | emulator\n", ""),
    );
    accel_ok(&r);
    r.expect("sdkmanager.bat", &["platform-tools"], out(0, "", ""));
    run_setup_with(
        &r,
        &cfg,
        &healthy,
        &no_fetch,
        None,
        &ok_shortcut,
        &yes,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap();
    let calls = r.calls();
    let install = calls
        .iter()
        .map(|(_, a)| strs(a))
        .find(|a| a.contains(&"platform-tools".to_string()))
        .unwrap();
    assert!(install.contains(&root));
    assert!(install.contains(&SYSTEM_IMAGE.to_string()));
    assert!(!install.contains(&"emulator".to_string()));
    // --sdk_root présent sur chaque appel sdkmanager
    for (p, a) in calls.iter().filter(|(p, _)| p.ends_with("sdkmanager.bat")) {
        assert!(strs(a).contains(&root), "sans --sdk_root : {p:?} {a:?}");
    }
}

#[test]
fn failed_install_reports_exit_code() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    install_fake_tools(&cfg);
    let r = FakeRunner::new();
    r.expect("sdkmanager.bat", &["--licenses"], out(0, "", ""));
    r.expect(
        "sdkmanager.bat",
        &["--list_installed"],
        out(0, "Installed packages:\n", ""),
    );
    accel_ok(&r);
    r.expect(
        "sdkmanager.bat",
        &["platform-tools"],
        out(1, "", "réseau coupé"),
    );
    let err = run_setup_with(
        &r,
        &cfg,
        &healthy,
        &no_fetch,
        None,
        &ok_shortcut,
        &yes,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap_err();
    let msg = format!("{err:#}");
    assert_eq!(msg, "L'installation des paquets a échoué (code 1).");
}

#[test]
fn missing_config_ini_after_create_is_an_error() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    install_fake_tools(&cfg);
    let r = FakeRunner::new();
    r.expect("sdkmanager.bat", &["--licenses"], out(0, "", ""));
    r.expect(
        "sdkmanager.bat",
        &["--list_installed"],
        out(0, LIST_ALL, ""),
    );
    accel_ok(&r);
    r.expect("avdmanager.bat", &["create", "avd"], out(0, "", ""));
    // L'avdmanager factice ne crée rien : config.ini manque, setup doit le signaler.
    let ini = cfg
        .sdk_dir
        .join("avd")
        .join("riotdroid.avd")
        .join("config.ini");
    let err = run_setup_with(
        &r,
        &cfg,
        &healthy,
        &no_fetch,
        None,
        &ok_shortcut,
        &yes,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap_err();
    assert!(format!("{err:#}").contains("config.ini"));
    assert_eq!(r.stdin_calls(), vec!["no\n".to_string()]);
    let calls = r.calls();
    let create = calls
        .iter()
        .map(|(_, a)| strs(a))
        .find(|a| a.contains(&"create".to_string()))
        .unwrap();
    assert_eq!(
        create,
        vec![
            "create",
            "avd",
            "-n",
            "riotdroid",
            "-k",
            SYSTEM_IMAGE,
            "-d",
            "pixel_7",
            "--force"
        ]
    );
    assert!(!ini.exists());
}

#[test]
fn failed_avdmanager_reports_stderr() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    install_fake_tools(&cfg);
    let r = FakeRunner::new();
    r.expect("sdkmanager.bat", &["--licenses"], out(0, "", ""));
    r.expect(
        "sdkmanager.bat",
        &["--list_installed"],
        out(0, LIST_ALL, ""),
    );
    accel_ok(&r);
    r.expect(
        "avdmanager.bat",
        &["create", "avd"],
        out(1, "", "paquet absent"),
    );
    let err = run_setup_with(
        &r,
        &cfg,
        &healthy,
        &no_fetch,
        None,
        &ok_shortcut,
        &yes,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap_err();
    assert!(format!("{err:#}").contains("paquet absent"));
}

#[test]
fn existing_avd_gets_patched_and_not_recreated() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    install_fake_tools(&cfg);
    make_avd(&cfg, "hw.ramSize=2048\r\nabi.type=x86_64\r\n");
    let r = FakeRunner::new();
    r.expect("sdkmanager.bat", &["--licenses"], out(0, "", ""));
    r.expect(
        "sdkmanager.bat",
        &["--list_installed"],
        out(0, LIST_ALL, ""),
    );
    accel_ok(&r);
    run_setup_with(
        &r,
        &cfg,
        &healthy,
        &no_fetch,
        None,
        &ok_shortcut,
        &yes,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap();
    let text = std::fs::read_to_string(
        cfg.sdk_dir
            .join("avd")
            .join("riotdroid.avd")
            .join("config.ini"),
    )
    .unwrap();
    assert_eq!(text, patched_profile());
    assert!(r.stdin_calls().is_empty());
    assert!(!r
        .calls()
        .iter()
        .any(|(p, _)| p.to_string_lossy().contains("avdmanager")));
}

#[test]
fn second_setup_is_noop() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    install_fake_tools(&cfg);
    make_avd(&cfg, "");
    let r = FakeRunner::new();
    r.expect("sdkmanager.bat", &["--licenses"], out(0, "", ""));
    r.expect(
        "sdkmanager.bat",
        &["--list_installed"],
        out(0, LIST_ALL, ""),
    );
    accel_ok(&r);
    run_setup_with(
        &r,
        &cfg,
        &healthy,
        &no_fetch,
        None,
        &ok_shortcut,
        &yes,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap();
    let ini = cfg.sdk_dir.join("avd/riotdroid.avd/config.ini");
    let first = std::fs::read_to_string(&ini).unwrap();
    let before = r.calls().len();
    run_setup_with(
        &r,
        &cfg,
        &healthy,
        &no_fetch,
        None,
        &ok_shortcut,
        &yes,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap();
    assert_eq!(std::fs::read_to_string(&ini).unwrap(), first);
    // Aucun appel d'installation ni avdmanager : seulement --licenses,
    // --list_installed et la vérification de l'accélération.
    for (p, a) in r.calls().iter().skip(before) {
        assert!(!p.to_string_lossy().contains("avdmanager"));
        let a = strs(a);
        assert!(
            a.contains(&"--licenses".to_string())
                || a.contains(&"--list_installed".to_string())
                || a.contains(&"-accel-check".to_string())
        );
    }
}

/// Environnement reçu par un appel.
type Env = Vec<(String, OsString)>;

/// Délègue à un FakeRunner ; enregistre l'environnement de chaque appel et les
/// appels `run_interactive`. Si `creates_avd`, l'appel `create avd` crée les
/// fichiers de l'appareil comme le vrai avdmanager.
struct Recorder {
    inner: FakeRunner,
    cfg: Config,
    creates_avd: bool,
    envs: RefCell<Vec<(Vec<String>, Env)>>,
    interactive: RefCell<Vec<Vec<String>>>,
}

impl Recorder {
    fn new(cfg: &Config, creates_avd: bool) -> Self {
        Recorder {
            inner: FakeRunner::new(),
            cfg: cfg.clone(),
            creates_avd,
            envs: RefCell::new(Vec::new()),
            interactive: RefCell::new(Vec::new()),
        }
    }

    fn record(&self, a: &[&OsStr], e: &[(&str, &OsStr)]) {
        let args: Vec<String> = a.iter().map(|x| x.to_string_lossy().into_owned()).collect();
        if self.creates_avd && args.iter().any(|x| x == "create") {
            let home = self.cfg.sdk_dir.join("avd");
            std::fs::create_dir_all(home.join("riotdroid.avd")).unwrap();
            std::fs::write(
                home.join("riotdroid.avd").join("config.ini"),
                "hw.ramSize=1536\nabi.type=x86_64\n",
            )
            .unwrap();
            std::fs::write(home.join("riotdroid.ini"), "path=x\n").unwrap();
        }
        self.envs.borrow_mut().push((
            args,
            e.iter()
                .map(|(k, v)| (k.to_string(), v.to_os_string()))
                .collect(),
        ));
    }

    fn env_of(&self, arg: &str) -> Env {
        self.envs
            .borrow()
            .iter()
            .find(|(a, _)| a.iter().any(|x| x == arg))
            .unwrap_or_else(|| panic!("pas d'appel avec {arg}"))
            .1
            .clone()
    }
}

impl CommandRunner for Recorder {
    fn run(&self, p: &Path, a: &[&OsStr], e: &[(&str, &OsStr)]) -> anyhow::Result<Output> {
        self.record(a, e);
        self.inner.run(p, a, e)
    }
    fn run_with_stdin(
        &self,
        p: &Path,
        a: &[&OsStr],
        e: &[(&str, &OsStr)],
        s: &str,
    ) -> anyhow::Result<Output> {
        self.record(a, e);
        self.inner.run_with_stdin(p, a, e, s)
    }
    fn run_interactive(&self, p: &Path, a: &[&OsStr], e: &[(&str, &OsStr)]) -> anyhow::Result<i32> {
        self.record(a, e);
        self.interactive
            .borrow_mut()
            .push(a.iter().map(|x| x.to_string_lossy().into_owned()).collect());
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

/// Programme licences, liste (rien d'installé), installation et accélération.
fn program_full_install(r: &FakeRunner) {
    r.expect("sdkmanager.bat", &["--licenses"], out(0, "", ""));
    r.expect(
        "sdkmanager.bat",
        &["--list_installed"],
        out(0, "Installed packages:\n", ""),
    );
    r.expect("sdkmanager.bat", &["platform-tools"], out(0, "", ""));
    accel_ok(r);
    r.expect("avdmanager.bat", &["create", "avd"], out(0, "", ""));
}

#[test]
fn creates_avd_with_no_on_stdin_and_patches_config() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    install_fake_tools(&cfg);
    let r = Recorder::new(&cfg, true);
    program_full_install(&r.inner);
    run_setup_with(
        &r,
        &cfg,
        &healthy,
        &no_fetch,
        None,
        &ok_shortcut,
        &yes,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap();
    assert_eq!(r.inner.stdin_calls(), vec!["no\n".to_string()]);
    let text = std::fs::read_to_string(avd_dir(&cfg).join("config.ini")).unwrap();
    assert_eq!(text, patched_profile());
    assert!(avd_complete(&cfg));
}

#[test]
fn packages_are_installed_with_visible_progress() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    install_fake_tools(&cfg);
    let r = Recorder::new(&cfg, true);
    program_full_install(&r.inner);
    run_setup_with(
        &r,
        &cfg,
        &healthy,
        &no_fetch,
        None,
        &ok_shortcut,
        &yes,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap();
    let interactive = r.interactive.borrow();
    assert!(
        interactive
            .iter()
            .any(|a| a.contains(&"platform-tools".to_string())
                && a.contains(&SYSTEM_IMAGE.to_string())),
        "{interactive:?}"
    );
}

#[test]
fn incomplete_avd_is_recreated_with_force() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    install_fake_tools(&cfg);
    // Dossier .avd et config.ini présents, mais riotdroid.ini absent.
    let d = avd_dir(&cfg);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("config.ini"), "").unwrap();
    assert!(!avd_complete(&cfg));
    let r = Recorder::new(&cfg, true);
    program_full_install(&r.inner);
    run_setup_with(
        &r,
        &cfg,
        &healthy,
        &no_fetch,
        None,
        &ok_shortcut,
        &yes,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap();
    let calls = r.inner.calls();
    let args = calls
        .iter()
        .map(|(_, a)| strs(a))
        .find(|a| a.contains(&"create".to_string()))
        .expect("avdmanager create attendu");
    assert!(args.contains(&"--force".to_string()), "{args:?}");
    assert!(avd_complete(&cfg));
}

#[test]
fn avd_complete_needs_config_ini_and_avd_ini() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    assert!(!avd_complete(&cfg));
    std::fs::create_dir_all(avd_dir(&cfg)).unwrap();
    assert!(!avd_complete(&cfg));
    std::fs::write(avd_dir(&cfg).join("config.ini"), "").unwrap();
    assert!(!avd_complete(&cfg));
    std::fs::write(avd_home(&cfg).join("riotdroid.ini"), "").unwrap();
    assert!(avd_complete(&cfg));
    std::fs::remove_file(avd_dir(&cfg).join("config.ini")).unwrap();
    assert!(!avd_complete(&cfg));
}

#[test]
fn unusable_acceleration_after_install_stops_setup() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    install_fake_tools(&cfg);
    let r = FakeRunner::new();
    r.expect("sdkmanager.bat", &["--licenses"], out(0, "", ""));
    r.expect(
        "sdkmanager.bat",
        &["--list_installed"],
        out(0, LIST_ALL, ""),
    );
    r.expect(
        "emulator.exe",
        &["-accel-check"],
        out(1, "accel:\n7\nWHPX is not installed\naccel\n", ""),
    );
    let err = run_setup_with(
        &r,
        &cfg,
        &healthy,
        &no_fetch,
        None,
        &ok_shortcut,
        &yes,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap_err();
    let msg = format!("{err:#}");
    assert!(msg.contains(riotdroid::doctor::FIX_HYPERVISOR), "{msg}");
    assert!(!r
        .calls()
        .iter()
        .any(|(p, _)| p.to_string_lossy().contains("avdmanager")));
}

#[test]
fn validated_java_home_is_given_to_sdk_tools() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    install_fake_tools(&cfg);
    let r = Recorder::new(&cfg, true);
    program_full_install(&r.inner);
    let jdk = Path::new("/jdk 21/é");
    run_setup_with(
        &r,
        &cfg,
        &healthy,
        &no_fetch,
        Some(jdk),
        &ok_shortcut,
        &yes,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap();
    for arg in ["--licenses", "--list_installed", "platform-tools", "create"] {
        let env = r.env_of(arg);
        let java_home = env.iter().find(|(k, _)| k == "JAVA_HOME");
        assert_eq!(
            java_home.map(|(_, v)| v.clone()),
            Some(OsString::from("/jdk 21/é")),
            "{arg}"
        );
        assert!(env.iter().any(|(k, _)| k == "ANDROID_SDK_ROOT"), "{arg}");
    }
}

#[test]
fn without_java_home_tools_env_has_no_java_home() {
    let cfg = cfg_in(Path::new("/sdk"));
    assert!(!tools_env(&cfg, None).iter().any(|(k, _)| *k == "JAVA_HOME"));
    let env = tools_env(&cfg, Some(Path::new("/jdk")));
    assert!(env
        .iter()
        .any(|(k, v)| *k == "JAVA_HOME" && v == &OsString::from("/jdk")));
    assert_eq!(env.len(), sdk_env(&cfg).len() + 1);
}

#[test]
fn setup_creates_shortcut_and_survives_its_failure() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    install_fake_tools(&cfg);
    make_avd(&cfg, "");
    let r = FakeRunner::new();
    r.expect("sdkmanager.bat", &["--licenses"], out(0, "", ""));
    r.expect(
        "sdkmanager.bat",
        &["--list_installed"],
        out(0, LIST_ALL, ""),
    );
    accel_ok(&r);
    let calls = Cell::new(0);
    let shortcut = |_: &dyn CommandRunner| {
        calls.set(calls.get() + 1);
        Ok(Some(std::path::PathBuf::from("C:\\Bureau\\RiotDroid.lnk")))
    };
    run_setup_with(
        &r, &cfg, &healthy, &no_fetch, None, &shortcut, &yes, None, &no_camera, &no_fix, &no_app,
    )
    .unwrap();
    assert_eq!(calls.get(), 1);

    let failing = |_: &dyn CommandRunner| {
        calls.set(calls.get() + 1);
        Err(anyhow::anyhow!("Accès refusé"))
    };
    run_setup_with(
        &r, &cfg, &healthy, &no_fetch, None, &failing, &yes, None, &no_camera, &no_fix, &no_app,
    )
    .unwrap();
    assert_eq!(calls.get(), 2);
}

const OLD_INI: &str = "PlayStore.enabled=yes\r\nimage.sysdir.1=system-images\\android-34\\google_apis_playstore\\x86_64\\\r\nhw.ramSize=4096\r\n";

#[test]
fn new_image_has_no_play_store() {
    assert_eq!(SYSTEM_IMAGE, "system-images;android-34;google_apis;x86_64");
    assert_eq!(
        OLD_SYSTEM_IMAGE,
        "system-images;android-34;google_apis_playstore;x86_64"
    );
    assert!(AVD_OVERRIDES.contains(&("PlayStore.enabled", "no")));
}

#[test]
fn old_avd_is_detected() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    // config.ini absent : pas l'ancien appareil.
    assert!(!uses_play_store(&cfg));
    make_avd(
        &cfg,
        "image.sysdir.1=system-images\\android-34\\google_apis_playstore\\x86_64\\\r\n",
    );
    assert!(uses_play_store(&cfg));
    make_avd(
        &cfg,
        "image.sysdir.1=system-images\\android-34\\google_apis\\x86_64\\\nPlayStore.enabled=no\n",
    );
    assert!(!uses_play_store(&cfg));
    make_avd(
        &cfg,
        "image.sysdir.1=system-images\\android-34\\google_apis\\x86_64\\\nPlayStore.enabled = yes\n",
    );
    assert!(uses_play_store(&cfg));
}

#[test]
fn migration_texts_are_exact() {
    assert_eq!(
        MIGRATION,
        "L'appareil virtuel utilise l'image avec Play Store, qui demande un compte Google. Il va être recréé sans Play Store : les données de l'émulateur seront effacées et l'ancienne image (~1,5 Go) supprimée. Continuer ? (o/N)"
    );
    assert_eq!(
        REFUSED,
        "Appareil virtuel gardé tel quel. RiotDroid ne peut pas l'utiliser sans compte Google : relance `riotdroid setup` pour le remplacer."
    );
}

#[test]
fn refused_migration_touches_nothing() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    install_fake_tools(&cfg);
    make_avd(&cfg, OLD_INI);
    let r = FakeRunner::new();
    let asked = RefCell::new(Vec::new());
    let no = |q: &str| {
        asked.borrow_mut().push(q.to_string());
        false
    };
    let doctor = || -> Vec<Check> { panic!("pas de diagnostic après un refus") };
    let err = run_setup_with(
        &r,
        &cfg,
        &doctor,
        &no_fetch,
        None,
        &ok_shortcut,
        &no,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap_err();
    assert_eq!(format!("{err:#}"), REFUSED);
    assert_eq!(*asked.borrow(), [MIGRATION.to_string()]);
    assert!(r.calls().is_empty());
    assert_eq!(
        std::fs::read_to_string(avd_dir(&cfg).join("config.ini")).unwrap(),
        OLD_INI
    );
}

/// Programme une migration : adb présent (aucun émulateur en marche), ancienne
/// image installée, nouvelle absente, création de l'appareil.
fn program_migration(cfg: &Config, r: &FakeRunner, uninstall: Output) {
    let adb = SdkPaths::new(&cfg.sdk_dir).adb;
    std::fs::create_dir_all(adb.parent().unwrap()).unwrap();
    std::fs::write(&adb, "").unwrap();
    r.expect(
        "adb.exe",
        &["devices"],
        out(0, "List of devices attached\n", ""),
    );
    r.expect("sdkmanager.bat", &["--licenses"], out(0, "", ""));
    r.expect(
        "sdkmanager.bat",
        &["--list_installed"],
        out(0, "Installed packages:\n  Path | V | D | L\n  ---- | - | - | -\n  emulator | 1 | x | emulator\n  platform-tools | 1 | x | platform-tools\n  system-images;android-34;google_apis_playstore;x86_64 | 1 | x | y\n", ""),
    );
    r.expect("sdkmanager.bat", &["--uninstall"], uninstall);
    r.expect("sdkmanager.bat", &[SYSTEM_IMAGE], out(0, "", ""));
    accel_ok(r);
    r.expect("avdmanager.bat", &["create", "avd"], out(0, "", ""));
}

#[test]
fn accepted_migration_recreates_and_uninstalls_old_image() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    install_fake_tools(&cfg);
    make_avd(&cfg, OLD_INI);
    let r = Recorder::new(&cfg, true);
    program_migration(&cfg, &r.inner, out(0, "", ""));
    run_setup_with(
        &r,
        &cfg,
        &healthy,
        &no_fetch,
        None,
        &ok_shortcut,
        &yes,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap();
    let calls: Vec<Vec<String>> = r.inner.calls().iter().map(|(_, a)| strs(a)).collect();
    let pos = |pred: &dyn Fn(&Vec<String>) -> bool| {
        calls
            .iter()
            .position(pred)
            .unwrap_or_else(|| panic!("appel absent : {calls:?}"))
    };
    let stop = pos(&|a| a.contains(&"devices".to_string()));
    let install =
        pos(&|a| a.contains(&SYSTEM_IMAGE.to_string()) && !a.contains(&"create".to_string()));
    let create = pos(&|a| a.contains(&"create".to_string()) && a.contains(&"--force".to_string()));
    let uninstall = pos(&|a| a.contains(&"--uninstall".to_string()));
    assert!(
        stop < install && install < create && create < uninstall,
        "{calls:?}"
    );
    assert_eq!(
        calls[uninstall],
        [
            format!("--sdk_root={}", cfg.sdk_dir.display()),
            "--uninstall".to_string(),
            OLD_SYSTEM_IMAGE.to_string()
        ]
    );
    assert!(!uses_play_store(&cfg));
    let text = std::fs::read_to_string(avd_dir(&cfg).join("config.ini")).unwrap();
    assert!(text.contains("PlayStore.enabled=no"), "{text}");
}

#[test]
fn failed_uninstall_of_old_image_is_only_a_warning() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    install_fake_tools(&cfg);
    make_avd(&cfg, OLD_INI);
    let r = Recorder::new(&cfg, true);
    program_migration(&cfg, &r.inner, out(1, "", "fichier verrouillé"));
    run_setup_with(
        &r,
        &cfg,
        &healthy,
        &no_fetch,
        None,
        &ok_shortcut,
        &yes,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap();
    assert!(avd_complete(&cfg) && !uses_play_store(&cfg));
}

#[test]
fn setup_offers_camera_once() {
    const QUESTION: &str = "Installer la caméra RiotDroid (scan des QR codes) ? Windows demandera les droits administrateur. [o/N]";
    // (caméra activée, état, réponse, question posée, installation tentée)
    let cases = [
        (true, Some(InstallState::Missing), false, true, false),
        (true, Some(InstallState::Missing), true, true, true),
        (true, Some(InstallState::Outdated), true, true, true),
        (true, Some(InstallState::Ready), true, false, false),
        (true, None, true, false, false),
        (false, Some(InstallState::Missing), true, false, false),
    ];
    for (camera, state, answer, asks, installs) in cases {
        let tmp = TempDir::new().unwrap();
        let cfg = Config {
            camera,
            ..cfg_in(tmp.path())
        };
        install_fake_tools(&cfg);
        let r = Recorder::new(&cfg, true);
        program_full_install(&r.inner);
        let asked = RefCell::new(Vec::new());
        let confirm = |q: &str| {
            asked.borrow_mut().push(q.to_string());
            answer
        };
        let attempts = Cell::new(0);
        // L'installation échoue : l'installation de RiotDroid réussit quand même.
        let install = |_: &dyn CommandRunner| -> anyhow::Result<()> {
            attempts.set(attempts.get() + 1);
            anyhow::bail!("Installation refusée ou impossible.")
        };
        run_setup_with(
            &r,
            &cfg,
            &healthy,
            &no_fetch,
            None,
            &ok_shortcut,
            &confirm,
            state,
            &install,
            &no_fix,
            &no_app,
        )
        .unwrap();
        let expected: Vec<String> = asks.then(|| QUESTION.to_string()).into_iter().collect();
        assert_eq!(*asked.borrow(), expected, "{state:?}");
        assert_eq!(attempts.get(), i32::from(installs), "{state:?}");
    }
}

/// Appareil incomplet (sans `riotdroid.ini`) ; `userdata` : nom du fichier de données.
fn make_broken_avd(cfg: &Config, userdata: Option<&str>) {
    std::fs::create_dir_all(avd_dir(cfg)).unwrap();
    std::fs::write(avd_dir(cfg).join("config.ini"), "").unwrap();
    if let Some(name) = userdata {
        std::fs::write(avd_dir(cfg).join(name), "comptes").unwrap();
    }
}

#[test]
fn user_data_is_found_by_file_name_prefix() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    assert!(!has_user_data(&cfg));
    make_broken_avd(&cfg, Some("userdata.img"));
    assert!(!has_user_data(&cfg));
    for name in ["userdata-qemu.img", "userdata-qemu.img.qcow2"] {
        let file = avd_dir(&cfg).join(name);
        std::fs::write(&file, "").unwrap();
        assert!(has_user_data(&cfg), "{name}");
        std::fs::remove_file(file).unwrap();
    }
}

#[test]
fn broken_device_with_data_is_kept_when_refused() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    install_fake_tools(&cfg);
    make_broken_avd(&cfg, Some("userdata-qemu.img.qcow2"));
    let r = FakeRunner::new();
    let asked = RefCell::new(Vec::new());
    let no = |q: &str| {
        asked.borrow_mut().push(q.to_string());
        false
    };
    let doctor = || -> Vec<Check> { panic!("pas de diagnostic après un refus") };
    let err = run_setup_with(
        &r,
        &cfg,
        &doctor,
        &no_fetch,
        None,
        &ok_shortcut,
        &no,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap_err();
    assert_eq!(
        format!("{err:#}"),
        format!(
            "Appareil Android gardé tel quel, avec les données de tes comptes. Il manque un de ses fichiers de réglages : réponds Non tant que le dossier « {} » n'est pas sauvegardé.",
            avd_home(&cfg).display()
        )
    );
    assert_eq!(*asked.borrow(), [RECREATE.to_string()]);
    assert!(r.calls().is_empty());
    assert_eq!(
        std::fs::read_to_string(avd_dir(&cfg).join("userdata-qemu.img.qcow2")).unwrap(),
        "comptes"
    );
}

#[test]
fn broken_device_with_data_is_recreated_when_accepted() {
    assert_eq!(
        RECREATE,
        "L'appareil Android est incomplet, mais il contient encore les données de tes comptes. Le recréer les effacera toutes. Continuer ? (o/N)"
    );
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    install_fake_tools(&cfg);
    make_broken_avd(&cfg, Some("userdata-qemu.img.qcow2"));
    let r = Recorder::new(&cfg, true);
    program_full_install(&r.inner);
    let asked = RefCell::new(Vec::new());
    let accept = |q: &str| {
        asked.borrow_mut().push(q.to_string());
        true
    };
    run_setup_with(
        &r,
        &cfg,
        &healthy,
        &no_fetch,
        None,
        &ok_shortcut,
        &accept,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap();
    assert_eq!(*asked.borrow(), [RECREATE.to_string()]);
    assert!(r
        .inner
        .calls()
        .iter()
        .any(|(p, a)| p.to_string_lossy().contains("avdmanager")
            && strs(a).contains(&"create".to_string())));
}

#[test]
fn broken_device_without_data_is_recreated_silently() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    install_fake_tools(&cfg);
    make_broken_avd(&cfg, None);
    let r = Recorder::new(&cfg, true);
    program_full_install(&r.inner);
    let never = |q: &str| -> bool { panic!("aucune question attendue : {q}") };
    run_setup_with(
        &r,
        &cfg,
        &healthy,
        &no_fetch,
        None,
        &ok_shortcut,
        &never,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap();
    assert!(avd_complete(&cfg));
}

#[test]
fn unreadable_device_folder_counts_as_user_data() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    std::fs::create_dir_all(avd_home(&cfg)).unwrap();
    // Un fichier à la place du dossier : la lecture échoue autrement que « absent ».
    std::fs::write(avd_dir(&cfg), "").unwrap();
    assert!(has_user_data(&cfg));
}

#[test]
fn data_appearing_during_setup_is_not_erased() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    let r = FakeRunner::new();
    program_full_install(&r);
    // Au premier contrôle il n'y a rien ; l'appareil incomplet et ses données
    // apparaissent pendant le téléchargement.
    let fetch = |c: &Config| {
        install_fake_tools(c);
        make_broken_avd(c, Some("userdata-qemu.img"));
        Ok(())
    };
    let never = |q: &str| -> bool { panic!("aucune question attendue : {q}") };
    let err = run_setup_with(
        &r,
        &cfg,
        &healthy,
        &fetch,
        None,
        &ok_shortcut,
        &never,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap_err();
    assert!(
        format!("{err:#}").starts_with("Appareil Android gardé tel quel"),
        "{err:#}"
    );
    assert!(!r
        .calls()
        .iter()
        .any(|(p, _)| p.to_string_lossy().contains("avdmanager")));
    assert!(avd_dir(&cfg).join("userdata-qemu.img").is_file());
}

#[test]
fn accepted_recreation_stops_the_emulator_first() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    install_fake_tools(&cfg);
    make_broken_avd(&cfg, Some("userdata-qemu.img"));
    let adb = SdkPaths::new(&cfg.sdk_dir).adb;
    std::fs::create_dir_all(adb.parent().unwrap()).unwrap();
    std::fs::write(&adb, "").unwrap();
    let r = Recorder::new(&cfg, true);
    r.inner.expect(
        "adb.exe",
        &["devices"],
        out(0, "List of devices attached\n", ""),
    );
    program_full_install(&r.inner);
    run_setup_with(
        &r,
        &cfg,
        &healthy,
        &no_fetch,
        None,
        &ok_shortcut,
        &yes,
        None,
        &no_camera,
        &no_fix,
        &no_app,
    )
    .unwrap();
    let calls: Vec<Vec<String>> = r.inner.calls().iter().map(|(_, a)| strs(a)).collect();
    let pos = |arg: &str| {
        calls
            .iter()
            .position(|a| a.iter().any(|x| x == arg))
            .unwrap_or_else(|| panic!("appel absent ({arg}) : {calls:?}"))
    };
    assert!(pos("devices") < pos("create"), "{calls:?}");
}

#[test]
fn app_is_offered_only_for_a_new_device() {
    for (existing, offers) in [(false, 1), (true, 0)] {
        let tmp = TempDir::new().unwrap();
        let cfg = cfg_in(tmp.path());
        install_fake_tools(&cfg);
        if existing {
            make_avd(&cfg, "");
        }
        let r = Recorder::new(&cfg, true);
        program_full_install(&r.inner);
        let offered = Cell::new(0);
        let offer = |_: &dyn CommandRunner| offered.set(offered.get() + 1);
        let ready = run_setup_with(
            &r,
            &cfg,
            &healthy,
            &no_fetch,
            None,
            &ok_shortcut,
            &yes,
            None,
            &no_camera,
            &no_fix,
            &offer,
        )
        .unwrap();
        assert_eq!(ready, Ready::Continue);
        assert_eq!(offered.get(), offers, "appareil existant : {existing}");
    }
}

#[test]
fn missing_acceleration_offers_the_hypervisor() {
    // (réponse de l'activation, accélération ensuite) -> résultat
    for (fixed, usable_after) in [
        (Ready::Reboot, false),
        (Ready::Continue, true),
        (Ready::Continue, false),
    ] {
        let tmp = TempDir::new().unwrap();
        let cfg = cfg_in(tmp.path());
        install_fake_tools(&cfg);
        let r = Recorder::new(&cfg, true);
        r.inner
            .expect("emulator.exe", &["-accel-check"], out(1, "", ""));
        program_full_install(&r.inner);
        let asked = Cell::new(0);
        let fix = |_: &dyn CommandRunner| {
            asked.set(asked.get() + 1);
            Ok(match fixed {
                Ready::Reboot => Ready::Reboot,
                Ready::Continue => Ready::Continue,
            })
        };
        // La seconde vérification réussit si l'activation a suffi.
        let checks = Cell::new(0);
        let runner = Accel {
            inner: &r,
            checks: &checks,
            usable_after,
        };
        let result = run_setup_with(
            &runner,
            &cfg,
            &healthy,
            &no_fetch,
            None,
            &ok_shortcut,
            &yes,
            None,
            &no_camera,
            &fix,
            &no_app,
        );
        assert_eq!(asked.get(), 1);
        match fixed {
            Ready::Reboot => {
                assert_eq!(result.unwrap(), Ready::Reboot);
                assert!(!avd_complete(&cfg));
            }
            Ready::Continue if usable_after => {
                assert_eq!(result.unwrap(), Ready::Continue);
                assert!(avd_complete(&cfg));
            }
            Ready::Continue => {
                assert!(result.is_err());
                assert!(!avd_complete(&cfg));
            }
        }
    }
}

/// Comme `Recorder`, mais la seconde vérification de l'accélération peut réussir.
struct Accel<'a> {
    inner: &'a Recorder,
    checks: &'a Cell<u32>,
    usable_after: bool,
}

impl CommandRunner for Accel<'_> {
    fn run(&self, p: &Path, a: &[&OsStr], e: &[(&str, &OsStr)]) -> anyhow::Result<Output> {
        if a.iter().any(|x| *x == "-accel-check") {
            self.checks.set(self.checks.get() + 1);
            if self.checks.get() > 1 && self.usable_after {
                return Ok(out(0, ACCEL_OK, ""));
            }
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
fn only_one_setup_at_a_time() {
    let tmp = TempDir::new().unwrap();
    // Dossier pas encore créé : premier lancement.
    let file = tmp.path().join("RiotDroid é").join("setup.lock");
    let ran = Cell::new(false);
    with_setup_lock(&file, || {
        let err = with_setup_lock(&file, || -> anyhow::Result<()> {
            panic!("la seconde installation ne doit pas commencer")
        })
        .unwrap_err();
        assert_eq!(
            format!("{err:#}"),
            "L'installation d'Android est déjà en cours dans une autre fenêtre."
        );
        ran.set(true);
        Ok(())
    })
    .unwrap();
    assert!(ran.get());
    assert!(file.is_file());
    // Rendu à la fin, même après un échec.
    with_setup_lock(&file, || -> anyhow::Result<()> { anyhow::bail!("raté") }).unwrap_err();
    with_setup_lock(&file, || Ok(())).unwrap();
}

#[test]
fn old_device_gets_the_new_profile() {
    let dir = TempDir::new().unwrap();
    let cfg = cfg_in(dir.path());
    make_avd(&cfg, "hw.ramSize=2048\nhw.lcd.width=1080\n");
    assert!(sync_profile(&cfg).unwrap());
    let text = std::fs::read_to_string(avd_dir(&cfg).join("config.ini")).unwrap();
    assert!(text.contains("hw.ramSize=4096\n"));
    assert!(
        text.contains("hw.lcd.width=1080\n"),
        "les autres lignes restent"
    );
    assert!(!sync_profile(&cfg).unwrap(), "déjà à jour");
}

/// Le profil complet attendu, avec le nombre de cœurs de ce PC.
fn patched_profile() -> String {
    let pc = std::thread::available_parallelism().map_or(4, |n| n.get());
    format!(
        "hw.ramSize=4096\nabi.type=x86_64\ndisk.dataPartition.size=8G\nhw.keyboard=yes\nhw.gpu.enabled=yes\nhw.gpu.mode=host\nPlayStore.enabled=no\nhw.cpu.ncore={}\n",
        riotdroid::avd::cores_for(pc)
    )
}

/// Six cœurs ouvrent plus vite que quatre, sans prendre plus de la moitié du PC.
#[test]
fn automatic_cores_are_capped_by_the_pc() {
    use riotdroid::avd::cores_for;
    assert_eq!(cores_for(16), 6);
    assert_eq!(cores_for(12), 6);
    assert_eq!(cores_for(8), 4);
    assert_eq!(cores_for(4), 2);
    assert_eq!(cores_for(1), 2);
}

/// 0 : automatique. Une valeur écrite à la main est ramenée à ce que le PC et
/// l'émulateur acceptent.
#[test]
fn chosen_cores_and_memory_stay_possible() {
    use riotdroid::avd::{cores, memory_gb};
    assert_eq!(cores(0, 16), 6);
    assert_eq!(cores(12, 16), 12);
    assert_eq!(cores(64, 16), 16);
    assert_eq!(cores(1, 16), 2);
    assert_eq!(cores(8, 1), 2);
    assert_eq!(memory_gb(0), 4);
    assert_eq!(memory_gb(6), 6);
    assert_eq!(memory_gb(1), 2);
    assert_eq!(memory_gb(64), 8);
}

#[test]
fn choices_follow_the_pc() {
    use riotdroid::avd::{core_choices, memory_choices};
    assert_eq!(core_choices(16), [2, 4, 6, 8, 12, 16]);
    assert_eq!(core_choices(6), [2, 4, 6]);
    assert_eq!(core_choices(1), [2]);
    // Jamais plus de la moitié de la mémoire du PC ; 4 Go restent proposés.
    assert_eq!(memory_choices(Some(32)), [2, 3, 4, 6, 8]);
    assert_eq!(memory_choices(Some(12)), [2, 3, 4, 6]);
    assert_eq!(memory_choices(Some(8)), [2, 3, 4]);
    assert_eq!(memory_choices(Some(4)), [2, 3, 4]);
    assert_eq!(memory_choices(None), [2, 3, 4, 6, 8]);
}

#[test]
fn chosen_memory_reaches_the_device() {
    let dir = TempDir::new().unwrap();
    let cfg = Config {
        memoire: 6,
        coeurs: 2,
        ..cfg_in(dir.path())
    };
    make_avd(&cfg, "hw.ramSize=4096\nhw.cpu.ncore=6\n");
    assert!(sync_profile(&cfg).unwrap());
    let text = std::fs::read_to_string(avd_dir(&cfg).join("config.ini")).unwrap();
    assert!(text.contains("hw.ramSize=6144\n"), "{text}");
    assert!(text.contains("hw.cpu.ncore=2\n"), "{text}");
}

#[test]
fn profile_sets_the_cores() {
    let dir = TempDir::new().unwrap();
    let cfg = cfg_in(dir.path());
    make_avd(&cfg, "hw.cpu.ncore=99\n");
    sync_profile(&cfg).unwrap();
    let text = std::fs::read_to_string(avd_dir(&cfg).join("config.ini")).unwrap();
    let pc = std::thread::available_parallelism().map_or(4, |n| n.get());
    let cores = riotdroid::avd::cores_for(pc);
    assert!(text.contains(&format!("hw.cpu.ncore={cores}\n")), "{text}");
}

#[test]
fn emulator_version_is_read() {
    use riotdroid::sdk::{emulator_version, MIN_EMULATOR};
    let dir = TempDir::new().unwrap();
    assert_eq!(emulator_version(dir.path()), None);
    std::fs::create_dir_all(dir.path().join("emulator")).unwrap();
    let props = dir.path().join("emulator").join("source.properties");
    std::fs::write(&props, "Pkg.Desc=Android Emulator\nPkg.Revision=37.3.10\n").unwrap();
    assert_eq!(emulator_version(dir.path()), Some((37, 3, 10)));
    assert_eq!(MIN_EMULATOR, (37, 3, 10));
    std::fs::write(&props, "Pkg.Revision=n'importe quoi\n").unwrap();
    assert_eq!(emulator_version(dir.path()), None);
}

#[test]
fn old_emulator_is_installed_again() {
    let installed = vec![
        "platform-tools".to_string(),
        "emulator".to_string(),
        SYSTEM_IMAGE.to_string(),
    ];
    assert!(packages_to_install(&installed, false).is_empty());
    assert_eq!(packages_to_install(&installed, true), ["emulator"]);
}
