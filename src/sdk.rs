//! Emplacement des outils du SDK Android et extraction des outils en ligne de commande.

use anyhow::{anyhow, Context};
use std::path::{Path, PathBuf};

pub const CMDLINE_TOOLS_URL: &str =
    "https://dl.google.com/android/repository/commandlinetools-win-11076708_latest.zip";
pub const CMDLINE_TOOLS_SHA256: &str =
    "4d6931209eebb1bfb7c7e8b240a6a3cb3ab24479ea294f3539429574b1eec862";

/// Version minimale de l'émulateur pour la mise en veille d'Android (`Pkg.Revision` de `source.properties`).
pub const MIN_EMULATOR: (u32, u32, u32) = (37, 3, 10);

/// Version de l'émulateur installé ; `None` s'il est absent ou illisible.
pub fn emulator_version(sdk_dir: &Path) -> Option<(u32, u32, u32)> {
    let text = std::fs::read_to_string(sdk_dir.join("emulator").join("source.properties")).ok()?;
    parse_revision(&text)
}

/// La version de la ligne `Pkg.Revision=` (les trois premiers nombres).
fn parse_revision(text: &str) -> Option<(u32, u32, u32)> {
    let revision = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("Pkg.Revision="))?;
    let mut parts = revision.trim().split('.').map(|p| p.parse::<u32>());
    let mut next = || parts.next()?.ok();
    Some((next()?, next()?, next()?))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SdkPaths {
    pub sdkmanager: PathBuf,
    pub avdmanager: PathBuf,
    pub emulator: PathBuf,
    pub adb: PathBuf,
}

impl SdkPaths {
    pub fn new(sdk_dir: &Path) -> Self {
        let bin = sdk_dir.join("cmdline-tools").join("latest").join("bin");
        Self {
            sdkmanager: bin.join("sdkmanager.bat"),
            avdmanager: bin.join("avdmanager.bat"),
            emulator: sdk_dir.join("emulator").join("emulator.exe"),
            adb: sdk_dir.join("platform-tools").join("adb.exe"),
        }
    }
}

fn extract_into(zip_path: &Path, tmp: &Path) -> anyhow::Result<()> {
    let file = std::fs::File::open(zip_path)
        .with_context(|| format!("Impossible de lire {}", zip_path.display()))?;
    let mut archive = zip::ZipArchive::new(file).context("Archive ZIP illisible")?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let rel = entry
            .enclosed_name()
            .ok_or_else(|| anyhow!("Archive invalide : chemin dangereux « {} »", entry.name()))?;
        let inner = rel.strip_prefix("cmdline-tools").map_err(|_| {
            anyhow!(
                "Archive invalide : l'entrée « {} » est hors de cmdline-tools/",
                rel.display()
            )
        })?;
        if inner.as_os_str().is_empty() {
            continue;
        }
        let out = tmp.join(inner);
        if entry.is_dir() {
            std::fs::create_dir_all(&out)?;
        } else {
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut f = std::fs::File::create(&out)?;
            std::io::copy(&mut entry, &mut f)?;
        }
    }
    Ok(())
}

/// Extrait l'archive des outils dans `sdk_dir/cmdline-tools/latest/`.
/// Extraction dans un dossier temporaire, puis remplacement de `latest`.
pub fn extract_cmdline_tools(zip_path: &Path, sdk_dir: &Path) -> anyhow::Result<()> {
    let parent = sdk_dir.join("cmdline-tools");
    std::fs::create_dir_all(&parent)?;
    let tmp = parent.join(".latest-tmp");
    if tmp.exists() {
        std::fs::remove_dir_all(&tmp)?;
    }
    std::fs::create_dir(&tmp)?;
    if let Err(e) = extract_into(zip_path, &tmp) {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(e);
    }
    if !tmp.join("bin").join("sdkmanager.bat").is_file() {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(anyhow!(
            "Archive des outils Android invalide (sdkmanager.bat absent)"
        ));
    }
    let latest = parent.join("latest");
    let backup = parent.join("latest-old");
    let result = (|| -> anyhow::Result<()> {
        if backup.exists() {
            std::fs::remove_dir_all(&backup)
                .with_context(|| format!("Impossible de supprimer {}", backup.display()))?;
        }
        let had_old = latest.exists();
        if had_old {
            std::fs::rename(&latest, &backup)
                .with_context(|| format!("Impossible de déplacer {}", latest.display()))?;
        }
        if let Err(e) = std::fs::rename(&tmp, &latest) {
            if had_old {
                let _ = std::fs::rename(&backup, &latest);
            }
            return Err(anyhow!("Impossible de créer {} : {e}", latest.display()));
        }
        // Le remplacement est fait ; échec de nettoyage non bloquant.
        let _ = std::fs::remove_dir_all(&backup);
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    result
}
