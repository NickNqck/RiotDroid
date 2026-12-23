//! Installation de Riot Mobile depuis un fichier fourni par l'utilisateur :
//! .apk simple, ou paquet .xapk / .apkm / .apks (zip contenant plusieurs .apk).

use crate::app;
use crate::config::Config;
use crate::emulator::{adb, serial};
use crate::flow;
use crate::runner::CommandRunner;
use crate::sdk::SdkPaths;
use anyhow::{anyhow, bail, Context};
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::path::{Path, PathBuf};

const NO_APK: &str =
    "Ce fichier ne contient aucun .apk lisible (fichier chiffré ?) : utilise un .apk ou un .xapk.";

fn has_ext(name: &str, ext: &str) -> bool {
    name.to_ascii_lowercase().ends_with(ext)
}

/// Fichiers .apk à installer. Un .apk simple (zip avec `AndroidManifest.xml`
/// à la racine) est rendu tel quel ; sinon chaque entrée `.apk` du paquet,
/// dossiers compris, est extraite dans `dest` sous son seul nom de fichier.
/// Les autres entrées sont ignorées (avertissement pour les `.obb`).
pub fn apk_parts(file: &Path, dest: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let f = File::open(file).with_context(|| format!("Impossible de lire {}", file.display()))?;
    let mut archive = zip::ZipArchive::new(f).map_err(|_| anyhow!("{NO_APK}"))?;
    if archive.index_for_name("AndroidManifest.xml").is_some() {
        return Ok(vec![file.to_path_buf()]);
    }
    let mut parts = Vec::new();
    // Noms déjà extraits, en minuscules (Windows ne distingue pas la casse).
    let mut seen = HashSet::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|_| anyhow!("{NO_APK}"))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_string();
        if has_ext(&name, ".obb") {
            eprintln!("⚠ Fichier de données ignoré (non installé) : {name}");
            continue;
        }
        if !has_ext(&name, ".apk") {
            continue;
        }
        // Seul le nom de fichier d'un chemin sûr est gardé : aucune entrée
        // (`../`, lecteur `C:`, racine) ne sort de `dest`.
        let Some(base) = entry
            .enclosed_name()
            .and_then(|p| p.file_name().map(|f| f.to_os_string()))
        else {
            continue;
        };
        if !seen.insert(base.to_string_lossy().to_lowercase()) {
            bail!(
                "Ce paquet contient deux fichiers {} : impossible de savoir lequel installer.",
                base.to_string_lossy()
            );
        }
        let out = dest.join(base);
        let mut target =
            File::create(&out).with_context(|| format!("Impossible de créer {}", out.display()))?;
        std::io::copy(&mut entry, &mut target).map_err(|_| anyhow!("{NO_APK}"))?;
        parts.push(out);
    }
    if parts.is_empty() {
        bail!("{NO_APK}");
    }
    Ok(parts)
}

/// Refuse l'installation tant que le SDK ou l'appareil virtuel n'est pas prêt
/// (`riotdroid setup` d'abord).
pub fn ensure_ready(cfg: &Config) -> anyhow::Result<()> {
    if flow::needs_setup(cfg) {
        bail!("RiotDroid n'est pas encore prêt : lance d'abord `riotdroid setup`, puis `riotdroid install <fichier>`.");
    }
    Ok(())
}

/// Arguments adb d'installation pour tous les utilisateurs Android, chaque
/// fichier étant un argument à lui seul.
pub fn install_args(serial: &str, parts: &[PathBuf]) -> Vec<OsString> {
    let mut args: Vec<OsString> = ["-s", serial, "install-multiple", "-r", "--user", "all"]
        .iter()
        .map(OsString::from)
        .collect();
    args.extend(parts.iter().map(|p| p.as_os_str().to_os_string()));
    args
}

/// Installe Riot Mobile depuis `file` (émulateur démarré), puis vérifie que
/// l'appli installée est bien Riot Mobile.
pub fn install(r: &dyn CommandRunner, cfg: &Config, file: &Path) -> anyhow::Result<()> {
    let tmp = tempfile::TempDir::new().context("Impossible de créer un dossier temporaire")?;
    let parts = apk_parts(file, tmp.path())?;
    let args = install_args(&serial(cfg), &parts);
    let arg_refs: Vec<&OsStr> = args.iter().map(OsString::as_os_str).collect();
    let o = r.run(&SdkPaths::new(&cfg.sdk_dir).adb, &arg_refs, &[])?;
    // Certaines versions d'adb rendent 0 en écrivant `Failure […]` sur stdout.
    if o.status != 0 || o.stdout.trim_start().starts_with("Failure") {
        let reason = match o.stderr.trim() {
            "" => o.stdout.trim(),
            e => e,
        };
        bail!("L'installation a échoué : {reason}");
    }
    if !app::is_installed(r, cfg)? {
        bail!(
            "Le fichier installé n'est pas Riot Mobile ({} absent).",
            cfg.package
        );
    }
    // L'appli a changé : l'instantané de veille ne la contient plus.
    crate::hibernate::unseal(cfg);
    // Compilation de l'appli : elle démarre plus vite. Un échec ne bloque pas l'installation.
    let serial_id = serial(cfg);
    match adb(
        r,
        cfg,
        &[
            "-s",
            &serial_id,
            "shell",
            "cmd",
            "package",
            "compile",
            "-m",
            "speed",
            "-f",
            &cfg.package,
        ],
    ) {
        Ok(o) if o.status == 0 => {}
        Ok(o) => eprintln!(
            "⚠ Compilation de Riot Mobile non faite : {}",
            o.stderr.trim()
        ),
        Err(e) => eprintln!("⚠ Compilation de Riot Mobile non faite : {e:#}"),
    }
    Ok(())
}
