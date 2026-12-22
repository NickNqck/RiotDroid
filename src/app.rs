//! Lancement de Riot Mobile dans l'émulateur.

use crate::avd::avd_dir;
use crate::config::Config;
use crate::emulator::{adb, serial};
use crate::runner::{CommandRunner, Output};
use anyhow::bail;

/// Erreur quand Riot Mobile n'est pas installée dans l'émulateur.
pub const NOT_INSTALLED: &str = "Riot Mobile n'est pas installé dans l'émulateur. Télécharge-le (.apk, .xapk ou .apkm) puis lance `riotdroid install <fichier>`.";

/// Mémoire « Riot Mobile installé », à côté du disque d'Android : recréer
/// l'appareil l'efface avec lui.
const MEMORY: &str = "riot-mobile.txt";

/// Ce qui a été retenu de Riot Mobile ; `None` : inconnu.
pub fn remembered(cfg: &Config) -> Option<bool> {
    match std::fs::read_to_string(avd_dir(cfg).join(MEMORY))
        .ok()?
        .trim()
    {
        "oui" => Some(true),
        "non" => Some(false),
        _ => None,
    }
}

/// Retient si Riot Mobile est installé. Un échec (pas d'appareil) est ignoré :
/// ce n'est qu'un indice pour la fenêtre des comptes.
pub fn remember(cfg: &Config, installed: bool) {
    let text = if installed { "oui" } else { "non" };
    let _ = std::fs::write(avd_dir(cfg).join(MEMORY), text);
}

/// Retient l'absence de Riot Mobile si l'ouverture d'un compte l'a constatée.
pub(crate) fn remember_refusal(cfg: &Config, error: &anyhow::Error) {
    if error.to_string() == NOT_INSTALLED {
        remember(cfg, false);
    }
}

fn check(what: &str, o: &Output) -> anyhow::Result<()> {
    if o.status != 0 {
        bail!("{what} a échoué (code {}) : {}", o.status, o.stderr.trim());
    }
    Ok(())
}

/// Vrai si le package de Riot Mobile est installé (ligne exacte `package:<package>`).
pub fn is_installed(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<bool> {
    let serial = serial(cfg);
    let o = adb(
        r,
        cfg,
        &[
            "-s",
            &serial,
            "shell",
            "pm",
            "list",
            "packages",
            &cfg.package,
        ],
    )?;
    check("`pm list packages`", &o)?;
    let wanted = format!("package:{}", cfg.package);
    Ok(o.stdout.lines().any(|l| l.trim() == wanted))
}

/// Lance Riot Mobile si elle est installée, sinon erreur `NOT_INSTALLED`.
pub fn launch(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<()> {
    let installed = is_installed(r, cfg)?;
    remember(cfg, installed);
    if !installed {
        bail!("{NOT_INSTALLED}");
    }
    let serial = serial(cfg);
    let o = adb(
        r,
        cfg,
        &[
            "-s",
            &serial,
            "shell",
            "monkey",
            "-p",
            &cfg.package,
            "-c",
            "android.intent.category.LAUNCHER",
            "1",
        ],
    )?;
    check("Le lancement de Riot Mobile (monkey)", &o)
}
