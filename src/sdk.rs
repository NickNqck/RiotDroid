//! Emplacement des outils du SDK Android et extraction des outils en ligne de commande.

use anyhow::{anyhow, Context};
use std::path::{Path, PathBuf};

pub const CMDLINE_TOOLS_URL: &str =
    "https://dl.google.com/android/repository/commandlinetools-win-11076708_latest.zip";
pub const CMDLINE_TOOLS_SHA256: &str =
    "4d6931209eebb1bfb7c7e8b240a6a3cb3ab24479ea294f3539429574b1eec862";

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
    let latest = parent.join("latest");
    let swap = (|| -> anyhow::Result<()> {
        if latest.exists() {
            std::fs::remove_dir_all(&latest)
                .with_context(|| format!("Impossible de supprimer {}", latest.display()))?;
        }
        std::fs::rename(&tmp, &latest)
            .with_context(|| format!("Impossible de créer {}", latest.display()))?;
        Ok(())
    })();
    if swap.is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    swap
}
