//! Fichiers OBS de RiotDroid (collection de scènes et profil) et choix de
//! l'utilisateur (collection et profil qu'ouvrira son OBS), noté avant le
//! lancement de l'instance RiotDroid et remis après sa fermeture.

use crate::runner::CommandRunner;
use anyhow::Context;
use directories::BaseDirs;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Nom de la collection de scènes de RiotDroid.
pub const COLLECTION: &str = "RiotDroid";
/// Nom du profil OBS de RiotDroid.
pub const PROFILE: &str = "RiotDroid";
/// Scène unique de la collection.
pub const SCENE: &str = "RiotDroid Caméra";
/// Source de capture de l'écran principal.
pub const SCREEN_INPUT: &str = "Écran (RiotDroid)";
/// Clés de `[Basic]` qui disent quelle collection et quel profil OBS ouvrira.
pub const BASIC_KEYS: [&str; 4] = [
    "SceneCollection",
    "SceneCollectionFile",
    "Profile",
    "ProfileDir",
];

/// Fichiers de config d'OBS où sont notés la collection et le profil courants :
/// `user.ini` (OBS ≥ 31) et `global.ini` (OBS plus ancien).
const CHOICE_FILES: [&str; 2] = ["user.ini", "global.ini"];

/// Script PowerShell (constant, rien n'y est collé) qui affiche le nom
/// Windows de l'écran principal, par exemple `\\.\DISPLAY1`.
pub const MONITOR_SCRIPT: &str = "Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.Screen]::PrimaryScreen.DeviceName";

/// Choix de l'utilisateur noté dans un fichier : (clé, valeur ; `None` = clé absente).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserChoice {
    pub file: PathBuf,
    pub values: Vec<(String, Option<String>)>,
}

/// Dossier de config d'OBS : `%APPDATA%\obs-studio` sous Windows.
pub fn obs_config_dir() -> Option<PathBuf> {
    BaseDirs::new().map(|d| d.config_dir().join("obs-studio"))
}

/// Nom Windows de l'écran principal (`\\.\DISPLAY1`), réglage `monitor_id` de
/// `monitor_capture`. Erreur, code ≠ 0 ou sortie vide → `None`.
pub fn primary_monitor_id(r: &dyn CommandRunner) -> Option<String> {
    let args: [&OsStr; 5] = [
        OsStr::new("-NoProfile"),
        OsStr::new("-ExecutionPolicy"),
        OsStr::new("Bypass"),
        OsStr::new("-Command"),
        OsStr::new(MONITOR_SCRIPT),
    ];
    let o = r.run(Path::new("powershell"), &args, &[]).ok()?;
    if o.status != 0 {
        return None;
    }
    o.stdout
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(str::to_string)
}

/// Collection de scènes « RiotDroid » : une scène qui montre l'écran principal,
/// mis à l'échelle dans le canevas 1920×1080. Sans clé `version` ni
/// `resolution`, OBS lit les positions en pixels (mode absolu).
/// `monitor_id` : écran capturé (`None` → réglages vides).
pub fn collection_json(monitor_id: Option<&str>) -> String {
    let screen_settings = match monitor_id {
        Some(id) => serde_json::json!({ "monitor_id": id }),
        None => serde_json::json!({}),
    };
    serde_json::json!({
        "name": COLLECTION,
        "current_scene": SCENE,
        "current_program_scene": SCENE,
        "scene_order": [{ "name": SCENE }],
        "sources": [
            {
                "id": "monitor_capture",
                "versioned_id": "monitor_capture",
                "name": SCREEN_INPUT,
                "settings": screen_settings
            },
            {
                "id": "scene",
                "versioned_id": "scene",
                "name": SCENE,
                "settings": {
                    "id_counter": 1,
                    "custom_size": false,
                    "items": [{
                        "name": SCREEN_INPUT,
                        "id": 1,
                        "visible": true,
                        "locked": false,
                        "pos": { "x": 0.0, "y": 0.0 },
                        "scale": { "x": 1.0, "y": 1.0 },
                        "rot": 0.0,
                        "align": 5,
                        "bounds_type": 2,
                        "bounds_align": 0,
                        "bounds": { "x": 1920.0, "y": 1080.0 }
                    }]
                }
            }
        ],
        "groups": [],
        "transitions": []
    })
    .to_string()
}

/// Profil « RiotDroid » : canevas 1920×1080, sortie 1280×720, 30 i/s.
pub fn profile_ini() -> String {
    [
        "[General]",
        "Name=RiotDroid",
        "",
        "[Video]",
        "BaseCX=1920",
        "BaseCY=1080",
        "OutputCX=1280",
        "OutputCY=720",
        "FPSType=0",
        "FPSCommon=30",
    ]
    .iter()
    .map(|l| format!("{l}\r\n"))
    .collect()
}

/// Écrit (à chaque lancement) `basic/scenes/RiotDroid.json` et
/// `basic/profiles/RiotDroid/basic.ini` dans le dossier de config d'OBS.
pub fn write_riotdroid_files(obs_dir: &Path, monitor_id: Option<&str>) -> anyhow::Result<()> {
    let scenes = obs_dir.join("basic").join("scenes");
    let profile = obs_dir.join("basic").join("profiles").join(PROFILE);
    for dir in [&scenes, &profile] {
        std::fs::create_dir_all(dir)
            .with_context(|| format!("Impossible de créer le dossier {}", dir.display()))?;
    }
    let files = [
        (
            scenes.join(format!("{COLLECTION}.json")),
            collection_json(monitor_id),
        ),
        (profile.join("basic.ini"), profile_ini()),
    ];
    for (path, text) in files {
        std::fs::write(&path, text)
            .with_context(|| format!("Impossible d'écrire {}", path.display()))?;
    }
    Ok(())
}

/// Sépare une ligne de sa fin de ligne (`\r\n`, `\n` ou rien).
fn split_ending(line: &str) -> (&str, &str) {
    if let Some(body) = line.strip_suffix("\r\n") {
        (body, "\r\n")
    } else if let Some(body) = line.strip_suffix('\n') {
        (body, "\n")
    } else {
        (line, "")
    }
}

/// Nom de section si la ligne est un en-tête `[Nom]`.
fn section_name(body: &str) -> Option<&str> {
    let t = body.trim().trim_start_matches('\u{feff}');
    t.strip_prefix('[')?.strip_suffix(']').map(str::trim)
}

/// (clé, valeur) d'une ligne `clé=valeur` (pas les commentaires).
fn key_value(body: &str) -> Option<(&str, &str)> {
    let t = body.trim_start();
    if t.starts_with(';') || t.starts_with('#') {
        return None;
    }
    let (key, value) = t.split_once('=')?;
    Some((key.trim(), value))
}

/// Valeurs des `keys` dans la section `[Basic]` (première occurrence),
/// dans l'ordre de `keys` ; `None` = clé absente.
pub fn read_basic_keys(ini: &str, keys: &[&str]) -> Vec<(String, Option<String>)> {
    let mut found: Vec<(String, Option<String>)> =
        keys.iter().map(|k| (k.to_string(), None)).collect();
    let mut in_basic = false;
    for line in ini.split_inclusive('\n') {
        let (body, _) = split_ending(line);
        if let Some(name) = section_name(body) {
            in_basic = name == "Basic";
            continue;
        }
        if !in_basic {
            continue;
        }
        if let Some((key, value)) = key_value(body) {
            if let Some((_, slot)) = found.iter_mut().find(|(k, v)| k == key && v.is_none()) {
                *slot = Some(value.to_string());
            }
        }
    }
    found
}

/// Ajoute les clés pas encore écrites à la fin de la section en cours.
fn flush_missing(out: &mut String, missing: &mut Vec<(&str, &str)>, eol: &str) {
    if missing.is_empty() {
        return;
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push_str(eol);
    }
    for (key, value) in missing.drain(..) {
        out.push_str(key);
        out.push('=');
        out.push_str(value);
        out.push_str(eol);
    }
}

/// Remet les `values` dans la section `[Basic]` : `Some` remplace ou ajoute la
/// clé, `None` supprime la clé. Toutes les autres lignes, leur ordre et leurs
/// fins de ligne restent identiques ; une ligne ajoutée prend le style du
/// fichier (CRLF si le fichier en contient, sinon LF).
pub fn restore_basic_keys(ini: &str, values: &[(String, Option<String>)]) -> String {
    let eol = if ini.contains("\r\n") { "\r\n" } else { "\n" };
    let mut missing: Vec<(&str, &str)> = values
        .iter()
        .filter_map(|(k, v)| v.as_deref().map(|v| (k.as_str(), v)))
        .collect();
    let mut out = String::with_capacity(ini.len());
    let mut in_basic = false;
    let mut seen_basic = false;
    for line in ini.split_inclusive('\n') {
        let (body, ending) = split_ending(line);
        if let Some(name) = section_name(body) {
            if in_basic {
                flush_missing(&mut out, &mut missing, eol);
            }
            in_basic = name == "Basic";
            seen_basic |= in_basic;
            out.push_str(line);
            continue;
        }
        if in_basic {
            if let Some((key, current)) = key_value(body) {
                if let Some((_, wanted)) = values.iter().find(|(k, _)| k == key) {
                    missing.retain(|(k, _)| *k != key);
                    match wanted {
                        None => continue,
                        Some(v) if v != current => {
                            out.push_str(key);
                            out.push('=');
                            out.push_str(v);
                            out.push_str(ending);
                            continue;
                        }
                        Some(_) => {}
                    }
                }
            }
        }
        out.push_str(line);
    }
    if in_basic {
        flush_missing(&mut out, &mut missing, eol);
    }
    if !seen_basic && !missing.is_empty() {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(eol);
        }
        out.push_str("[Basic]");
        out.push_str(eol);
        flush_missing(&mut out, &mut missing, eol);
    }
    out
}

/// Note la collection et le profil de l'utilisateur dans `user.ini` et
/// `global.ini`, pour ceux qui existent. Si seul `global.ini` existe, ses
/// valeurs sont aussi notées pour `user.ini` : OBS ≥ 31 le crée au premier
/// lancement en copiant `global.ini`. Si aucun des deux n'existe (OBS jamais
/// lancé), les quatre clés sont notées absentes pour `user.ini` : elles en
/// seront retirées après la fermeture et OBS reprendra ses choix par défaut.
pub fn snapshot_user_choice(obs_dir: &Path) -> Vec<UserChoice> {
    let mut choices = Vec::new();
    for name in CHOICE_FILES {
        let file = obs_dir.join(name);
        match std::fs::read_to_string(&file) {
            Ok(text) => choices.push(UserChoice {
                values: read_basic_keys(&text, &BASIC_KEYS),
                file,
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => eprintln!(
                "⚠ Impossible de lire {} : {e}. La collection et le profil d'OBS ne pourront pas y être remis.",
                file.display()
            ),
        }
    }
    let user = obs_dir.join(CHOICE_FILES[0]);
    let global = obs_dir.join(CHOICE_FILES[1]);
    if !user.exists() {
        if let Some(from_global) = choices.iter().find(|c| c.file == global) {
            let values = from_global.values.clone();
            choices.push(UserChoice { file: user, values });
        } else if !global.exists() {
            let values = BASIC_KEYS.iter().map(|k| (k.to_string(), None)).collect();
            choices.push(UserChoice { file: user, values });
        }
    }
    choices
}

/// Remet la collection et le profil notés. Fichier absent → ignoré (un OBS
/// ancien ne crée pas `user.ini`) ; autre erreur → avertissement, jamais une
/// erreur.
pub fn restore_user_choice(choices: &[UserChoice]) {
    for choice in choices {
        let result = std::fs::read_to_string(&choice.file).and_then(|text| {
            let restored = restore_basic_keys(&text, &choice.values);
            if restored == text {
                Ok(())
            } else {
                std::fs::write(&choice.file, restored)
            }
        });
        match result {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => eprintln!(
                "⚠ Impossible de remettre la collection et le profil d'OBS dans {} : {e}. \
                 Choisissez-les à nouveau dans OBS (menus Collection de scènes et Profil).",
                choice.file.display()
            ),
        }
    }
}
