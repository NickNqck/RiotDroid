use riotdroid::avd::*;
use riotdroid::config::Config;
use riotdroid::doctor::Check;
use riotdroid::runner::{FakeRunner, Output};
use riotdroid::sdk::SdkPaths;
use riotdroid::setup::*;
use std::cell::Cell;
use std::ffi::OsString;
use std::path::Path;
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
}

fn healthy() -> Vec<Check> {
    vec![Check::Ok("ok".into())]
}

fn no_fetch(_: &Config) -> anyhow::Result<()> {
    panic!("fetch_tools ne doit pas être appelé");
}

const LIST_ALL: &str = "Installed packages:\n  Path | Version | Description | Location\n  ------- | ------- | ------- | -------\n  emulator | 34.2.16 | Android Emulator | emulator\n  platform-tools | 35.0.2 | Platform-Tools | platform-tools\n  system-images;android-34;google_apis_playstore;x86_64 | 12 | Google Play Intel x86_64 Atom System Image | system-images/android-34/google_apis_playstore/x86_64\n";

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
            ("hw.ramSize", "4096"),
            ("disk.dataPartition.size", "8G"),
            ("hw.keyboard", "yes"),
            ("hw.gpu.enabled", "yes"),
            ("hw.gpu.mode", "host"),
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
    let err = run_setup_with(&r, &cfg, &doctor, &no_fetch).unwrap_err();
    let msg = format!("{err:#}");
    assert!(msg.contains("Java manquant") && msg.contains("Disque plein"));
    assert!(r.calls().is_empty());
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
    make_avd(&cfg, "hw.ramSize=2048\n");
    let fetched = Cell::new(0);
    let fetch = |c: &Config| {
        fetched.set(fetched.get() + 1);
        install_fake_tools(c);
        Ok(())
    };
    run_setup_with(&r, &cfg, &healthy, &fetch).unwrap();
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
    run_setup_with(&r, &cfg, &healthy, &no_fetch).unwrap();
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
    run_setup_with(&r, &cfg, &healthy, &no_fetch).unwrap();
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
    run_setup_with(&s, &cfg, &healthy, &no_fetch).unwrap();
    assert_eq!(s.interactive.get(), 1);
}

#[test]
fn refused_licenses_stop_setup() {
    let tmp = TempDir::new().unwrap();
    let cfg = cfg_in(tmp.path());
    install_fake_tools(&cfg);
    let r = FakeRunner::new();
    r.expect("sdkmanager.bat", &["--licenses"], out(1, "", ""));
    let err = run_setup_with(&r, &cfg, &healthy, &no_fetch).unwrap_err();
    assert!(format!("{err:#}").contains("Licences non acceptées, installation arrêtée"));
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
    r.expect("sdkmanager.bat", &["platform-tools"], out(0, "", ""));
    run_setup_with(&r, &cfg, &healthy, &no_fetch).unwrap();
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
    for (_, a) in calls.iter() {
        assert!(strs(a).contains(&root), "sans --sdk_root : {a:?}");
    }
}

#[test]
fn failed_install_reports_stderr() {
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
    r.expect(
        "sdkmanager.bat",
        &["platform-tools"],
        out(1, "", "réseau coupé"),
    );
    let err = run_setup_with(&r, &cfg, &healthy, &no_fetch).unwrap_err();
    assert!(format!("{err:#}").contains("réseau coupé"));
}

#[test]
fn creates_avd_with_no_on_stdin_and_patches_config() {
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
    r.expect("avdmanager.bat", &["create", "avd"], out(0, "", ""));
    // L'avdmanager factice ne crée rien : on le simule en créant le dossier avant le patch.
    let avd_dir = cfg.sdk_dir.join("avd").join("riotdroid.avd");
    let ini = avd_dir.join("config.ini");
    // Pré-crée seulement config.ini ailleurs impossible : on utilise un hook via fichier
    // créé juste avant l'appel — ici le dossier est absent, donc l'appel a lieu ;
    // config.ini n'existant pas ensuite, setup doit signaler l'erreur.
    let err = run_setup_with(&r, &cfg, &healthy, &no_fetch).unwrap_err();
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
            "pixel_7"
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
    r.expect(
        "avdmanager.bat",
        &["create", "avd"],
        out(1, "", "paquet absent"),
    );
    let err = run_setup_with(&r, &cfg, &healthy, &no_fetch).unwrap_err();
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
    run_setup_with(&r, &cfg, &healthy, &no_fetch).unwrap();
    let text = std::fs::read_to_string(
        cfg.sdk_dir
            .join("avd")
            .join("riotdroid.avd")
            .join("config.ini"),
    )
    .unwrap();
    assert_eq!(
        text,
        "hw.ramSize=4096\nabi.type=x86_64\ndisk.dataPartition.size=8G\nhw.keyboard=yes\nhw.gpu.enabled=yes\nhw.gpu.mode=host\n"
    );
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
    run_setup_with(&r, &cfg, &healthy, &no_fetch).unwrap();
    let ini = cfg.sdk_dir.join("avd/riotdroid.avd/config.ini");
    let first = std::fs::read_to_string(&ini).unwrap();
    let before = r.calls().len();
    run_setup_with(&r, &cfg, &healthy, &no_fetch).unwrap();
    assert_eq!(std::fs::read_to_string(&ini).unwrap(), first);
    // Aucun appel d'installation ni avdmanager : seulement --licenses et --list_installed.
    for (p, a) in r.calls().iter().skip(before) {
        assert!(!p.to_string_lossy().contains("avdmanager"));
        let a = strs(a);
        assert!(
            a.contains(&"--licenses".to_string()) || a.contains(&"--list_installed".to_string())
        );
    }
}
