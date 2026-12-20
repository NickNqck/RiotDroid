//! Lancement de Riot Mobile dans l'émulateur, ou ouverture de sa page Play Store.

use crate::config::Config;
use crate::emulator::{adb, serial};
use crate::runner::{CommandRunner, Output};
use anyhow::bail;

/// Message à afficher (par l'appelant) quand l'appli n'est pas installée.
pub const PLAY_STORE_MESSAGE: &str = "Riot Mobile n'est pas encore installée : connecte-toi à Google dans la fenêtre puis installe-la depuis le Play Store. Elle s'ouvrira directement les fois suivantes.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Launched {
    /// Riot Mobile a été lancée.
    App,
    /// Riot Mobile n'est pas installée : la page du Play Store est ouverte.
    PlayStore,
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

/// Lance Riot Mobile si elle est installée, sinon ouvre sa page Play Store.
pub fn launch(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<Launched> {
    let serial = serial(cfg);
    if is_installed(r, cfg)? {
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
        check("Le lancement de Riot Mobile (monkey)", &o)?;
        Ok(Launched::App)
    } else {
        let uri = format!("market://details?id={}", cfg.package);
        let o = adb(
            r,
            cfg,
            &[
                "-s",
                &serial,
                "shell",
                "am",
                "start",
                "-a",
                "android.intent.action.VIEW",
                "-d",
                &uri,
            ],
        )?;
        check("L'ouverture du Play Store (am start)", &o)?;
        Ok(Launched::PlayStore)
    }
}
