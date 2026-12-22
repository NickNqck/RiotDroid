//! Java de RiotDroid : téléchargé seulement si le PC n'en a pas d'assez récent,
//! rangé à côté du SDK, sans toucher au Java du PC.

use crate::config::Config;
use crate::download::download_verified;
use crate::setup::show_progress;
use anyhow::{anyhow, bail, Context};
use std::path::{Component, Path, PathBuf};

pub const JAVA_URL: &str = "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.13.1%2B2/OpenJDK21U-jre_x64_windows_hotspot_21.0.13.1_2.zip";
pub const JAVA_SHA256: &str = "e15ee1e54a5a3b38027a09cedfa87bc3348d7dd3ce50866dd3d9671d7fffc6c1";

/// Fichier posé dans le dossier de Java : seul un dossier qui le contient (ou
/// vide) est remplacé, `sdk_dir` pouvant être voisin d'un « java » de l'utilisateur.
pub(crate) const MARKER: &str = ".riotdroid";

/// `<parent de sdk_dir>/java`.
pub fn private_home(cfg: &Config) -> PathBuf {
    cfg.sdk_dir.parent().unwrap_or(&cfg.sdk_dir).join("java")
}

/// `home` suivi de `suffix` : un voisin du dossier.
fn sibling(home: &Path, suffix: &str) -> PathBuf {
    let mut name = home.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

fn remove_if_present(dir: &Path) -> anyhow::Result<()> {
    match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(e).with_context(|| format!("Impossible de supprimer {}", dir.display()))
        }
        _ => Ok(()),
    }
}

/// Extrait l'archive dans `dest` sans son premier dossier.
fn extract_into(zip: &Path, dest: &Path) -> anyhow::Result<()> {
    let file = std::fs::File::open(zip)
        .with_context(|| format!("Impossible de lire {}", zip.display()))?;
    let mut archive = zip::ZipArchive::new(file).context("Archive de Java illisible")?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let name = Path::new(entry.name());
        if entry.enclosed_name().is_none()
            || !name.components().all(|c| matches!(c, Component::Normal(_)))
        {
            bail!("Archive invalide : chemin dangereux « {} »", entry.name());
        }
        let inner: PathBuf = name.components().skip(1).collect();
        if inner.as_os_str().is_empty() {
            continue;
        }
        let out = dest.join(inner);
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
    if !dest.join("bin").join("java.exe").is_file() {
        bail!("Archive de Java invalide (java.exe absent)");
    }
    std::fs::write(dest.join(MARKER), "")?;
    Ok(())
}

/// Vrai si `home` peut être remplacé : absent, vide ou posé par RiotDroid.
fn replaceable(home: &Path) -> bool {
    match std::fs::read_dir(home) {
        Ok(mut entries) => home.join(MARKER).is_file() || entries.next().is_none(),
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

/// Extrait Java dans `<home>.riotdroid-nouveau`, puis le renomme en `home` : une
/// extraction interrompue ne laisse pas un Java à moitié posé.
pub fn unpack(zip: &Path, home: &Path) -> anyhow::Result<()> {
    if !replaceable(home) {
        bail!(
            "Le dossier « {} » existe et n'a pas été créé par RiotDroid : déplace-le, puis relance.",
            home.display()
        );
    }
    let new = sibling(home, ".riotdroid-nouveau");
    remove_if_present(&new)?;
    let done = std::fs::create_dir_all(&new)
        .map_err(anyhow::Error::from)
        .and_then(|()| extract_into(zip, &new))
        .and_then(|()| {
            // L'ancien est d'abord écarté d'un bloc : jamais à moitié supprimé.
            let old = sibling(home, ".riotdroid-ancien");
            remove_if_present(&old)?;
            if home.exists() {
                std::fs::rename(home, &old)
                    .with_context(|| format!("Impossible de déplacer {}", home.display()))?;
            }
            std::fs::rename(&new, home)
                .map_err(|e| anyhow!("Impossible de créer {} : {e}", home.display()))?;
            // Le remplacement est fait ; échec de nettoyage non bloquant.
            let _ = std::fs::remove_dir_all(&old);
            Ok(())
        });
    if done.is_err() {
        // L'erreur d'origine compte plus que ce nettoyage.
        let _ = std::fs::remove_dir_all(&new);
    }
    done
}

/// Télécharge, vérifie et pose le Java de RiotDroid.
pub fn install(cfg: &Config) -> anyhow::Result<()> {
    let home = private_home(cfg);
    let zip = sibling(&home, ".riotdroid-temurin.zip");
    println!("Téléchargement de Java 21 (pour RiotDroid seulement)…");
    download_verified(JAVA_URL, &zip, JAVA_SHA256, &mut show_progress)?;
    println!();
    let unpacked = unpack(&zip, &home);
    let _ = std::fs::remove_file(&zip);
    unpacked.context("Installation de Java impossible")
}
