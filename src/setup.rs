//! `riotdroid setup` : outils du SDK, licences, paquets et appareil virtuel.

use crate::avd::{avd_dir, avd_home, patch_config_ini, AVD_OVERRIDES};
use crate::config::Config;
use crate::doctor::{run_doctor, Check};
use crate::download::download_verified;
use crate::runner::{CommandRunner, Output};
use crate::sdk::{extract_cmdline_tools, SdkPaths, CMDLINE_TOOLS_SHA256, CMDLINE_TOOLS_URL};
use anyhow::{anyhow, bail, Context};
use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::path::Path;

pub const SYSTEM_IMAGE: &str = "system-images;android-34;google_apis_playstore;x86_64";
const BASE_PACKAGES: [&str; 2] = ["platform-tools", "emulator"];

/// Variables d'environnement des outils du SDK (l'appareil reste dans le dossier RiotDroid).
pub fn sdk_env(cfg: &Config) -> Vec<(&'static str, OsString)> {
    vec![
        ("ANDROID_SDK_ROOT", cfg.sdk_dir.clone().into_os_string()),
        ("ANDROID_HOME", cfg.sdk_dir.clone().into_os_string()),
        ("ANDROID_AVD_HOME", avd_home(cfg).into_os_string()),
    ]
}

/// Première colonne de la section « Installed packages: » de `sdkmanager --list_installed`.
pub fn parse_installed_packages(sdkmanager_list: &str) -> Vec<String> {
    let mut in_section = false;
    let mut found = Vec::new();
    for line in sdkmanager_list.lines() {
        let t = line.trim();
        if t.starts_with("Installed packages") {
            in_section = true;
            continue;
        }
        if !in_section {
            continue;
        }
        if t.is_empty() || t.ends_with(':') {
            if !found.is_empty() || t.ends_with(':') {
                break;
            }
            continue;
        }
        let first = t.split('|').next().unwrap_or("").trim();
        if first.is_empty() || first == "Path" || first.starts_with("---") {
            continue;
        }
        found.push(first.to_string());
    }
    found
}

pub(crate) fn env_refs<'a>(env: &'a [(&'static str, OsString)]) -> Vec<(&'static str, &'a OsStr)> {
    env.iter().map(|(k, v)| (*k, v.as_os_str())).collect()
}

fn failure(what: &str, o: &Output) -> anyhow::Error {
    anyhow!(
        "{what} (code {}) : {}",
        o.status,
        if o.stderr.trim().is_empty() {
            o.stdout.trim()
        } else {
            o.stderr.trim()
        }
    )
}

/// Télécharge, vérifie et extrait les outils en ligne de commande du SDK.
pub fn fetch_tools_real(cfg: &Config) -> anyhow::Result<()> {
    let zip = cfg.sdk_dir.join("commandlinetools-win.zip");
    println!("Téléchargement des outils du SDK Android…");
    let mut progress = |done: u64, total: Option<u64>| {
        let mo = done / (1024 * 1024);
        match total {
            Some(t) if t > 0 => print!(
                "\rTéléchargement : {mo} Mo / {} Mo ({} %)   ",
                t / (1024 * 1024),
                done * 100 / t
            ),
            _ => print!("\rTéléchargement : {mo} Mo   "),
        }
        let _ = std::io::stdout().flush();
    };
    download_verified(CMDLINE_TOOLS_URL, &zip, CMDLINE_TOOLS_SHA256, &mut progress)?;
    println!();
    let extracted = extract_cmdline_tools(&zip, &cfg.sdk_dir);
    let _ = std::fs::remove_file(&zip);
    extracted.context("Extraction des outils du SDK impossible")
}

pub fn run_setup(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<()> {
    run_setup_with(r, cfg, &|| run_doctor(r, cfg), &fetch_tools_real)
}

pub fn run_setup_with(
    r: &dyn CommandRunner,
    cfg: &Config,
    doctor: &dyn Fn() -> Vec<Check>,
    fetch_tools: &dyn Fn(&Config) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let failures: Vec<String> = doctor()
        .into_iter()
        .filter_map(|c| match c {
            Check::Fail { what, .. } => Some(format!("  - {what}")),
            Check::Ok(_) => None,
        })
        .collect();
    if !failures.is_empty() {
        bail!(
            "Le diagnostic a échoué, installation arrêtée. Lance `riotdroid doctor` pour la marche à suivre :\n{}",
            failures.join("\n")
        );
    }

    let paths = SdkPaths::new(&cfg.sdk_dir);
    if !paths.sdkmanager.is_file() {
        fetch_tools(cfg)?;
        if !paths.sdkmanager.is_file() {
            bail!(
                "sdkmanager est introuvable après l'extraction : {}",
                paths.sdkmanager.display()
            );
        }
    }

    let env_owned = sdk_env(cfg);
    let env = env_refs(&env_owned);
    let sdk_root = OsString::from(format!("--sdk_root={}", cfg.sdk_dir.display()));

    println!("Licences Google : lis-les et réponds toi-même.");
    let code = r.run_interactive(
        &paths.sdkmanager,
        &[sdk_root.as_os_str(), OsStr::new("--licenses")],
        &env,
    )?;
    if code != 0 {
        bail!("Licences non acceptées, installation arrêtée");
    }

    let listed = r.run(
        &paths.sdkmanager,
        &[sdk_root.as_os_str(), OsStr::new("--list_installed")],
        &env,
    )?;
    if listed.status != 0 {
        return Err(failure(
            "Impossible de lister les paquets installés",
            &listed,
        ));
    }
    let installed = parse_installed_packages(&listed.stdout);
    let missing: Vec<&str> = BASE_PACKAGES
        .iter()
        .copied()
        .chain([SYSTEM_IMAGE])
        .filter(|p| !installed.iter().any(|i| i == p))
        .collect();
    if !missing.is_empty() {
        println!("Installation des paquets : {}", missing.join(", "));
        let mut args: Vec<&OsStr> = vec![sdk_root.as_os_str()];
        args.extend(missing.iter().map(|p| OsStr::new(*p)));
        let o = r.run(&paths.sdkmanager, &args, &env)?;
        if o.status != 0 {
            return Err(failure("L'installation des paquets a échoué", &o));
        }
    }

    let dir = avd_dir(cfg);
    if !dir.is_dir() {
        println!("Création de l'appareil virtuel « {} »…", cfg.avd_name);
        std::fs::create_dir_all(avd_home(cfg))
            .with_context(|| format!("Impossible de créer {}", avd_home(cfg).display()))?;
        let args: [&OsStr; 8] = [
            OsStr::new("create"),
            OsStr::new("avd"),
            OsStr::new("-n"),
            OsStr::new(&cfg.avd_name),
            OsStr::new("-k"),
            OsStr::new(SYSTEM_IMAGE),
            OsStr::new("-d"),
            OsStr::new("pixel_7"),
        ];
        let o = r.run_with_stdin(&paths.avdmanager, &args, &env, "no\n")?;
        if o.status != 0 {
            return Err(failure("La création de l'appareil virtuel a échoué", &o));
        }
    }
    patch_config(&dir.join("config.ini"))?;
    println!("Installation terminée.");
    Ok(())
}

fn patch_config(ini: &Path) -> anyhow::Result<()> {
    let original = std::fs::read_to_string(ini)
        .with_context(|| format!("Impossible de lire {}", ini.display()))?;
    let patched = patch_config_ini(&original, &AVD_OVERRIDES);
    if patched != original {
        std::fs::write(ini, patched)
            .with_context(|| format!("Impossible d'écrire {}", ini.display()))?;
    }
    Ok(())
}
