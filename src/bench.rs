//! Banc d'essai (commande cachée `riotdroid banc`) : copie l'appareil, cherche
//! les applis Android inutiles pour Riot Mobile, et mesure les ouvertures.
//! Il ne touche jamais à l'appareil d'origine : tout se fait sur la copie.

use crate::avd::{avd_dir, avd_home};
use crate::config::Config;
use crate::emulator::{adb, serial};
use crate::runner::CommandRunner;
use anyhow::{bail, Context};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Préfixe des applis de Riot : jamais candidates.
const RIOT_PREFIX: &str = "com.riotgames";

/// Applis protégées (la spec) : on ne les désactive jamais. Une entrée protège
/// aussi ses sous-paquets (`com.android.chrome` protège `com.android.chrome.x`).
pub const PROTECTED: &[&str] = &[
    "android",
    "com.android.systemui",
    "com.android.settings",
    "com.android.providers.settings",
    "com.android.webview",
    "com.google.android.webview",
    "com.android.chrome",
    "com.android.inputmethod",
    "com.google.android.inputmethod",
    "com.android.permissioncontroller",
    "com.google.android.permissioncontroller",
    "com.android.packageinstaller",
    "com.google.android.packageinstaller",
    "com.android.shell",
    "com.android.networkstack",
    "com.google.android.networkstack",
    "com.google.android.gms",
    "com.google.android.gsf",
];

/// Vrai si l'appli ne doit jamais être désactivée.
pub fn protected(package: &str) -> bool {
    package.starts_with(RIOT_PREFIX)
        || PROTECTED
            .iter()
            .any(|p| package == *p || package.starts_with(&format!("{p}.")))
}

/// Les applis qu'on peut tester : celles listées par `pm list packages`, hors protégées.
pub fn candidates(pm_list: &str) -> Vec<String> {
    pm_list
        .lines()
        .filter_map(|l| l.trim().strip_prefix("package:"))
        .filter(|p| !protected(p))
        .map(str::to_string)
        .collect()
}

/// Trouve les applis nécessaires parmi `all`. `works` reçoit une liste à
/// désactiver et dit si Riot Mobile s'ouvre encore ; une liste qui marche reste
/// désactivée pour les suivantes.
pub fn needed(
    all: &[String],
    works: &mut dyn FnMut(&[String]) -> anyhow::Result<bool>,
) -> anyhow::Result<Vec<String>> {
    let mut off = Vec::new();
    let mut kept = Vec::new();
    search(all, &mut off, &mut kept, works)?;
    Ok(kept)
}

fn search(
    group: &[String],
    off: &mut Vec<String>,
    kept: &mut Vec<String>,
    works: &mut dyn FnMut(&[String]) -> anyhow::Result<bool>,
) -> anyhow::Result<()> {
    if group.is_empty() {
        return Ok(());
    }
    let mut trial = off.clone();
    trial.extend(group.iter().cloned());
    if works(&trial)? {
        *off = trial;
        return Ok(());
    }
    if group.len() == 1 {
        kept.push(group[0].clone());
        return Ok(());
    }
    let (first, second) = group.split_at(group.len() / 2);
    search(first, off, kept, works)?;
    search(second, off, kept, works)
}

/// Résultats déjà obtenus, gardés dans `banc.csv` : une interruption ne refait rien.
pub struct Journal {
    path: PathBuf,
    known: HashMap<String, bool>,
}

impl Journal {
    pub fn open(path: &Path) -> anyhow::Result<Journal> {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let known = text
            .lines()
            .filter_map(|line| {
                let (verdict, apps) = line.split_once(',')?;
                Some((apps.to_string(), verdict == "ok"))
            })
            .collect();
        Ok(Journal {
            path: path.to_path_buf(),
            known,
        })
    }

    /// Le résultat de `list`, mesuré une seule fois ; le résultat est écrit tout de suite.
    pub fn check(
        &mut self,
        list: &[String],
        works: &mut dyn FnMut(&[String]) -> anyhow::Result<bool>,
    ) -> anyhow::Result<bool> {
        let key = list.join(" ");
        if let Some(v) = self.known.get(&key) {
            return Ok(*v);
        }
        let v = works(list)?;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .with_context(|| format!("Impossible d'écrire {}", self.path.display()))?;
        writeln!(file, "{},{key}", if v { "ok" } else { "ko" })?;
        self.known.insert(key, v);
        Ok(v)
    }
}

/// Dit si Riot Mobile s'est ouvert d'après le logcat : `None` si on ne sait pas encore.
pub fn app_ready(logcat: &str) -> Option<bool> {
    if logcat.contains("Foundation is now running") {
        return Some(true);
    }
    if logcat.contains("FATAL EXCEPTION") && logcat.contains(RIOT_PREFIX) {
        return Some(false);
    }
    None
}

/// Médiane d'une liste de durées (en millisecondes).
pub fn median(mut values: Vec<u64>) -> Option<u64> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable();
    Some(values[values.len() / 2])
}

/// Refuse le banc tant qu'un RiotDroid est ouvert.
pub fn ensure_closed(open: bool) -> anyhow::Result<()> {
    if open {
        bail!("Ferme RiotDroid avant le banc d'essai.");
    }
    Ok(())
}

/// Nom de la copie de l'appareil.
pub fn copy_name(cfg: &Config) -> String {
    format!("{}-banc", cfg.avd_name)
}

/// Copie l'appareil vers `<nom>-banc` et rend sa configuration. L'appareil d'origine
/// n'est que lu.
pub fn copy_device(cfg: &Config) -> anyhow::Result<Config> {
    let copy = copy_name(cfg);
    let home = avd_home(cfg);
    let dst_dir = home.join(format!("{copy}.avd"));
    if dst_dir.exists() {
        std::fs::remove_dir_all(&dst_dir)
            .with_context(|| format!("Impossible de remplacer {}", dst_dir.display()))?;
    }
    copy_dir(&avd_dir(cfg), &dst_dir)?;
    let ini = std::fs::read_to_string(home.join(format!("{}.ini", cfg.avd_name)))
        .context("Fichier de l'appareil introuvable")?;
    let fixed: String = ini
        .lines()
        .map(|l| {
            if l.starts_with("path=") {
                format!("path={}\n", dst_dir.display())
            } else if l.starts_with("path.rel=") {
                format!("path.rel=avd/{copy}.avd\n")
            } else {
                format!("{l}\n")
            }
        })
        .collect();
    std::fs::write(home.join(format!("{copy}.ini")), fixed)?;
    let config_ini = dst_dir.join("config.ini");
    if let Ok(text) = std::fs::read_to_string(&config_ini) {
        let text: String = text
            .lines()
            .map(|l| {
                if l.starts_with("AvdId=") {
                    format!("AvdId={copy}\n")
                } else {
                    format!("{l}\n")
                }
            })
            .collect();
        std::fs::write(&config_ini, text)?;
    }
    Ok(Config {
        avd_name: copy,
        ..cfg.clone()
    })
}

/// Supprime la copie du banc ; l'appareil d'origine n'est jamais touché.
pub fn remove_copy(cfg: &Config) -> anyhow::Result<()> {
    let copy = copy_name(cfg);
    let home = avd_home(cfg);
    let _ = std::fs::remove_file(home.join(format!("{copy}.ini")));
    match std::fs::remove_dir_all(home.join(format!("{copy}.avd"))) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e).context("Impossible de supprimer la copie du banc"),
    }
}

fn copy_dir(src: &Path, dst: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src).with_context(|| format!("Lecture de {}", src.display()))? {
        let entry = entry?;
        let target = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// Désactive `list` sur l'appareil (la copie), lance Riot Mobile et attend son verdict
/// pendant au plus `within`. Les applis sont réactivées ensuite.
pub fn trial(
    r: &dyn CommandRunner,
    cfg: &Config,
    list: &[String],
    package: &str,
    within: Duration,
) -> anyhow::Result<bool> {
    let serial = serial(cfg);
    let disable: Vec<String> = list
        .iter()
        .map(|p| format!("pm disable-user --user 0 {p}"))
        .collect();
    adb(r, cfg, &["-s", &serial, "shell", &disable.join("; ")])?;
    adb(
        r,
        cfg,
        &[
            "-s",
            &serial,
            "shell",
            "monkey",
            "-p",
            package,
            "-c",
            "android.intent.category.LAUNCHER",
            "1",
        ],
    )?;
    let deadline = std::time::Instant::now() + within;
    let verdict = loop {
        let log = adb(r, cfg, &["-s", &serial, "shell", "logcat", "-d"])?;
        if let Some(v) = app_ready(&log.stdout) {
            break v;
        }
        if std::time::Instant::now() >= deadline {
            break false;
        }
        std::thread::sleep(Duration::from_secs(1));
    };
    let enable: Vec<String> = list.iter().map(|p| format!("pm enable {p}")).collect();
    adb(r, cfg, &["-s", &serial, "shell", &enable.join("; ")])?;
    Ok(verdict)
}

/// Applis actives de l'appareil (`pm list packages -e`).
pub fn enabled_packages(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<Vec<String>> {
    let serial = serial(cfg);
    let o = adb(r, cfg, &["-s", &serial, "shell", "pm list packages -e"])?;
    Ok(candidates(&o.stdout))
}

/// Le journal Android (`logcat -d`) de l'appareil.
pub fn logcat(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<String> {
    let serial = serial(cfg);
    Ok(adb(r, cfg, &["-s", &serial, "shell", "logcat", "-d"])?.stdout)
}
