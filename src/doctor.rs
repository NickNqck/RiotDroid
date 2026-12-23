//! Diagnostic de la machine (`riotdroid doctor`) : virtualisation, Java, disque.

use crate::camera_install::{self, InstallState};
use crate::config::Config;
use crate::java;
use crate::runner::{CommandRunner, Output};
use crate::sdk::SdkPaths;
use crate::setup::{env_refs, sdk_env, SYSTEM_IMAGE};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

pub const PS_FIRMWARE: &str = "(Get-CimInstance Win32_Processor).VirtualizationFirmwareEnabled";
pub const PS_HYPERVISOR: &str = "(Get-CimInstance Win32_ComputerSystem).HypervisorPresent";

const MIN_JAVA: u32 = 17;
/// Place libre demandée (Go) avant le téléchargement d'Android.
const MIN_FREE_GIB: u64 = 15;
/// Image système déjà là (reprise après un redémarrage, par exemple) : il reste
/// l'appareil virtuel et ses données (partition de 8 Go, remplie peu à peu).
const MIN_FREE_GIB_WITH_IMAGE: u64 = 8;

const FIX_SVM: &str = "Active la virtualisation dans le BIOS de ton PC (« SVM Mode » sur AMD, « Intel VT-x » sur Intel), puis redémarre.";
pub const FIX_HYPERVISOR: &str = "Lance en administrateur : `dism /online /enable-feature /featurename:HypervisorPlatform /all` puis redémarre.";
const FIX_JAVA: &str =
    "Lance `riotdroid setup` : il télécharge le Java qu'il faut, sans toucher à celui du PC.";
const FIX_CAMERA: &str = "riotdroid camera installer";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    Ok(String),
    Fail {
        what: String,
        fix: String,
    },
    /// Avertissement : n'arrête ni `setup` ni ne change le code de sortie.
    Warn {
        what: String,
        fix: String,
    },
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

/// Valeur de `java.home` dans la sortie de `java -XshowSettings:properties -version`.
pub fn parse_java_home_property(output: &str) -> Option<PathBuf> {
    output.lines().find_map(|l| {
        let (key, value) = l.split_once('=')?;
        (key.trim() == "java.home" && !value.trim().is_empty()).then(|| PathBuf::from(value.trim()))
    })
}

/// Résultat de `emulator -accel-check` : vrai si le code est 0 et que la sortie
/// contient « usable » (sans tenir compte de la casse).
pub fn parse_accel_check(status: i32, out: &str) -> bool {
    status == 0 && out.to_ascii_lowercase().contains("usable")
}

/// Lance `emulator -accel-check` (environnement du SDK) : vrai si l'accélération
/// (WHPX) est utilisable.
pub fn accel_usable(r: &dyn CommandRunner, cfg: &Config) -> bool {
    let paths = SdkPaths::new(&cfg.sdk_dir);
    let env_owned = sdk_env(cfg);
    let env = env_refs(&env_owned);
    match r.run(&paths.emulator, &[OsStr::new("-accel-check")], &env) {
        Ok(o) => parse_accel_check(o.status, &format!("{}\n{}", o.stdout, o.stderr)),
        Err(_) => false,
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

pub(crate) fn ps_bool(r: &dyn CommandRunner, script: &str) -> Option<bool> {
    powershell(r, script).and_then(|o| parse_bool(&o.stdout))
}

fn java_output(r: &dyn CommandRunner, program: &Path) -> Option<String> {
    let args = [
        OsStr::new("-XshowSettings:properties"),
        OsStr::new("-version"),
    ];
    let out = r.run(program, &args, &[]).ok()?;
    Some(format!("{}\n{}", out.stderr, out.stdout))
}

/// Java validé (version ≥ 17) : version, `java.exe` et dossier du JDK.
struct ValidJava {
    major: u32,
    exe: PathBuf,
    home: Option<PathBuf>,
}

/// Cherche un Java ≥ 17 : d'abord `JAVA_HOME\bin\java.exe`, puis `java` du PATH,
/// puis le Java de RiotDroid (`private`).
/// En cas d'échec, rend la version du premier Java lisible (trop ancien) s'il y en a un.
fn find_valid_java(
    r: &dyn CommandRunner,
    java_home: Option<&Path>,
    private: &Path,
) -> Result<ValidJava, Option<u32>> {
    let mut candidates: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
    if let Some(home) = java_home {
        candidates.push((home.join("bin").join("java.exe"), Some(home.to_path_buf())));
    }
    candidates.push((PathBuf::from("java"), None));
    candidates.push((
        private.join("bin").join("java.exe"),
        Some(private.to_path_buf()),
    ));
    let mut too_old = None;
    for (exe, home) in candidates {
        let Some(text) = java_output(r, &exe) else {
            continue;
        };
        let Some(major) = parse_java_major(&text) else {
            continue;
        };
        if major < MIN_JAVA {
            too_old = too_old.or(Some(major));
            continue;
        }
        // Java du PATH : son dossier vient de la propriété `java.home`.
        let home = home.or_else(|| parse_java_home_property(&text));
        let exe = match &home {
            Some(h) if exe == Path::new("java") => h.join("bin").join("java.exe"),
            _ => exe,
        };
        return Ok(ValidJava { major, exe, home });
    }
    Err(too_old)
}

/// Dossier du JDK (≥ 17) validé par le diagnostic : parent du dossier `bin` de
/// son `java.exe`. Sert de `JAVA_HOME` aux outils du SDK.
pub fn find_java_home(
    r: &dyn CommandRunner,
    java_home_env: Option<PathBuf>,
    private: &Path,
) -> Option<PathBuf> {
    let java = find_valid_java(r, java_home_env.as_deref(), private).ok()?;
    java.exe
        .parent()
        .filter(|bin| bin.file_name() == Some(OsStr::new("bin")))
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .or(java.home)
}

/// Vérifie Java et rend le `java.exe` validé (version ≥ 17).
fn check_java(
    r: &dyn CommandRunner,
    java_home: Option<&Path>,
    private: &Path,
) -> (Check, Option<PathBuf>) {
    match find_valid_java(r, java_home, private) {
        Ok(java) => (
            Check::Ok(format!("Java {} détecté.", java.major)),
            Some(java.exe),
        ),
        Err(Some(v)) => (
            fail(
                &format!("Java {v} est trop ancien (Java {MIN_JAVA} minimum requis)."),
                FIX_JAVA,
            ),
            None,
        ),
        Err(None) => (fail("Java est introuvable ou illisible.", FIX_JAVA), None),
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

/// Vrai si `sdkmanager` a fini d'installer l'image système (il écrit alors son
/// `package.xml`).
fn image_installed(cfg: &Config) -> bool {
    let mut dir = cfg.sdk_dir.clone();
    dir.extend(SYSTEM_IMAGE.split(';'));
    dir.join("package.xml").is_file()
}

fn check_disk(r: &dyn CommandRunner, cfg: &Config) -> Check {
    let min = if image_installed(cfg) {
        MIN_FREE_GIB_WITH_IMAGE
    } else {
        MIN_FREE_GIB
    };
    let fix = format!(
        "Libère au moins {min} Go sur le disque qui contient le SDK, ou change `sdk_dir` dans config.toml."
    );
    let letter = drive_letter(&cfg.sdk_dir);
    let script = format!("(Get-PSDrive {letter}).Free");
    match powershell(r, &script).and_then(|o| parse_free_bytes(&o.stdout)) {
        Some(b) if b >= min * 1024 * 1024 * 1024 => Check::Ok(format!(
            "{} Go libres sur {letter}:.",
            b / (1024 * 1024 * 1024)
        )),
        Some(b) => fail(
            &format!(
                "Seulement {} Go libres sur {letter}: ({min} Go requis).",
                b / (1024 * 1024 * 1024)
            ),
            &fix,
        ),
        None => fail(
            &format!("Impossible de lire l'espace libre du disque {letter}:."),
            &fix,
        ),
    }
}

/// La caméra est facultative : un avertissement au plus.
fn check_camera(state: InstallState) -> Check {
    let what = match state {
        InstallState::Ready => return Check::Ok("Caméra RiotDroid installée.".to_string()),
        InstallState::Missing => "La caméra RiotDroid n'est pas installée.",
        InstallState::Outdated => "La caméra RiotDroid n'est pas à jour.",
    };
    Check::Warn {
        what: what.to_string(),
        fix: FIX_CAMERA.to_string(),
    }
}

/// Comme `run_doctor`, avec `JAVA_HOME` et l'état de la caméra fournis (testable
/// sans toucher la machine). `camera` vaut `None` hors de Windows.
pub fn run_doctor_with(
    r: &dyn CommandRunner,
    cfg: &Config,
    java_home: Option<PathBuf>,
    camera: Option<InstallState>,
) -> Vec<Check> {
    let firmware = ps_bool(r, PS_FIRMWARE);
    let hypervisor = ps_bool(r, PS_HYPERVISOR);
    let mut checks = Vec::new();
    for key in &cfg.unknown_keys {
        checks.push(Check::Warn {
            what: crate::config::unknown_key_text(key),
            fix: "Corrige ou supprime cette ligne.".to_string(),
        });
    }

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
    // Émulateur installé : il dit lui-même si l'accélération (WHPX) est utilisable.
    // Sinon, l'indice HypervisorPresent sert en attendant l'installation.
    checks.push(if SdkPaths::new(&cfg.sdk_dir).emulator.is_file() {
        if accel_usable(r, cfg) {
            Check::Ok("Accélération de l'émulateur (WHPX) utilisable.".to_string())
        } else {
            fail(
                "L'émulateur ne peut pas utiliser l'accélération (WHPX).",
                FIX_HYPERVISOR,
            )
        }
    } else if hypervisor == Some(true) {
        Check::Ok(
            "Hyperviseur Windows actif (provisoire, vérifié après l'installation).".to_string(),
        )
    } else {
        fail("L'hyperviseur Windows n'est pas actif.", FIX_HYPERVISOR)
    });
    checks.push(check_java(r, java_home.as_deref(), &java::private_home(cfg)).0);
    checks.push(check_disk(r, cfg));
    if let Some(state) = camera.filter(|_| cfg.camera) {
        checks.push(check_camera(state));
    }
    checks
}

pub fn run_doctor(r: &dyn CommandRunner, cfg: &Config) -> Vec<Check> {
    let java_home = std::env::var_os("JAVA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let camera = camera_install::install_dir().map(|dir| camera_install::state(&dir));
    run_doctor_with(r, cfg, java_home, camera)
}
