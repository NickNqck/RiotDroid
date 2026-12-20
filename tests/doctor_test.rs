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
            Check::Ok(_) => None,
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
    let checks = run_doctor_with(&r, &cfg(), None);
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
    let checks = run_doctor_with(&r, &cfg(), None);
    let f = fails(&checks);
    assert!(
        f.iter().any(|(_, fix)| fix.contains("SVM Mode")),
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
    let checks = run_doctor_with(&r, &cfg(), None);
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
    let checks = run_doctor_with(&r, &cfg(), None);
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
    let checks = run_doctor_with(&r, &cfg(), None);
    let f = fails(&checks);
    assert_eq!(f.len(), 1, "{checks:?}");
    assert!(f[0].1.contains("Java 17"));
}

#[test]
fn java_missing_does_not_panic() {
    let r = FakeRunner::new(); // java non programmé → Err
    healthy(&r, "True", "True", None, 50 * GIB);
    let checks = run_doctor_with(&r, &cfg(), None);
    let f = fails(&checks);
    assert_eq!(f.len(), 1, "{checks:?}");
    assert!(f[0].1.contains("Java 17"));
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
    let checks = run_doctor_with(&r, &cfg(), Some(PathBuf::from("/opt/jdk")));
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
    let checks = run_doctor_with(&r, &cfg(), None);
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
    assert!(fails(&run_doctor_with(&r, &cfg(), None)).is_empty());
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
    let checks = run_doctor_with(&r, &cfg(), None);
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
    run_doctor_with(&r, &cfg(), None);
    let calls = r.calls();
    let ps = calls
        .iter()
        .find(|(p, _)| p.ends_with("powershell"))
        .unwrap();
    assert_eq!(ps.1[0], "-NoProfile");
    assert_eq!(ps.1[1], "-Command");
    assert_eq!(ps.1.len(), 3);
}
