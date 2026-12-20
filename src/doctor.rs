//! Diagnostic de la machine (`riotdroid doctor`) : virtualisation, Java, disque.

use crate::config::Config;
use crate::runner::{CommandRunner, Output};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

pub const PS_FIRMWARE: &str = "(Get-CimInstance Win32_Processor).VirtualizationFirmwareEnabled";
pub const PS_HYPERVISOR: &str = "(Get-CimInstance Win32_ComputerSystem).HypervisorPresent";

const MIN_JAVA: u32 = 17;
const MIN_FREE_BYTES: u64 = 15 * 1024 * 1024 * 1024;

const FIX_SVM: &str = "Active « SVM Mode » dans le BIOS de ta carte MSI (touche Suppr au démarrage → OC → Advanced CPU Configuration → SVM Mode : Enabled), puis redémarre.";
const FIX_HYPERVISOR: &str = "Lance en administrateur : `dism /online /enable-feature /featurename:HypervisorPlatform /all` puis redémarre.";
const FIX_JAVA: &str =
    "Installe Java 17 ou plus récent et ajoute-le au PATH (ou définis JAVA_HOME).";
const FIX_DISK: &str = "Libère au moins 15 Go sur le disque qui contient le SDK, ou change `sdk_dir` dans config.toml.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    Ok(String),
    Fail { what: String, fix: String },
}

fn fail(what: &str, fix: &str) -> Check {
    Check::Fail {
        what: what.to_string(),
        fix: fix.to_string(),
    }
}

fn parse_bool(stdout: &str) -> Option<bool> {
    match stdout.trim().to_ascii_lowercase().as_str() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// Sortie de `(Get-CimInstance Win32_Processor).VirtualizationFirmwareEnabled`.
pub fn parse_virtualization_firmware(stdout: &str) -> Option<bool> {
    parse_bool(stdout)
}

/// Sortie de `(Get-CimInstance Win32_ComputerSystem).HypervisorPresent`.
pub fn parse_hypervisor_present(stdout: &str) -> Option<bool> {
    parse_bool(stdout)
}

/// Lit la version majeure dans la sortie de `java -version`
/// (`"1.8.0_421"` → 8, `"21.0.5"` → 21).
pub fn parse_java_major(version_output: &str) -> Option<u32> {
    let start = version_output.find("version \"")? + "version \"".len();
    let rest = &version_output[start..];
    let version = &rest[..rest.find('"')?];
    let mut parts = version.split(['.', '_', '-', '+']);
    let first: u32 = parts.next()?.parse().ok()?;
    if first == 1 {
        parts.next()?.parse().ok()
    } else {
        Some(first)
    }
}

/// Octets libres lus dans la sortie de `(Get-PSDrive <lettre>).Free`.
pub fn parse_free_bytes(stdout: &str) -> Option<u64> {
    stdout.trim().parse().ok()
}

fn powershell(r: &dyn CommandRunner, script: &str) -> Option<Output> {
    let args: [&OsStr; 3] = [
        OsStr::new("-NoProfile"),
        OsStr::new("-Command"),
        OsStr::new(script),
    ];
    r.run(Path::new("powershell"), &args, &[])
        .ok()
        .filter(|o| o.status == 0)
}

fn ps_bool(r: &dyn CommandRunner, script: &str) -> Option<bool> {
    powershell(r, script).and_then(|o| parse_bool(&o.stdout))
}

fn java_output(r: &dyn CommandRunner, program: &Path) -> Option<String> {
    let out = r.run(program, &[OsStr::new("-version")], &[]).ok()?;
    Some(format!("{}\n{}", out.stderr, out.stdout))
}

fn check_java(r: &dyn CommandRunner, java_home: Option<&Path>) -> Check {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(home) = java_home {
        candidates.push(home.join("bin").join("java.exe"));
    }
    candidates.push(PathBuf::from("java"));
    let major = candidates
        .iter()
        .filter_map(|p| java_output(r, p))
        .find_map(|text| parse_java_major(&text));
    match major {
        Some(v) if v >= MIN_JAVA => Check::Ok(format!("Java {v} détecté.")),
        Some(v) => fail(
            &format!("Java {v} est trop ancien (Java {MIN_JAVA} minimum requis)."),
            FIX_JAVA,
        ),
        None => fail("Java est introuvable ou illisible.", FIX_JAVA),
    }
}

/// Lettre de lecteur de `sdk_dir` (`D:\…` → `D`) ; `C` à défaut de lettre.
fn drive_letter(sdk_dir: &Path) -> char {
    let s = sdk_dir.to_string_lossy();
    let mut chars = s.chars();
    match (chars.next(), chars.next()) {
        (Some(l), Some(':')) if l.is_ascii_alphabetic() => l.to_ascii_uppercase(),
        _ => 'C',
    }
}

fn check_disk(r: &dyn CommandRunner, cfg: &Config) -> Check {
    let letter = drive_letter(&cfg.sdk_dir);
    let script = format!("(Get-PSDrive {letter}).Free");
    match powershell(r, &script).and_then(|o| parse_free_bytes(&o.stdout)) {
        Some(b) if b >= MIN_FREE_BYTES => Check::Ok(format!(
            "{} Go libres sur {letter}:.",
            b / (1024 * 1024 * 1024)
        )),
        Some(b) => fail(
            &format!(
                "Seulement {} Go libres sur {letter}: (15 Go requis).",
                b / (1024 * 1024 * 1024)
            ),
            FIX_DISK,
        ),
        None => fail(
            &format!("Impossible de lire l'espace libre du disque {letter}:."),
            FIX_DISK,
        ),
    }
}

/// Comme `run_doctor`, avec `JAVA_HOME` fourni (testable sans toucher l'environnement).
pub fn run_doctor_with(
    r: &dyn CommandRunner,
    cfg: &Config,
    java_home: Option<PathBuf>,
) -> Vec<Check> {
    let firmware = ps_bool(r, PS_FIRMWARE);
    let hypervisor = ps_bool(r, PS_HYPERVISOR);
    let mut checks = Vec::new();

    // Un hyperviseur déjà actif met VirtualizationFirmwareEnabled à False
    // même quand SVM est activé : il compte comme OK.
    checks.push(if firmware == Some(true) || hypervisor == Some(true) {
        Check::Ok("Virtualisation (SVM) activée.".to_string())
    } else {
        fail(
            "La virtualisation (SVM) est désactivée ou illisible.",
            FIX_SVM,
        )
    });
    checks.push(if hypervisor == Some(true) {
        Check::Ok("Hyperviseur Windows actif.".to_string())
    } else {
        fail("L'hyperviseur Windows n'est pas actif.", FIX_HYPERVISOR)
    });
    checks.push(check_java(r, java_home.as_deref()));
    checks.push(check_disk(r, cfg));
    checks
}

pub fn run_doctor(r: &dyn CommandRunner, cfg: &Config) -> Vec<Check> {
    let java_home = std::env::var_os("JAVA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    run_doctor_with(r, cfg, java_home)
}
