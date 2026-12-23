//! Changement de compte dans la fenêtre déjà ouverte.

use crate::account_ops::{enter, ShortcutFn};
use crate::accounts::{Account, Registry};
use crate::app;
use crate::config::Config;
use crate::menu::{resolve, Selection};
use crate::runner::CommandRunner;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// Ce que la fenêtre doit savoir d'une demande.
#[derive(Debug, Clone, PartialEq)]
pub enum SwitchEvent {
    /// Le changement vers ce compte commence.
    Started(String),
    /// Ce compte est ouvert.
    Opened(String),
    /// Le changement a échoué, avec le texte de l'erreur.
    Failed(String),
    /// Compte déjà ouvert : seulement passer au premier plan.
    Focus,
}

/// Ouvre dans Android le compte demandé, avec le registre relu, puis lance
/// Riot Mobile, sauf si `closed` dit que la fenêtre a été fermée entre-temps.
pub fn open_account(
    r: &dyn CommandRunner,
    cfg: &Config,
    reg_path: &Path,
    sel: &Selection,
    shortcut: &ShortcutFn,
    closed: &dyn Fn() -> bool,
) -> anyhow::Result<Account> {
    let sel = resolve(&Registry::load(reg_path)?, sel)?;
    let account =
        enter(r, cfg, reg_path, &sel, shortcut).inspect_err(|e| app::remember_refusal(cfg, e))?;
    if !closed() {
        app::launch_as(r, cfg, account.user, closed)?;
    }
    Ok(account)
}

/// Suit les demandes une à une jusqu'à ce que `next` rende `None`. `current`
/// est le compte ouvert au départ ; après un échec, plus aucun ne l'est.
/// `lost` est posé quand la connexion à l'émulateur est perdue : redemander le
/// compte courant le rouvre alors, jusqu'à la prochaine ouverture réussie.
pub fn run_requests(
    next: &dyn Fn() -> Option<Selection>,
    mut current: Option<String>,
    lost: &AtomicBool,
    open: &dyn Fn(&Selection) -> anyhow::Result<Account>,
    notify: &dyn Fn(SwitchEvent),
) {
    while let Some(sel) = next() {
        let name = match &sel {
            Selection::Existing(account) => &account.name,
            Selection::New(name) => name,
        };
        let same = current
            .as_ref()
            .is_some_and(|c| c.to_lowercase() == name.to_lowercase());
        if same && !lost.load(Ordering::SeqCst) {
            notify(SwitchEvent::Focus);
            continue;
        }
        notify(SwitchEvent::Started(name.clone()));
        match open(&sel) {
            Ok(account) => {
                current = Some(account.name.clone());
                lost.store(false, Ordering::SeqCst);
                notify(SwitchEvent::Opened(account.name));
            }
            Err(e) => {
                current = None;
                let text = format!("{e:#}");
                eprintln!("✘ {text}");
                notify(SwitchEvent::Failed(text));
            }
        }
    }
}
