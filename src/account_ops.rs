//! Opérations sur les comptes Riot : ajout, suppression, ouverture.
//!
//! Le registre (`comptes.toml`) et les utilisateurs Android restent d'accord :
//! un compte n'entre au registre qu'une fois son utilisateur Android prêt, et
//! n'en sort qu'une fois cet utilisateur supprimé (ou déjà absent).

use crate::accounts::{validate_name, Account, Registry};
use crate::app::NOT_INSTALLED;
use crate::config::Config;
use crate::menu::Selection;
use crate::runner::CommandRunner;
use crate::users;
use anyhow::{anyhow, bail};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Crée le raccourci du bureau d'un compte (nom exact du registre).
pub type ShortcutFn<'a> = dyn Fn(&str) -> anyhow::Result<PathBuf> + 'a;

/// Attente du déverrouillage du compte après `am switch-user`.
const SWITCH_TIMEOUT: Duration = Duration::from_secs(60);

/// Vérifie, sans contacter l'émulateur, qu'un nouveau compte peut porter ce nom :
/// nom valide, registre lisible, nom pas encore pris (casse ignorée).
pub fn check_new_name(reg_path: &Path, name: &str) -> anyhow::Result<()> {
    validate_name(name)?;
    if Registry::load(reg_path)?.find(name).is_some() {
        bail!("Le compte « {name} » existe déjà.");
    }
    Ok(())
}

/// Ajoute un compte : vérifications d'abord, puis utilisateur Android, puis
/// registre, puis raccourci (dont l'échec n'est qu'un avertissement).
pub fn add(
    r: &dyn CommandRunner,
    cfg: &Config,
    reg_path: &Path,
    name: &str,
    shortcut: &ShortcutFn,
) -> anyhow::Result<Account> {
    check_new_name(reg_path, name)?;
    users::prepare(r, cfg)?;
    create_registered(r, cfg, reg_path, name, shortcut)
}

/// Crée l'utilisateur Android (émulateur prêt), l'inscrit au registre, puis
/// crée le raccourci.
fn create_registered(
    r: &dyn CommandRunner,
    cfg: &Config,
    reg_path: &Path,
    name: &str,
    shortcut: &ShortcutFn,
) -> anyhow::Result<Account> {
    let id = users::create(r, cfg, name)?;
    let account = Account {
        name: name.to_string(),
        user: id,
    };
    // Registre relu juste avant l'écriture : un compte ajouté entre-temps
    // n'est pas perdu, un fichier abîmé entre-temps n'est pas écrasé.
    let saved = Registry::load(reg_path).and_then(|mut reg| {
        reg.add(account.clone())?;
        reg.save(reg_path)
    });
    if let Err(e) = saved {
        return Err(anyhow!(
            "Le compte « {name} » a été créé dans l'émulateur (utilisateur Android {id}) \
             mais n'a pas pu être enregistré : {e:#}"
        ));
    }
    match shortcut(name) {
        Ok(lnk) => println!("Raccourci créé : {}", lnk.display()),
        Err(e) => eprintln!("⚠ Raccourci non créé : {e:#}"),
    }
    Ok(account)
}

/// Vrai si la saisie (fin de ligne ôtée) est exactement le nom du compte.
pub fn typed_confirms(typed: &str, exact: &str) -> bool {
    typed.trim_end_matches(['\r', '\n']) == exact
}

/// Question posée avant de supprimer un compte.
pub fn removal_prompt(exact: &str) -> String {
    format!(
        "Supprimer le compte « {exact} » et toutes ses données ? Tape son nom pour confirmer : "
    )
}

/// Cherche le compte et demande confirmation, sans contacter l'émulateur.
/// `Some(compte)` si l'utilisateur a confirmé, `None` (« Suppression annulée. »)
/// sinon.
pub fn confirm_removal(
    reg_path: &Path,
    name: &str,
    confirm: &dyn Fn(&str) -> bool,
) -> anyhow::Result<Option<Account>> {
    let reg = Registry::load(reg_path)?;
    let Some(account) = reg.find(name).cloned() else {
        bail!("Compte « {name} » inconnu.");
    };
    if !confirm(&removal_prompt(&account.name)) {
        println!("Suppression annulée.");
        return Ok(None);
    }
    Ok(Some(account))
}

/// Supprime un compte déjà confirmé (émulateur démarré) : utilisateur Android,
/// puis registre, puis raccourci (dont l'échec n'est qu'un avertissement).
pub fn remove_confirmed(
    r: &dyn CommandRunner,
    cfg: &Config,
    reg_path: &Path,
    account: &Account,
    unshortcut: &dyn Fn(&str) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let present = users::list(r, cfg)?.iter().any(|u| u.id == account.user);
    if present {
        users::remove(r, cfg, account.user)?;
    } else {
        eprintln!(
            "⚠ L'utilisateur Android {} du compte « {} » n'existe déjà plus : le compte est retiré du registre.",
            account.user, account.name
        );
    }
    let saved = Registry::load(reg_path).and_then(|mut reg| match reg.remove(&account.name) {
        Some(_) => reg.save(reg_path),
        None => Ok(()),
    });
    if let Err(e) = saved {
        return Err(anyhow!(
            "L'utilisateur Android {} du compte « {} » est déjà supprimé, \
             mais le registre n'a pas pu être mis à jour : {e:#}",
            account.user,
            account.name
        ));
    }
    if let Err(e) = unshortcut(&account.name) {
        eprintln!("⚠ Raccourci non supprimé : {e:#}");
    }
    Ok(())
}

/// Supprime un compte après confirmation par son nom exact.
pub fn remove(
    r: &dyn CommandRunner,
    cfg: &Config,
    reg_path: &Path,
    name: &str,
    confirm: &dyn Fn(&str) -> bool,
    unshortcut: &dyn Fn(&str) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    match confirm_removal(reg_path, name, confirm)? {
        Some(account) => remove_confirmed(r, cfg, reg_path, &account, unshortcut),
        None => Ok(()),
    }
}

/// Ouvre le compte choisi (émulateur déjà démarré) : le crée s'il est nouveau,
/// bascule sur son utilisateur Android et vérifie que Riot Mobile y est installé.
pub fn enter(
    r: &dyn CommandRunner,
    cfg: &Config,
    reg_path: &Path,
    sel: &Selection,
    shortcut: &ShortcutFn,
) -> anyhow::Result<Account> {
    if let Selection::New(name) = sel {
        check_new_name(reg_path, name)?;
    }
    users::prepare(r, cfg)?;
    let account = match sel {
        Selection::New(name) => create_registered(r, cfg, reg_path, name, shortcut)?,
        Selection::Existing(account) => {
            if !users::list(r, cfg)?.iter().any(|u| u.id == account.user) {
                bail!(
                    "Le compte « {0} » n'existe plus dans l'émulateur : supprime-le avec \
                     `riotdroid compte supprimer \"{0}\"` puis recrée-le.",
                    account.name
                );
            }
            account.clone()
        }
    };
    users::switch_to(r, cfg, account.user, SWITCH_TIMEOUT)?;
    if !users::ensure_app(r, cfg, account.user)? {
        bail!("{NOT_INSTALLED}");
    }
    Ok(account)
}
