//! Opérations sur les comptes Riot : ajout, suppression, ouverture.
//!
//! Le registre (`comptes.toml`) et les utilisateurs Android restent d'accord :
//! un compte n'entre au registre qu'une fois son utilisateur Android prêt, et
//! n'en sort qu'une fois cet utilisateur supprimé (ou déjà absent).

use crate::accounts::{validate_name, Account, Registry};
use crate::app::NOT_INSTALLED;
use crate::chrono::{self, Step};
use crate::config::Config;
use crate::menu::Selection;
use crate::runner::CommandRunner;
use crate::users::{self, AndroidUser};
use anyhow::{anyhow, bail};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Crée le raccourci du bureau d'un compte (nom exact du registre).
pub type ShortcutFn<'a> = dyn Fn(&str) -> anyhow::Result<PathBuf> + 'a;

/// Renomme le raccourci d'un compte : ancien nom, nouveau nom (exacts).
pub type RenameShortcutFn<'a> = dyn Fn(&str, &str) -> anyhow::Result<()> + 'a;

/// Attente du déverrouillage du compte après `am switch-user`.
const SWITCH_TIMEOUT: Duration = Duration::from_secs(60);

/// Vrai si l'utilisateur Android du compte existe et porte encore son nom :
/// un id repris par un autre utilisateur (appareil recréé) ne compte pas.
fn owns(users: &[AndroidUser], account: &Account) -> bool {
    users
        .iter()
        .any(|u| u.id == account.user && u.name == account.android_name())
}

/// Renomme un compte. Android n'est pas appelé : seul le registre change, et
/// le raccourci suit (son échec n'est qu'un avertissement).
pub fn rename(
    reg_path: &Path,
    old: &str,
    new: &str,
    shortcuts: &RenameShortcutFn,
) -> anyhow::Result<Account> {
    let mut reg = Registry::load(reg_path)?;
    let old_exact = reg
        .find(old)
        .map_or_else(|| old.to_string(), |a| a.name.clone());
    let renamed = reg.rename(old, new)?;
    reg.save(reg_path)?;
    if let Err(e) = shortcuts(&old_exact, &renamed.name) {
        eprintln!("⚠ Raccourci non renommé : {e:#}");
    }
    Ok(renamed)
}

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
    let max = users::prepare(r, cfg)?;
    create_registered(r, cfg, reg_path, name, max, shortcut)
}

/// Crée l'utilisateur Android (émulateur prêt, limite `max`), l'inscrit au
/// registre, puis crée le raccourci.
fn create_registered(
    r: &dyn CommandRunner,
    cfg: &Config,
    reg_path: &Path,
    name: &str,
    max: u32,
    shortcut: &ShortcutFn,
) -> anyhow::Result<Account> {
    let existing = users::list(r, cfg)?;
    // Android donne le plus petit id libre : un compte du registre dont
    // l'utilisateur n'existe plus pourrait recevoir le même id que le nouveau.
    if let Some(stale) = Registry::load(reg_path)?
        .accounts
        .iter()
        .find(|a| !owns(&existing, a))
    {
        bail!(
            "Le compte « {0} » n'existe plus dans l'émulateur (utilisateur Android {1}) : \
             supprime-le avec `riotdroid compte supprimer \"{0}\"` avant d'ajouter un compte.",
            stale.name,
            stale.user
        );
    }
    users::check_room(&existing, max)?;
    let id = users::create(r, cfg, name)?;
    let account = Account::new(name.to_string(), id);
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
    let present = owns(&users::list(r, cfg)?, account);
    if present {
        // Avant même la suppression : une veille avec ce compte ne doit plus servir.
        crate::hibernate::unseal(cfg);
        users::remove(r, cfg, account.user)?;
        // L'instantané contient encore les données du compte.
        crate::hibernate::forget(r, cfg);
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
    let max = users::prepare(r, cfg)?;
    chrono::mark(Step::Root);
    let account = match sel {
        Selection::New(name) => create_registered(r, cfg, reg_path, name, max, shortcut)?,
        Selection::Existing(account) => {
            if !owns(&users::list(r, cfg)?, account) {
                bail!(
                    "Le compte « {0} » n'existe plus dans l'émulateur : supprime-le avec \
                     `riotdroid compte supprimer \"{0}\"` puis recrée-le.",
                    account.name
                );
            }
            account.clone()
        }
    };
    // Avant la bascule, qui démarre les applis du compte.
    for id in [0, account.user] {
        if let Err(e) = users::lighten(r, cfg, id) {
            eprintln!("⚠ Android n'a pas pu être allégé (utilisateur {id}) : {e:#}");
        }
    }
    chrono::mark(Step::Lighten);
    users::switch_to(r, cfg, account.user, SWITCH_TIMEOUT)?;
    if !users::ensure_app(r, cfg, account.user)? {
        bail!("{NOT_INSTALLED}");
    }
    chrono::mark(Step::Switch);
    Ok(account)
}
