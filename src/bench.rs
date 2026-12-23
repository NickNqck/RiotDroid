//! Banc d'essai (commande cachée `riotdroid banc`) : copie l'appareil, cherche
//! les applis Android inutiles pour Riot Mobile, et mesure les ouvertures.
//! Il ne touche jamais à l'appareil d'origine : tout se fait sur la copie.

use crate::account_ops;
use crate::accounts::Account;
use crate::app;
use crate::avd::{avd_dir, avd_home};
use crate::chrono::{self, Step};
use crate::config::Config;
use crate::emulator::{adb, serial};
use crate::flow::StartFn;
use crate::hibernate;
use crate::menu::Selection;
use crate::runner::{CommandRunner, Output};
use crate::users;
use anyhow::{bail, Context};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::Child;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Préfixe des applis de Riot : jamais candidates.
const RIOT_PREFIX: &str = "com.riotgames";

/// Services Google : protégés, essayés à part.
const GOOGLE: [&str; 2] = ["com.google.android.gms", "com.google.android.gsf"];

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

/// Dit si Riot Mobile s'est ouvert d'après le logcat : `None` si on ne sait pas
/// encore. Seul un plantage de Riot Mobile lui-même compte : d'autres applis
/// plantent aussi quand on en désactive.
pub fn app_ready(logcat: &str) -> Option<bool> {
    let crashed = logcat.lines().any(|l| {
        (l.contains("Process: ") || l.contains("ANR in ") || l.contains(">>> "))
            && l.contains(RIOT_PREFIX)
    });
    if crashed {
        return Some(false);
    }
    logcat.contains("Foundation is now running").then_some(true)
}

/// Médiane d'une liste de durées (en millisecondes).
pub fn median(mut values: Vec<u64>) -> Option<u64> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable();
    Some(values[values.len() / 2])
}

/// Refuse le banc tant qu'un RiotDroid est ouvert, ou qu'un émulateur tourne : la
/// copie d'un appareil allumé serait incohérente.
pub fn ensure_closed(open: bool, emulator: bool) -> anyhow::Result<()> {
    if open || emulator {
        bail!("Ferme RiotDroid et sa fenêtre des comptes avant le banc d'essai.");
    }
    Ok(())
}

/// Nom de la copie de l'appareil.
pub fn copy_name(cfg: &Config) -> String {
    format!("{}-banc", cfg.avd_name)
}

/// La configuration de la copie, veille permise.
fn copy_config(cfg: &Config) -> Config {
    Config {
        avd_name: copy_name(cfg),
        veille: true,
        ..cfg.clone()
    }
}

/// La copie déjà faite, ou une nouvelle.
pub fn ensure_copy(cfg: &Config) -> anyhow::Result<Config> {
    let copy = copy_config(cfg);
    // Écrit en dernier : présent, la copie est complète.
    if ini_path(&copy).is_file() {
        return Ok(copy);
    }
    copy_device(cfg)
}

fn ini_path(cfg: &Config) -> PathBuf {
    avd_home(cfg).join(format!("{}.ini", cfg.avd_name))
}

/// Copie l'appareil vers `<nom>-banc` et rend sa configuration. L'appareil d'origine
/// n'est que lu. Les disques de l'émulateur citent le chemin de l'original : il est
/// corrigé dans la copie, sinon elle lirait l'original.
pub fn copy_device(cfg: &Config) -> anyhow::Result<Config> {
    let copy = copy_config(cfg);
    let ini =
        std::fs::read_to_string(ini_path(cfg)).context("Fichier de l'appareil introuvable")?;
    remove_copy(cfg)?;
    let (src, dst) = (avd_dir(cfg), avd_dir(&copy));
    copy_dir(&src, &dst)?;
    let (from, to) = (
        format!("{}.avd", cfg.avd_name),
        format!("{}.avd", copy.avd_name),
    );
    for entry in std::fs::read_dir(&dst)? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "qcow2") {
            rebase(&path, &from, &to)?;
        }
    }
    let config_ini = dst.join("config.ini");
    if let Ok(text) = std::fs::read_to_string(&config_ini) {
        let text = map_lines(&text, |l| {
            l.starts_with("AvdId=")
                .then(|| format!("AvdId={}", copy.avd_name))
        });
        std::fs::write(&config_ini, text)?;
    }
    let fixed = map_lines(&ini, |l| {
        if l.starts_with("path=") {
            Some(format!("path={}", dst.display()))
        } else {
            l.starts_with("path.rel=")
                .then(|| format!("path.rel=avd/{to}"))
        }
    });
    std::fs::write(ini_path(&copy), fixed)?;
    Ok(copy)
}

fn map_lines(text: &str, change: impl Fn(&str) -> Option<String>) -> String {
    text.lines()
        .map(|l| change(l).unwrap_or_else(|| l.to_string()) + "\n")
        .collect()
}

/// Remplace `from` par `to` dans le chemin du disque de base d'un fichier qcow2.
/// Le nouveau chemin est écrit à la fin du premier bloc, seulement s'il est vide.
fn rebase(path: &Path, from: &str, to: &str) -> anyhow::Result<()> {
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)?;
    let mut head = [0u8; 24];
    if file.read_exact(&mut head).is_err() || &head[..4] != b"QFI\xfb" {
        return Ok(());
    }
    let offset = u64::from_be_bytes(head[8..16].try_into()?);
    let size = u32::from_be_bytes(head[16..20].try_into()?);
    let cluster = 1u64 << u32::from_be_bytes(head[20..24].try_into()?).min(21);
    if offset == 0 || size == 0 {
        return Ok(());
    }
    let unreadable = || format!("Disque virtuel inattendu : {}", path.display());
    if size > 1023 || offset + u64::from(size) > cluster {
        bail!(unreadable());
    }
    let mut name = vec![0; size as usize];
    file.seek(SeekFrom::Start(offset))?;
    file.read_exact(&mut name)?;
    let name = String::from_utf8(name).with_context(unreadable)?;
    if !name.contains(from) {
        return Ok(());
    }
    let new = name.replace(from, to);
    let place = cluster - new.len() as u64;
    let mut room = vec![0; new.len()];
    file.seek(SeekFrom::Start(place))?;
    file.read_exact(&mut room)?;
    if place < offset + u64::from(size) || room.iter().any(|b| *b != 0) {
        bail!(unreadable());
    }
    file.seek(SeekFrom::Start(place))?;
    file.write_all(new.as_bytes())?;
    file.seek(SeekFrom::Start(8))?;
    file.write_all(&place.to_be_bytes())?;
    file.write_all(&(new.len() as u32).to_be_bytes())?;
    Ok(())
}

/// Supprime la copie du banc ; l'appareil d'origine n'est jamais touché.
pub fn remove_copy(cfg: &Config) -> anyhow::Result<()> {
    let copy = copy_config(cfg);
    let gone = |r: std::io::Result<()>| match r {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(e).context("Impossible de supprimer la copie du banc")
        }
        _ => Ok(()),
    };
    gone(std::fs::remove_file(ini_path(&copy)))?;
    gone(std::fs::remove_dir_all(avd_dir(&copy)))
}

/// Sans ce que l'émulateur refait lui-même ou qui n'appartient qu'à l'original :
/// verrous, instantanés, marque de veille, `hardware-qemu.ini` (chemins des disques).
fn copy_dir(src: &Path, dst: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src).with_context(|| format!("Lecture de {}", src.display()))? {
        let entry = entry?;
        let name = entry.file_name();
        let text = name.to_string_lossy();
        if text.ends_with(".lock")
            || ["snapshots", "veille.toml", "hardware-qemu.ini"].contains(&&*text)
        {
            continue;
        }
        let target = dst.join(&name);
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)
                .with_context(|| format!("Copie de {}", entry.path().display()))?;
        }
    }
    Ok(())
}

/// Riot Mobile doit s'ouvrir en moins de 15 s : au-delà, il annonce une absence
/// d'Internet.
pub const READY_WITHIN: Duration = Duration::from_secs(15);
/// Limite de repli quand le PC est trop lent, même sans rien désactiver.
const READY_AT_WORST: Duration = Duration::from_secs(30);
/// Android écrit la liste des applis désactivées jusqu'à 10 s après la commande.
const SETTLE: Duration = Duration::from_secs(12);
/// Android figé après une reprise ne se voit qu'au bout d'une vingtaine de secondes.
const ALIVE_AFTER: Duration = Duration::from_secs(60);
const READY_POLL: Duration = Duration::from_millis(250);

/// Une ouverture réussie sur la copie.
pub struct Opening {
    /// L'émulateur, à arrêter avec `Bench::close`.
    pub child: Option<Child>,
    /// Durée totale, Riot Mobile prêt.
    pub total: Duration,
    /// Durée du lancement de Riot Mobile seul.
    pub app: Duration,
    /// Reprise de veille, et non démarrage à froid.
    pub resumed: bool,
    /// Durée de chaque étape.
    pub steps: String,
}

/// Ouvre le compte sur la copie, par le même chemin que RiotDroid.
pub struct Bench<'a> {
    pub r: &'a dyn CommandRunner,
    pub start: &'a StartFn<'a>,
    pub sleep: &'a dyn Fn(Duration),
    /// Registre des comptes, seulement lu.
    pub registry: &'a Path,
    pub account: &'a Account,
    /// Délai d'ouverture de Riot Mobile pendant la recherche (`READY_WITHIN`).
    pub ready_within: Duration,
    /// Heure limite de la recherche ; les essais faits sont gardés.
    pub until: Option<Instant>,
}

impl Bench<'_> {
    fn shell(&self, cfg: &Config, script: &str) -> anyhow::Result<Output> {
        adb(self.r, cfg, &["-s", &serial(cfg), "shell", script])
    }

    /// Ouvre le compte ; `Ok(None)` si Riot Mobile ne s'ouvre pas en `within`
    /// après son lancement, ou plante. Un échec ne laisse aucun émulateur.
    pub fn open(&self, cfg: &Config, within: Duration) -> anyhow::Result<Option<Opening>> {
        chrono::reset();
        let resumed = hibernate::ready(cfg);
        let begin = Instant::now();
        let child = (self.start)(self.r, cfg)?;
        // Une reprise ratée finit par un démarrage à froid.
        let resumed = resumed && hibernate::kept(cfg);
        chrono::mark(Step::Emulator);
        let app = self.open_account(cfg, resumed, within);
        let total = begin.elapsed();
        let steps = chrono::text(&chrono::finish());
        match app {
            Ok(Some(app)) => Ok(Some(Opening {
                child,
                total,
                app,
                resumed,
                steps,
            })),
            other => {
                self.close(cfg, child, false);
                other.map(|_| None)
            }
        }
    }

    fn open_account(
        &self,
        cfg: &Config,
        resumed: bool,
        within: Duration,
    ) -> anyhow::Result<Option<Duration>> {
        let no_shortcut = |_: &str| -> anyhow::Result<PathBuf> { bail!("Aucun raccourci ici.") };
        let sel = Selection::Existing(self.account.clone());
        account_ops::enter(self.r, cfg, self.registry, &sel, &no_shortcut)?;
        // Repris avec Android, Riot Mobile tourne déjà : il ne se relance pas et
        // n'écrit donc rien de nouveau au journal.
        let alive = resumed
            && !self
                .shell(cfg, &format!("pidof {}", cfg.package))?
                .stdout
                .trim()
                .is_empty();
        // Le journal d'avant dirait que Riot Mobile est déjà prêt.
        let o = self.shell(cfg, "logcat -c")?;
        if o.status != 0 {
            bail!(
                "Le journal d'Android n'a pas pu être vidé : {}",
                o.stderr.trim()
            );
        }
        app::launch_as(self.r, cfg, self.account.user, &|| false)?;
        let launched = Instant::now();
        loop {
            let ready = match app_ready(&self.shell(cfg, "logcat -d")?.stdout) {
                None if alive => self.in_front(cfg)?.then_some(true),
                other => other,
            };
            match ready {
                Some(true) => return Ok(Some(launched.elapsed())),
                Some(false) => return Ok(None),
                None if launched.elapsed() >= within => return Ok(None),
                None => (self.sleep)(READY_POLL),
            }
        }
    }

    /// Vrai si Riot Mobile est l'appli affichée.
    fn in_front(&self, cfg: &Config) -> anyhow::Result<bool> {
        let o = self.shell(cfg, "dumpsys activity activities")?;
        Ok(o.stdout
            .lines()
            .any(|l| l.contains("ResumedActivity") && l.contains(&cfg.package)))
    }

    /// Arrête la copie, mise en veille si `keep`. Rend vrai si elle peut être reprise.
    pub fn close(&self, cfg: &Config, child: Option<Child>, keep: bool) -> bool {
        match child {
            Some(mut child) => hibernate::close(self.r, cfg, &mut child, keep),
            None => false,
        }
    }

    /// Ouvre `times` fois et rend chaque ouverture. En veille (`cold` faux), une
    /// première ouverture, non comptée, prépare l'instantané.
    pub fn measure(
        &self,
        cfg: &Config,
        times: u32,
        cold: bool,
        say: &dyn Fn(&str),
    ) -> anyhow::Result<Vec<Opening>> {
        let cfg = Config {
            veille: !cold,
            ..cfg.clone()
        };
        if !cold && !hibernate::allowed(&cfg) {
            bail!(
                "La mise en veille n'est pas possible : il faut l'affichage par la carte \
                 graphique (gpu = \"host\") et l'émulateur 37.3.10 au moins (« riotdroid setup » \
                 le met à jour)."
            );
        }
        let mut openings = Vec::new();
        let first = if cold { 1 } else { 0 };
        for n in first..=times {
            let mut o = self
                .open(&cfg, Duration::from_secs(60))?
                .with_context(|| format!("Ouverture {n} : Riot Mobile ne s'est pas ouvert."))?;
            let child = o.child.take();
            let kept = self.close(&cfg, child, !cold);
            if !cold && !kept {
                bail!("Ouverture {n} : Android n'a pas pu être mis en veille.");
            }
            let kind = if o.resumed { "reprise" } else { "à froid" };
            say(&format!(
                "Ouverture {n} ({kind}) : {} ms, dont Riot Mobile {} ms [{}]",
                o.total.as_millis(),
                o.app.as_millis(),
                o.steps
            ));
            if n == 0 {
                continue;
            }
            if o.resumed == cold {
                bail!("Ouverture {n} : {kind}, ce n'est pas ce qui est mesuré.");
            }
            openings.push(o);
        }
        Ok(openings)
    }

    /// Règle la copie pour que seules les applis `off`, parmi `all`, soient
    /// désactivées, pour le propriétaire et pour le compte.
    fn set_apps(&self, cfg: &Config, all: &[String], off: &[String]) -> anyhow::Result<()> {
        users::prepare(self.r, cfg)?;
        let on: Vec<&str> = all
            .iter()
            .filter(|p| !off.contains(p))
            .map(String::as_str)
            .collect();
        let off: Vec<&str> = off.iter().map(String::as_str).collect();
        for (command, list) in [("enable", on), ("disable-user", off)] {
            // Une seule commande adb par lot : sa longueur est limitée sous Windows.
            for part in list.chunks(100) {
                let script = format!(
                    "for p in {}; do for u in 0 {}; do pm {command} --user $u $p; done; done",
                    part.join(" "),
                    self.account.user
                );
                self.shell(cfg, &script)?;
            }
        }
        (self.sleep)(SETTLE);
        Ok(())
    }

    /// Désactive `off`, redémarre à froid, ouvre le compte : vrai si Riot Mobile
    /// s'ouvre comme il faut. Une copie qui ne démarre plus est refaite.
    pub fn works(
        &self,
        real: &Config,
        all: &[String],
        off: &[String],
        within: Duration,
    ) -> anyhow::Result<bool> {
        if self.until.is_some_and(|until| Instant::now() >= until) {
            bail!("Temps écoulé : relance la recherche, elle reprendra ici.");
        }
        let cold = |cfg: Config| Config {
            veille: false,
            ..cfg
        };
        let mut cfg = cold(ensure_copy(real)?);
        let child = match (self.start)(self.r, &cfg) {
            Ok(child) => child,
            Err(_) => {
                cfg = cold(copy_device(real)?);
                (self.start)(self.r, &cfg)?
            }
        };
        let set = self.set_apps(&cfg, all, off);
        self.close(&cfg, child, false);
        set?;
        match self.open(&cfg, within) {
            Ok(Some(mut o)) => {
                let child = o.child.take();
                self.close(&cfg, child, false);
                Ok(true)
            }
            // Android qui ne démarre plus, ou un compte qui ne s'ouvre plus : ces
            // applis sont nécessaires.
            Ok(None) | Err(_) => Ok(false),
        }
    }

    /// Cherche les applis inutiles, en notant chaque essai dans `journal`. À la fin,
    /// la copie est réglée sur la liste trouvée, pour l'essayer à la main.
    pub fn lighten(
        &self,
        real: &Config,
        journal: &Path,
        say: &dyn Fn(&str),
    ) -> anyhow::Result<Found> {
        let cfg = Config {
            veille: false,
            ..copy_device(real)?
        };
        let child = (self.start)(self.r, &cfg)?;
        let listed = self.shell(&cfg, "pm list packages -s -e --user 0");
        self.close(&cfg, child, false);
        let all = candidates(&listed?.stdout);
        if all.is_empty() {
            bail!("Aucune appli à essayer : la liste d'Android est vide.");
        }
        say(&format!("{} applis à essayer.", all.len()));
        let mut journal = Journal::open(journal)?;
        // Un PC lent ou un raté isolé ne doit pas arrêter toute la recherche.
        let mut within = self.ready_within;
        let mut opens = false;
        for try_within in [within, within, READY_AT_WORST] {
            within = try_within;
            opens = self.works(real, &all, &[], within)?;
            if opens {
                break;
            }
        }
        if !opens {
            bail!(
                "Riot Mobile ne s'ouvre pas en {} s avant même de désactiver une appli.",
                within.as_secs()
            );
        }
        say(&format!(
            "Sans rien désactiver, Riot Mobile s'ouvre en moins de {} s : c'est la limite des essais.",
            within.as_secs()
        ));
        let mut tries = 0;
        let mut works = |off: &[String]| {
            journal.check(off, &mut |off| {
                tries += 1;
                // Raté deux fois de suite : ce n'est pas un hasard.
                let ok =
                    self.works(real, &all, off, within)? || self.works(real, &all, off, within)?;
                say(&format!(
                    "Essai {tries} : {} applis désactivées, Riot Mobile {}.",
                    off.len(),
                    if ok { "s'ouvre" } else { "ne s'ouvre pas" }
                ));
                Ok(ok)
            })
        };
        let needed = needed(&all, &mut works)?;
        let useless: Vec<String> = all
            .iter()
            .filter(|p| !needed.contains(p))
            .cloned()
            .collect();
        // Services Google : essayés à part et gardés par défaut (notifications).
        let google: Vec<String> = GOOGLE.map(str::to_string).to_vec();
        let mut without_google = useless.clone();
        without_google.extend(google.clone());
        let mut everything = all.clone();
        everything.extend(google);
        let google_needed = !journal.check(&without_google, &mut |off| {
            self.works(real, &everything, off, within)
        })?;
        // Dernier réglage : la liste trouvée, services Google rétablis.
        if !self.works(real, &everything, &useless, within)? {
            bail!("La liste trouvée ne passe pas un second essai : relance la recherche.");
        }
        Ok(Found {
            useless,
            needed,
            google_needed,
        })
    }

    /// L'heure d'Android et celle du PC, en secondes. Un Android figé ne répond pas :
    /// la lecture est bornée.
    fn clocks(&self, cfg: &Config) -> anyhow::Result<(i64, i64)> {
        let serial = serial(cfg);
        let args = ["-s", &serial, "shell", "date +%s"].map(OsStr::new);
        let path = crate::sdk::SdkPaths::new(&cfg.sdk_dir).adb;
        let o = self
            .r
            .run_within(&path, &args, &[], Duration::from_secs(10))?
            .context("ÉCHEC : Android ne répond plus après la reprise.")?;
        let android = o
            .stdout
            .trim()
            .parse()
            .context("Heure d'Android illisible")?;
        let pc = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64;
        Ok((android, pc))
    }

    /// Suit l'heure d'Android pendant une minute après une ouverture : `None` s'il
    /// avance normalement, sinon ce qui a été vu.
    pub fn frozen(&self, cfg: &Config) -> Option<String> {
        let (android, pc) = match self.clocks(cfg) {
            Ok(clocks) => clocks,
            Err(e) => return Some(format!("{e:#}")),
        };
        for _ in 0..6 {
            (self.sleep)(ALIVE_AFTER / 6);
            match self.clocks(cfg) {
                Ok((a, p)) if hibernate::keeps_time(android, a, pc, p) => {}
                Ok((a, p)) => {
                    return Some(format!(
                        "{} s passées sur le PC, {} s dans Android",
                        p - pc,
                        a - android
                    ))
                }
                Err(e) => return Some(format!("{e:#}")),
            }
        }
        None
    }

    /// Essais de sûreté de la veille : ce qui est fait dans une session survit à
    /// une fermeture normale, puis à un arrêt brutal après une reprise.
    pub fn safety(
        &self,
        cfg: &Config,
        kill: &dyn Fn(&mut Child),
        say: &dyn Fn(&str),
    ) -> anyhow::Result<()> {
        if !hibernate::allowed(cfg) {
            bail!("La mise en veille n'est pas possible avec ces réglages ou cet émulateur.");
        }
        let open = |resumed: bool| -> anyhow::Result<Option<Child>> {
            let mut o = self
                .open(cfg, Duration::from_secs(60))?
                .context("Riot Mobile ne s'est pas ouvert.")?;
            let child = o.child.take();
            if o.resumed != resumed {
                self.close(cfg, child, false);
                bail!(
                    "Android devait {}.",
                    if resumed {
                        "reprendre sa veille"
                    } else {
                        "démarrer à froid"
                    }
                );
            }
            Ok(child)
        };
        let has = |file: &str| -> anyhow::Result<bool> {
            let o = self.shell(cfg, &format!("cat /data/local/tmp/{file}"))?;
            Ok(o.stdout.trim() == file)
        };
        let write = |file: &str| -> anyhow::Result<()> {
            self.shell(
                cfg,
                &format!("echo {file} > /data/local/tmp/{file} && sync"),
            )?;
            if !has(file)? {
                bail!("Le fichier d'essai n'a pas pu être écrit.");
            }
            Ok(())
        };
        // Premier départ à froid, même après une mesure.
        hibernate::unseal(cfg);
        let child = open(false)?;
        let done = write("banc-1");
        let kept = self.close(cfg, child, done.is_ok());
        done?;
        if !kept {
            bail!("Android n'a pas pu être mis en veille.");
        }
        say("1. Fermeture et mise en veille : réussi.");

        let mut child = open(true)?;
        let checks = (|| {
            if !has("banc-1")? {
                bail!("ÉCHEC : le fichier d'avant la veille a disparu.");
            }
            // Figé, Android répond encore quelques secondes : il faut attendre.
            let (android, pc) = self.clocks(cfg)?;
            if let Some(seen) = self.frozen(cfg) {
                bail!("ÉCHEC : Android se fige après la reprise ({seen}).");
            }
            say(&format!(
                "2. Reprise : fichier gardé, Android avance normalement ; son heure est \
                 décalée de {} s.",
                (pc - android).abs()
            ));
            write("banc-2")
        })();
        if let Err(e) = checks {
            self.close(cfg, child, false);
            return Err(e);
        }
        if let Some(child) = child.as_mut() {
            kill(child);
        }

        let child = open(false)?;
        let kept = has("banc-1").and_then(|a| Ok(a && has("banc-2")?));
        let _ = self.shell(cfg, "rm -f /data/local/tmp/banc-1 /data/local/tmp/banc-2");
        self.close(cfg, child, false);
        if !kept? {
            bail!("ÉCHEC : ce qui a été fait après la reprise est perdu après un arrêt brutal.");
        }
        say("3. Arrêt brutal après une reprise : démarrage à froid, rien de perdu.");
        Ok(())
    }
}

/// Ce que `Bench::lighten` a trouvé.
pub struct Found {
    /// Applis désactivables.
    pub useless: Vec<String>,
    /// Applis sans lesquelles Riot Mobile ne s'ouvre pas.
    pub needed: Vec<String>,
    /// Riot Mobile ne s'ouvre pas sans les services Google.
    pub google_needed: bool,
}
