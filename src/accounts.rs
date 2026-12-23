//! Registre des comptes Riot (`comptes.toml`) : nom du compte → utilisateur Android.

use crate::users::FIRST_ACCOUNT_ID;
use anyhow::{anyhow, bail, Context};
use directories::BaseDirs;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Longueur maximale d'un nom de compte, en caractères.
pub const MAX_NAME_CHARS: usize = 32;

/// Un compte Riot et l'utilisateur Android qui garde ses données.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Account {
    #[serde(rename = "nom")]
    pub name: String,
    #[serde(rename = "utilisateur")]
    pub user: u32,
    /// Nom de l'utilisateur Android, quand il diffère de `name` (après un renommage).
    #[serde(
        rename = "nom_android",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub android: Option<String>,
}

impl Account {
    /// Un compte dont l'utilisateur Android porte le même nom.
    pub fn new(name: impl Into<String>, user: u32) -> Account {
        Account {
            name: name.into(),
            user,
            android: None,
        }
    }

    /// Le nom de l'utilisateur Android : celui d'origine, après un renommage.
    pub fn android_name(&self) -> &str {
        self.android.as_deref().unwrap_or(&self.name)
    }
}

/// Contenu de `comptes.toml` : une table `[[compte]]` par compte.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Registry {
    #[serde(rename = "compte", default)]
    pub accounts: Vec<Account>,
}

/// Chemin du registre : `config_dir()\RiotDroid\comptes.toml` (`%APPDATA%` sous Windows).
pub fn accounts_path() -> Option<PathBuf> {
    BaseDirs::new().map(|d| d.config_dir().join("RiotDroid").join("comptes.toml"))
}

/// Vérifie un nom de compte : 1 à 32 caractères, lettres (accents compris),
/// chiffres, espace, `-`, `_`, sans espace au début ni à la fin.
pub fn validate_name(name: &str) -> anyhow::Result<()> {
    let count = name.chars().count();
    if count == 0 || count > MAX_NAME_CHARS {
        bail!("Le nom du compte doit faire de 1 à {MAX_NAME_CHARS} caractères.");
    }
    if !name
        .chars()
        .all(|c| c.is_alphanumeric() || c == ' ' || c == '-' || c == '_')
    {
        bail!(
            "Nom de compte invalide : seuls les lettres (accents compris), les chiffres, \
             l'espace, « - » et « _ » sont permis."
        );
    }
    if name.starts_with(' ') || name.ends_with(' ') {
        bail!("Le nom du compte ne peut pas commencer ni finir par une espace.");
    }
    Ok(())
}

fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

impl Registry {
    /// Lit le fichier : `None` s'il est absent ; erreur « illisible » qui le
    /// nomme s'il ne peut pas être lu ou analysé (le fichier n'est jamais touché).
    fn read_existing(path: &Path) -> anyhow::Result<Option<Registry>> {
        let unreadable = |e: &dyn std::fmt::Display| {
            anyhow!(
                "comptes.toml illisible ({}) : {}. Corrige ou supprime ce fichier.",
                path.display(),
                e.to_string().trim_end().trim_end_matches('.')
            )
        };
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(unreadable(&e)),
        };
        let parsed: Registry = toml::from_str(&text).map_err(|e| unreadable(&e))?;
        // Chaque entrée est vérifiée comme à l'ajout : nom valide et unique, compte ≥ 10.
        let mut reg = Registry::default();
        for account in parsed.accounts {
            validate_name(&account.name).map_err(|e| unreadable(&e))?;
            if account.user < FIRST_ACCOUNT_ID {
                return Err(unreadable(&format!(
                    "utilisateur {} n'est pas un compte",
                    account.user
                )));
            }
            reg.add(account).map_err(|e| unreadable(&e))?;
        }
        Ok(Some(reg))
    }

    /// Charge le registre : fichier absent → registre vide ; fichier illisible
    /// → erreur qui le nomme (le fichier n'est jamais touché).
    pub fn load(path: &Path) -> anyhow::Result<Registry> {
        Ok(Self::read_existing(path)?.unwrap_or_default())
    }

    /// Écrit le registre : fichier temporaire dans le même dossier, puis
    /// renommage par-dessus l'ancien (jamais de fichier à moitié écrit).
    /// Refuse d'écraser un fichier existant illisible.
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        Self::read_existing(path)?;
        let dir = match path.parent() {
            Some(d) if !d.as_os_str().is_empty() => d,
            _ => Path::new("."),
        };
        std::fs::create_dir_all(dir)
            .with_context(|| format!("Impossible de créer le dossier {}", dir.display()))?;
        let text = toml::to_string(self).context("Impossible d'écrire le registre des comptes")?;
        let write_err = || format!("Impossible d'enregistrer {}", path.display());
        let mut tmp = tempfile::NamedTempFile::new_in(dir).with_context(write_err)?;
        tmp.write_all(text.as_bytes()).with_context(write_err)?;
        tmp.as_file().sync_all().with_context(write_err)?;
        tmp.persist(path)
            .map_err(|e| e.error)
            .with_context(write_err)?;
        Ok(())
    }

    /// Compte de ce nom, sans tenir compte de la casse.
    pub fn find(&self, name: &str) -> Option<&Account> {
        self.accounts.iter().find(|a| same_name(&a.name, name))
    }

    /// Ajoute un compte ; refuse un nom déjà pris (casse ignorée) et un
    /// utilisateur Android déjà donné à un autre compte.
    pub fn add(&mut self, account: Account) -> anyhow::Result<()> {
        if self.find(&account.name).is_some() {
            bail!("Le compte « {} » existe déjà.", account.name);
        }
        if let Some(other) = self.accounts.iter().find(|a| a.user == account.user) {
            bail!(
                "L'utilisateur Android {} est déjà celui du compte « {} ».",
                account.user,
                other.name
            );
        }
        self.accounts.push(account);
        Ok(())
    }

    /// Renomme le compte `old` (casse ignorée) en `new`, sans toucher à son
    /// utilisateur Android : son nom d'origine est gardé. Rend le compte renommé.
    pub fn rename(&mut self, old: &str, new: &str) -> anyhow::Result<Account> {
        validate_name(new)?;
        let i = self
            .accounts
            .iter()
            .position(|a| same_name(&a.name, old))
            .ok_or_else(|| anyhow!("Compte « {old} » inconnu."))?;
        if self
            .accounts
            .iter()
            .enumerate()
            .any(|(j, a)| j != i && same_name(&a.name, new))
        {
            bail!("Le compte « {new} » existe déjà.");
        }
        let account = &mut self.accounts[i];
        let android = account.android_name().to_string();
        account.name = new.to_string();
        account.android = (android != new).then_some(android);
        Ok(account.clone())
    }

    /// Retire le compte de ce nom (casse ignorée) et le rend.
    pub fn remove(&mut self, name: &str) -> Option<Account> {
        let i = self
            .accounts
            .iter()
            .position(|a| same_name(&a.name, name))?;
        Some(self.accounts.remove(i))
    }
}
