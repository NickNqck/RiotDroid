use riotdroid::camera_install::InstallState;
use riotdroid::config::Config;
use riotdroid::doctor::*;
use riotdroid::runner::{FakeRunner, Output};
use std::path::PathBuf;

fn ok(stdout: &str) -> Output {
    Output {
        status: 0,
        stdout: stdout.to_string(),
        stderr: String::new(),
    }
}

fn cfg() -> Config {
    Config {
        sdk_dir: PathBuf::from(r"D:\RiotDroid\sdk"),
        ..Config::default()
    }
}

/// Dossier du Java de RiotDroid, où il n'y a rien.
fn no_private() -> &'static std::path::Path {
    std::path::Path::new("/pas/de/java")
}

const GIB: u64 = 1024 * 1024 * 1024;

/// Programme un environnement sain, puis chaque test écrase ce qu'il veut
/// (la première attente correspondante gagne : on programme donc d'abord les écarts).
fn healthy(r: &FakeRunner, firmware: &str, hypervisor: &str, java_stderr: Option<&str>, free: u64) {
    r.expect("powershell", &[PS_FIRMWARE], ok(firmware));
    r.expect("powershell", &[PS_HYPERVISOR], ok(hypervisor));
    r.expect(
        "powershell",
        &["(Get-PSDrive D).Free"],
        ok(&format!("{free}\r\n")),
    );
    if let Some(e) = java_stderr {
        r.expect(
            "java",
            &["-version"],
            Output {
                status: 0,
                stdout: String::new(),
                stderr: e.to_string(),
            },
        );
    }
}

fn fails(checks: &[Check]) -> Vec<(&str, &str)> {
    checks
        .iter()
        .filter_map(|c| match c {
            Check::Fail { what, fix } => Some((what.as_str(), fix.as_str())),
            Check::Ok(_) | Check::Warn { .. } => None,
        })
        .collect()
}

#[test]
fn java_versions() {
    assert_eq!(
        parse_java_major("openjdk version \"21.0.5\" 2024-10-15"),
        Some(21)
    );
    assert_eq!(parse_java_major("java version \"1.8.0_421\""), Some(8));
    assert_eq!(parse_java_major("'java' n'est pas reconnu"), None);
}

#[test]
fn virtualization_parsing() {
    assert_eq!(parse_virtualization_firmware("True\r\n"), Some(true));
    assert_eq!(parse_virtualization_firmware("False\r\n"), Some(false));
    assert_eq!(parse_virtualization_firmware(""), None);
}

#[test]
fn hypervisor_parsing() {
    assert_eq!(parse_hypervisor_present("True\r\n"), Some(true));
    assert_eq!(parse_hypervisor_present("False"), Some(false));
    assert_eq!(parse_hypervisor_present("blah"), None);
}

#[test]
fn free_bytes_parsing() {
    assert_eq!(parse_free_bytes("53687091200\r\n"), Some(53687091200));
    assert_eq!(parse_free_bytes("  42 "), Some(42));
    assert_eq!(parse_free_bytes(""), None);
    assert_eq!(parse_free_bytes("Get-PSDrive : erreur"), None);
}

#[test]
fn all_good_gives_no_fail() {
    let r = FakeRunner::new();
    healthy(
        &r,
        "True",
        "True",
        Some("openjdk version \"21.0.5\""),
        50 * GIB,
    );
    let checks = run_doctor_with(&r, &cfg(), None, None);
    assert!(fails(&checks).is_empty(), "{checks:?}");
}

#[test]
fn svm_off_gives_bios_fix() {
    let r = FakeRunner::new();
    healthy(
        &r,
        "False",
        "False",
        Some("openjdk version \"21.0.5\""),
        50 * GIB,
    );
    let checks = run_doctor_with(&r, &cfg(), None, None);
    let f = fails(&checks);
    assert!(
        f.iter()
            .any(|(_, fix)| fix.contains("SVM Mode") && fix.contains("Intel VT-x")),
        "{checks:?}"
    );
}

#[test]
fn hypervisor_running_counts_as_virtualization_ok() {
    let r = FakeRunner::new();
    healthy(
        &r,
        "False",
        "True",
        Some("openjdk version \"21.0.5\""),
        50 * GIB,
    );
    let checks = run_doctor_with(&r, &cfg(), None, None);
    assert!(fails(&checks).is_empty(), "{checks:?}");
}

#[test]
fn svm_on_but_no_windows_hypervisor_gives_dism_fix() {
    let r = FakeRunner::new();
    healthy(
        &r,
        "True",
        "False",
        Some("openjdk version \"21.0.5\""),
        50 * GIB,
    );
    let checks = run_doctor_with(&r, &cfg(), None, None);
    let f = fails(&checks);
    assert_eq!(f.len(), 1, "{checks:?}");
    assert!(f[0].1.contains("HypervisorPlatform"));
}

#[test]
fn java_8_only_fails() {
    let r = FakeRunner::new();
    healthy(
        &r,
        "True",
        "True",
        Some("java version \"1.8.0_421\""),
        50 * GIB,
    );
    let checks = run_doctor_with(&r, &cfg(), None, None);
    let f = fails(&checks);
    assert_eq!(f.len(), 1, "{checks:?}");
    assert!(f[0].1.contains("riotdroid setup"), "{checks:?}");
}

#[test]
fn java_missing_does_not_panic() {
    let r = FakeRunner::new(); // java non programmé → Err
    healthy(&r, "True", "True", None, 50 * GIB);
    let checks = run_doctor_with(&r, &cfg(), None, None);
    let f = fails(&checks);
    assert_eq!(f.len(), 1, "{checks:?}");
    assert!(f[0].1.contains("riotdroid setup"), "{checks:?}");
}

#[test]
fn java_home_is_tried_first_then_path() {
    let r = FakeRunner::new();
    healthy(
        &r,
        "True",
        "True",
        Some("openjdk version \"17.0.2\""),
        50 * GIB,
    );
    let checks = run_doctor_with(&r, &cfg(), Some(PathBuf::from("/opt/jdk")), None);
    assert!(fails(&checks).is_empty(), "{checks:?}");
    let first_java = r
        .calls()
        .into_iter()
        .find(|(p, _)| p.to_string_lossy().contains("java"))
        .unwrap();
    assert!(first_java.0.starts_with("/opt/jdk"));
}

#[test]
fn low_disk_fails_with_disk_fix() {
    let r = FakeRunner::new();
    healthy(
        &r,
        "True",
        "True",
        Some("openjdk version \"21.0.5\""),
        14 * GIB,
    );
    let checks = run_doctor_with(&r, &cfg(), None, None);
    let f = fails(&checks);
    assert_eq!(f.len(), 1, "{checks:?}");
    assert!(f[0].1.contains("Libère au moins 15 Go"));
}

#[test]
fn exactly_15_gib_is_enough() {
    let r = FakeRunner::new();
    healthy(
        &r,
        "True",
        "True",
        Some("openjdk version \"21.0.5\""),
        15 * GIB,
    );
    assert!(fails(&run_doctor_with(&r, &cfg(), None, None)).is_empty());
}

#[test]
fn disk_powershell_failure_gives_disk_fail() {
    let r = FakeRunner::new();
    r.expect("powershell", &[PS_FIRMWARE], ok("True"));
    r.expect("powershell", &[PS_HYPERVISOR], ok("True"));
    r.expect(
        "java",
        &["-version"],
        Output {
            status: 0,
            stdout: String::new(),
            stderr: "openjdk version \"21.0.5\"".into(),
        },
    );
    let checks = run_doctor_with(&r, &cfg(), None, None);
    let f = fails(&checks);
    assert_eq!(f.len(), 1, "{checks:?}");
    assert!(f[0].1.contains("Libère au moins 15 Go"));
}

#[test]
fn powershell_args_are_passed_one_by_one() {
    let r = FakeRunner::new();
    healthy(
        &r,
        "True",
        "True",
        Some("openjdk version \"21.0.5\""),
        50 * GIB,
    );
    run_doctor_with(&r, &cfg(), None, None);
    let calls = r.calls();
    let ps = calls
        .iter()
        .find(|(p, _)| p.ends_with("powershell"))
        .unwrap();
    assert_eq!(ps.1[0], "-NoProfile");
    assert_eq!(ps.1[1], "-Command");
    assert_eq!(ps.1.len(), 3);
}

#[test]
fn accel_check_parsing() {
    let whpx = "accel:\n0\nWHPX(10.0.22631) is installed and usable.\naccel\n";
    assert!(parse_accel_check(0, whpx));
    assert!(parse_accel_check(0, "HAXM is Installed and USABLE"));
    assert!(!parse_accel_check(1, whpx));
    assert!(!parse_accel_check(
        0,
        "accel:\n7\nWHPX is not installed or not enabled\naccel\n"
    ));
    assert!(!parse_accel_check(0, ""));
}

/// Configuration dont l'émulateur est installé (fichier vide) dans un dossier temporaire.
fn cfg_with_emulator(dir: &std::path::Path) -> Config {
    let c = Config {
        sdk_dir: dir.to_path_buf(),
        ..Config::default()
    };
    let emu = riotdroid::sdk::SdkPaths::new(&c.sdk_dir).emulator;
    std::fs::create_dir_all(emu.parent().unwrap()).unwrap();
    std::fs::write(&emu, "").unwrap();
    c
}

/// Environnement sain pour un `sdk_dir` sans lettre de lecteur (disque C).
fn healthy_c(r: &FakeRunner) {
    r.expect("powershell", &[PS_FIRMWARE], ok("True"));
    r.expect("powershell", &[PS_HYPERVISOR], ok("True"));
    r.expect(
        "powershell",
        &["(Get-PSDrive C).Free"],
        ok(&format!("{}\r\n", 50 * GIB)),
    );
    r.expect(
        "java",
        &["-version"],
        Output {
            status: 0,
            stdout: String::new(),
            stderr: "openjdk version \"21.0.5\"".into(),
        },
    );
}

#[test]
fn installed_emulator_runs_accel_check_ok() {
    let tmp = tempfile::TempDir::new().unwrap();
    let c = cfg_with_emulator(tmp.path());
    let r = FakeRunner::new();
    r.expect(
        "emulator.exe",
        &["-accel-check"],
        ok("accel:\n0\nWHPX(10.0.22631) is installed and usable.\naccel\n"),
    );
    healthy_c(&r);
    let checks = run_doctor_with(&r, &c, None, None);
    assert!(fails(&checks).is_empty(), "{checks:?}");
    assert!(r
        .calls()
        .iter()
        .any(|(p, a)| p.ends_with("emulator.exe") && a == &["-accel-check"]));
    assert!(
        !checks
            .iter()
            .any(|c| matches!(c, Check::Ok(t) if t.contains("provisoire"))),
        "{checks:?}"
    );
}

#[test]
fn installed_emulator_without_usable_accel_fails_with_dism_fix() {
    let tmp = tempfile::TempDir::new().unwrap();
    let c = cfg_with_emulator(tmp.path());
    let r = FakeRunner::new();
    r.expect(
        "emulator.exe",
        &["-accel-check"],
        Output {
            status: 1,
            stdout: "accel:\n7\nWHPX is not installed or not enabled\naccel\n".into(),
            stderr: String::new(),
        },
    );
    healthy_c(&r);
    let checks = run_doctor_with(&r, &c, None, None);
    let f = fails(&checks);
    assert_eq!(f.len(), 1, "{checks:?}");
    assert!(f[0].1.contains("HypervisorPlatform"));
}

#[test]
fn without_emulator_hypervisor_check_is_provisional() {
    let r = FakeRunner::new();
    healthy(
        &r,
        "True",
        "True",
        Some("openjdk version \"21.0.5\""),
        50 * GIB,
    );
    let checks = run_doctor_with(&r, &cfg(), None, None);
    assert!(
        checks.iter().any(|c| matches!(c, Check::Ok(t)
            if t.contains(" (provisoire, vérifié après l'installation)"))),
        "{checks:?}"
    );
    assert!(!r.calls().iter().any(|(p, _)| p.ends_with("emulator.exe")));
}

#[test]
fn java_home_property_parsing() {
    let text = "Property settings:\n    file.encoding = UTF-8\n    java.home = C:\\Program Files\\Java\\jdk-21\n    java.version = 21.0.5\n\nopenjdk version \"21.0.5\"";
    assert_eq!(
        parse_java_home_property(text),
        Some(PathBuf::from("C:\\Program Files\\Java\\jdk-21"))
    );
    assert_eq!(parse_java_home_property("openjdk version \"21\""), None);
}

fn java_out(stderr: &str) -> Output {
    Output {
        status: 0,
        stdout: String::new(),
        stderr: stderr.to_string(),
    }
}

#[test]
fn find_java_home_returns_validated_java_home_env() {
    let r = FakeRunner::new();
    r.expect(
        "java.exe",
        &["-version"],
        java_out("openjdk version \"21.0.5\""),
    );
    let home = find_java_home(&r, Some(PathBuf::from("/opt/jdk")), no_private());
    assert_eq!(home, Some(PathBuf::from("/opt/jdk")));
}

#[test]
fn find_java_home_skips_too_old_java_home_and_uses_path_jdk() {
    let r = FakeRunner::new();
    r.expect(
        "java.exe",
        &["-version"],
        java_out("java version \"1.8.0_421\""),
    );
    r.expect(
        "java",
        &["-version"],
        java_out(
            "Property settings:\n    java.home = /usr/lib/jvm/jdk-21\n\nopenjdk version \"21.0.5\"",
        ),
    );
    assert_eq!(
        find_java_home(&r, Some(PathBuf::from("/opt/jdk8")), no_private()),
        Some(PathBuf::from("/usr/lib/jvm/jdk-21"))
    );
    // Le diagnostic valide aussi ce Java 21, sans échec.
    healthy(&r, "True", "True", None, 50 * GIB);
    let checks = run_doctor_with(&r, &cfg(), Some(PathBuf::from("/opt/jdk8")), None);
    assert!(fails(&checks).is_empty(), "{checks:?}");
}

#[test]
fn find_java_home_none_when_only_old_java() {
    let r = FakeRunner::new();
    r.expect(
        "java",
        &["-version"],
        java_out(
            "Property settings:\n    java.home = /usr/lib/jvm/jdk8\n\njava version \"1.8.0_421\"",
        ),
    );
    assert_eq!(find_java_home(&r, None, no_private()), None);
}

#[test]
fn java_is_asked_for_its_properties() {
    let r = FakeRunner::new();
    r.expect(
        "java",
        &["-version"],
        java_out("openjdk version \"21.0.5\""),
    );
    find_java_home(&r, None, no_private());
    let (_, args) = &r.calls()[0];
    assert_eq!(args, &["-XshowSettings:properties", "-version"]);
}

#[test]
fn doctor_reports_missing_and_outdated_camera() {
    let camera_checks = |cfg: &Config, state: Option<InstallState>| -> Vec<Check> {
        let r = FakeRunner::new();
        healthy(
            &r,
            "True",
            "True",
            Some("openjdk version \"21.0.5\""),
            50 * GIB,
        );
        run_doctor_with(&r, cfg, None, state)
            .into_iter()
            .filter(|c| match c {
                Check::Ok(t) | Check::Fail { what: t, .. } | Check::Warn { what: t, .. } => {
                    t.to_lowercase().contains("caméra")
                }
            })
            .collect()
    };
    let warn = |what: &str| {
        vec![Check::Warn {
            what: what.to_string(),
            fix: "riotdroid camera installer".to_string(),
        }]
    };
    assert_eq!(
        camera_checks(&cfg(), Some(InstallState::Missing)),
        warn("La caméra RiotDroid n'est pas installée.")
    );
    assert_eq!(
        camera_checks(&cfg(), Some(InstallState::Outdated)),
        warn("La caméra RiotDroid n'est pas à jour.")
    );
    assert_eq!(
        camera_checks(&cfg(), Some(InstallState::Ready)),
        [Check::Ok("Caméra RiotDroid installée.".to_string())]
    );
    assert!(camera_checks(&cfg(), None).is_empty());
    let off = Config {
        camera: false,
        ..cfg()
    };
    assert!(camera_checks(&off, Some(InstallState::Missing)).is_empty());
}

#[test]
fn private_java_is_used_when_path_is_too_old() {
    let cfg = cfg();
    let private = riotdroid::java::private_home(&cfg);
    let private_exe = private.join("bin").join("java.exe");
    let java8 = "java version \"1.8.0_421\"";
    let java21 = "openjdk version \"21.0.5\"";

    // JAVA_HOME = Java 8, PATH = Java 8, privé = 21.
    let r = FakeRunner::new();
    r.expect(private_exe.to_str().unwrap(), &[], java_out(java21));
    healthy(&r, "True", "True", Some(java8), 50 * GIB);
    let jdk8 = Some(PathBuf::from("/opt/jdk8"));
    assert_eq!(
        find_java_home(&r, jdk8.clone(), &private),
        Some(private.clone())
    );
    let checks = run_doctor_with(&r, &cfg, jdk8.clone(), None);
    assert!(fails(&checks).is_empty(), "{checks:?}");

    // PATH = 21 : il passe avant le Java de RiotDroid.
    let r = FakeRunner::new();
    r.expect(private_exe.to_str().unwrap(), &[], java_out(java21));
    let jdk8_exe = PathBuf::from("/opt/jdk8").join("bin").join("java.exe");
    r.expect(jdk8_exe.to_str().unwrap(), &[], java_out(java8));
    r.expect(
        "java",
        &[],
        java_out("    java.home = /usr/lib/jvm/jdk-21\nopenjdk version \"21.0.5\""),
    );
    assert_eq!(
        find_java_home(&r, jdk8, &private),
        Some(PathBuf::from("/usr/lib/jvm/jdk-21"))
    );
}

/// Image système installée dans `sdk_dir` (marqueur de `sdkmanager`).
fn cfg_with_image(dir: &std::path::Path) -> Config {
    let c = Config {
        sdk_dir: dir.to_path_buf(),
        ..Config::default()
    };
    let image = dir.join("system-images/android-34/google_apis/x86_64");
    std::fs::create_dir_all(&image).unwrap();
    std::fs::write(image.join("package.xml"), "").unwrap();
    c
}

#[test]
fn less_disk_is_needed_once_the_system_image_is_installed() {
    let tmp = tempfile::TempDir::new().unwrap();
    let cfg = cfg_with_image(tmp.path());
    let disk = |free: u64| {
        let r = FakeRunner::new();
        r.expect(
            "powershell",
            &["(Get-PSDrive C).Free"],
            ok(&format!("{free}\r\n")),
        );
        healthy_c(&r);
        run_doctor_with(&r, &cfg, None, None)
    };
    let enough = disk(8 * GIB);
    assert!(fails(&enough).is_empty(), "{enough:?}");
    let short = disk(7 * GIB);
    assert_eq!(
        fails(&short),
        [(
            "Seulement 7 Go libres sur C: (8 Go requis).",
            "Libère au moins 8 Go sur le disque qui contient le SDK, ou change `sdk_dir` dans config.toml."
        )]
    );
}
