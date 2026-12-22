//! Menu de la console qui choisit le compte Riot à ouvrir.

use crate::accounts::{validate_name, Account, Registry};
use anyhow::bail;
use std::io::{BufRead, Write};

/// Dernière ligne d'un échec quand la console a été ouverte par un double-clic.
pub const CLOSE_PROMPT: &str = "Appuie sur Entrée pour fermer.";

/// Compte choisi dans le menu.
#[derive(Clone, Debug, PartialEq)]
pub enum Selection {
    /// Compte déjà dans le registre.
    Existing(Account),
    /// Nouveau compte à créer, de ce nom (valide et libre).
    New(String),
}

impl Selection {
    /// Nom du compte choisi.
    pub fn name(&self) -> &str {
        match self {
            Selection::Existing(account) => &account.name,
            Selection::New(name) => name,
        }
    }
}

/// Lit une ligne sans sa fin de ligne ; `None` à la fin de l'entrée.
fn read_line(input: &mut dyn BufRead) -> anyhow::Result<Option<String>> {
    let mut line = String::new();
    if input.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    Ok(Some(line.trim_end_matches(['\r', '\n']).to_string()))
}

fn closed() -> anyhow::Error {
    anyhow::anyhow!("Aucun compte choisi.")
}

/// Demande un nom jusqu'à en avoir un valide et pas encore pris.
fn ask_new_name(
    reg: &Registry,
    first_prompt: &str,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
) -> anyhow::Result<String> {
    let mut prompt = first_prompt;
    loop {
        write!(out, "{prompt}")?;
        out.flush()?;
        let Some(name) = read_line(input)? else {
            return Err(closed());
        };
        match select_new(reg, &name) {
            Ok(_) => return Ok(name),
            Err(e) => writeln!(out, "{e}")?,
        }
        prompt = "Nom du compte : ";
    }
}

/// Affiche le menu des comptes et rend le choix de l'utilisateur.
pub fn choose(
    reg: &Registry,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
) -> anyhow::Result<Selection> {
    if reg.accounts.is_empty() {
        let name = ask_new_name(reg, "Aucun compte. Nom du premier compte : ", input, out)?;
        return Ok(Selection::New(name));
    }
    writeln!(out, "Comptes RiotDroid :")?;
    for (i, a) in reg.accounts.iter().enumerate() {
        writeln!(out, "  {}. {}", i + 1, a.name)?;
    }
    writeln!(out, "  a. Ajouter un compte")?;
    loop {
        write!(out, "Ton choix : ")?;
        out.flush()?;
        let Some(line) = read_line(input)? else {
            return Err(closed());
        };
        let choice = line.trim();
        if choice.eq_ignore_ascii_case("a") {
            let name = ask_new_name(reg, "Nom du compte : ", input, out)?;
            return Ok(Selection::New(name));
        }
        if let Ok(n) = choice.parse::<usize>() {
            if let Some(a) = n.checked_sub(1).and_then(|i| reg.accounts.get(i)) {
                return Ok(Selection::Existing(a.clone()));
            }
        }
        writeln!(out, "Choix invalide.")?;
    }
}

/// Compte demandé par `--compte <nom>` (casse ignorée) ; inconnu → erreur
/// qui liste les comptes du registre.
pub fn select_named(reg: &Registry, name: &str) -> anyhow::Result<Selection> {
    if let Some(account) = reg.find(name) {
        return Ok(Selection::Existing(account.clone()));
    }
    let known = if reg.accounts.is_empty() {
        "Aucun compte.".to_string()
    } else {
        let names: Vec<&str> = reg.accounts.iter().map(|a| a.name.as_str()).collect();
        format!("Comptes : {}.", names.join(", "))
    };
    bail!("Compte « {name} » inconnu. {known}")
}

/// Compte à créer demandé par `--nouveau <nom>` : nom valide et pas encore pris.
pub fn select_new(reg: &Registry, name: &str) -> anyhow::Result<Selection> {
    validate_name(name)?;
    if reg.find(name).is_some() {
        bail!("Le compte « {name} » existe déjà.");
    }
    Ok(Selection::New(name.to_string()))
}

/// Choix reçu d'un autre RiotDroid, revu avec le registre actuel : un nom déjà
/// pris désigne ce compte, un nouveau nom libre reste à créer.
pub fn resolve(reg: &Registry, sel: &Selection) -> anyhow::Result<Selection> {
    match sel {
        Selection::New(name) if reg.find(name).is_none() => Ok(sel.clone()),
        Selection::New(name) => select_named(reg, name),
        Selection::Existing(account) => select_named(reg, &account.name),
    }
}
