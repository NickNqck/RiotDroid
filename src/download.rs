//! Téléchargement avec vérification d'empreinte SHA-256.

use anyhow::{anyhow, bail, Context};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Le fichier reçu n'a pas l'empreinte attendue.
#[derive(Debug, thiserror::Error)]
#[error("Téléchargement corrompu, relance `riotdroid setup`")]
pub struct Corrupted;

/// Le serveur envoie plus d'octets que prévu.
#[derive(Debug, thiserror::Error)]
#[error("Téléchargement arrêté : le fichier est plus gros que prévu")]
pub struct TooLarge;

/// Bornes d'un téléchargement.
pub struct Limits {
    /// Attente maximale sans rien recevoir ; repart à chaque lecture, donc une
    /// connexion lente n'est pas coupée.
    pub stall: Duration,
    /// Taille maximale du fichier, en octets.
    pub max_size: Option<u64>,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            stall: Duration::from_secs(60),
            max_size: None,
        }
    }
}

fn part_path(dest: &Path) -> PathBuf {
    let mut name = dest.as_os_str().to_owned();
    name.push(".part");
    PathBuf::from(name)
}

/// Calcule l'empreinte SHA-256 du fichier et la compare (sans tenir compte de la casse).
pub fn verify_sha256(path: &Path, expected_hex: &str) -> anyhow::Result<bool> {
    let mut file =
        File::open(path).with_context(|| format!("Impossible de lire {}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let actual: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok(actual.eq_ignore_ascii_case(expected_hex.trim()))
}

fn fetch_to(
    url: &str,
    part: &Path,
    limits: &Limits,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> anyhow::Result<()> {
    let mut response = reqwest::blocking::Client::builder()
        // En mode bloquant, ce délai repart à chaque lecture du corps.
        .timeout(limits.stall)
        .connect_timeout(Duration::from_secs(30))
        .build()?
        .get(url)
        .send()
        .with_context(|| format!("Téléchargement impossible depuis {url}"))?;
    let status = response.status();
    if !status.is_success() {
        bail!("Téléchargement impossible : le serveur a répondu {status} ({url})");
    }
    let total = response.content_length();
    let mut file =
        File::create(part).with_context(|| format!("Impossible de créer {}", part.display()))?;
    let mut buf = [0u8; 64 * 1024];
    let mut done: u64 = 0;
    loop {
        let n = response
            .read(&mut buf)
            .map_err(|e| anyhow!("Téléchargement interrompu : {e}"))?;
        if n == 0 {
            break;
        }
        done += n as u64;
        if limits.max_size.is_some_and(|max| done > max) {
            bail!(TooLarge);
        }
        file.write_all(&buf[..n])?;
        progress(done, total);
    }
    file.flush()?;
    Ok(())
}

/// Télécharge `url` vers `dest` (via `dest.part`), vérifie l'empreinte puis renomme.
/// Aucun fichier partiel ne reste en cas d'erreur.
pub fn download_verified(
    url: &str,
    dest: &Path,
    sha256_hex: &str,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> anyhow::Result<()> {
    download_verified_with(url, dest, sha256_hex, &Limits::default(), progress)
}

/// Comme `download_verified`, avec les bornes fournies.
pub fn download_verified_with(
    url: &str,
    dest: &Path,
    sha256_hex: &str,
    limits: &Limits,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> anyhow::Result<()> {
    let part = part_path(dest);
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let _ = std::fs::remove_file(&part);
    let result = fetch_to(url, &part, limits, progress).and_then(|()| {
        if verify_sha256(&part, sha256_hex)? {
            Ok(())
        } else {
            bail!(Corrupted)
        }
    });
    match result {
        Ok(()) => std::fs::rename(&part, dest).map_err(|e| {
            let _ = std::fs::remove_file(&part);
            anyhow!("Impossible de finaliser {} : {e}", dest.display())
        }),
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}
