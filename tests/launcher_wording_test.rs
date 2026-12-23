//! Les messages de la fenêtre nomment des boutons, jamais des commandes.

use riotdroid::launcher::wording::for_window;
use std::fs;
use std::path::{Path, PathBuf};

#[test]
fn each_command_names_its_button() {
    assert_eq!(
        for_window("`riotdroid setup`"),
        "« Réparer Android » dans Réglages"
    );
    assert_eq!(
        for_window("`riotdroid doctor`"),
        "« Vérifier l'ordinateur » dans Réglages"
    );
    assert_eq!(
        for_window("`riotdroid camera installer`"),
        "« Installer la caméra » dans Réglages"
    );
    assert_eq!(
        for_window("`riotdroid camera desinstaller`"),
        "« Retirer la caméra » dans Réglages"
    );
    assert_eq!(
        for_window("`riotdroid stop`"),
        "« Éteindre Android » dans Réglages"
    );
    assert_eq!(
        for_window("« riotdroid maj »"),
        "« Chercher une mise à jour » dans Réglages"
    );
    assert_eq!(
        for_window("`riotdroid install <fichier>`"),
        "« Installer Riot Mobile… »"
    );
    assert_eq!(
        for_window("`riotdroid compte supprimer \"Test\"`"),
        "« Supprimer » (menu « … » de « Test »)"
    );
    assert_eq!(
        for_window("`sdk_dir` dans config.toml"),
        "« Dossier d'Android » dans Réglages, « Avancé »"
    );
    // La commande nue, telle que la fenêtre la propose en bouton.
    assert_eq!(
        for_window("riotdroid camera installer"),
        "Installer la caméra"
    );
}

#[test]
fn other_text_is_unchanged() {
    let text = "Le téléchargement est terminé.";
    assert_eq!(for_window(text), text);
}

#[test]
fn a_config_file_mention_becomes_the_settings_screen() {
    assert_eq!(
        for_window("Ferme-le ou change les ports dans config.toml."),
        "Ferme-le ou change les ports dans Réglages, « Avancé »."
    );
}

/// Chaque message du programme passe par la fenêtre : aucun ne doit garder
/// une commande « riotdroid … » ni le nom de fichier `config.toml`.
#[test]
fn no_message_in_the_sources_escapes() {
    let mut files = Vec::new();
    collect(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    let mut checked = 0;
    for file in files {
        let name = file.to_string_lossy().replace('\\', "/");
        if name.ends_with("/main.rs")
            || name.ends_with("/bin/riotdroidw.rs")
            || name.ends_with("/launcher/wording.rs")
        {
            continue;
        }
        let text = fs::read_to_string(&file).unwrap();
        for line in text.lines() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            for literal in literals(line) {
                checked += 1;
                let shown = for_window(&literal);
                assert!(
                    !has_command(&shown),
                    "{name} : « {literal} » garde une commande dans la fenêtre : « {shown} »"
                );
                let names_config = literal.contains(' ') && literal.contains("config.toml");
                if names_config && !name.ends_with("/config_edit.rs") {
                    assert!(
                        !shown.contains("config.toml"),
                        "{name} : « {literal} » nomme config.toml dans la fenêtre"
                    );
                }
            }
        }
    }
    assert!(checked > 50, "trop peu de messages lus : {checked}");
}

/// Vrai si le texte contient « riotdroid » suivi d'une commande en minuscules.
fn has_command(text: &str) -> bool {
    text.match_indices("riotdroid ").any(|(at, _)| {
        text[at + "riotdroid ".len()..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_lowercase())
    })
}

/// Les textes entre guillemets d'une ligne de code, guillemets échappés défaits.
fn literals(line: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut text = String::new();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    if let Some(next) = chars.next() {
                        text.push(next);
                    }
                }
                '"' => break,
                _ => text.push(c),
            }
        }
        found.push(text);
    }
    found
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}
