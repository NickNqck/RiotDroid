//! Lancement de Riot Mobile dans l'émulateur.

use crate::config::Config;
use crate::emulator::{adb, serial};
use crate::runner::{CommandRunner, Output};
use anyhow::bail;

/// Erreur quand Riot Mobile n'est pas installée dans l'émulateur.
pub const NOT_INSTALLED: &str = "Riot Mobile n'est pas installé dans l'émulateur. Télécharge-le (.apk, .xapk ou .apkm) puis lance `riotdroid install <fichier>`.";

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
    if !is_installed(r, cfg)? {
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
