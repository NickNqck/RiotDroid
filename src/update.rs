//! Mise à jour de RiotDroid : cherche la dernière version publiée, essaie les
//! nouveaux `riotdroid.exe` et `riotdroidw.exe`, puis leur donne la place des
//! anciens.
//!
//! Seuls ces deux programmes changent. Tant que les nouveaux n'ont pas démarré et
//! que `riotdroid.exe` n'a pas lu la même liste de comptes, les anciens ne sont pas
//! touchés ; ils sont gardés ensuite sous les noms `riotdroid.ancien.exe` et
//! `riotdroidw.ancien.exe`. `riotdroid.exe` change en dernier : une coupure entre
//! les deux laisse l'ancienne version annoncée, et la mise à jour est reproposée.

use crate::accounts::Registry;
use crate::camera_install::{system32, system_program, InstallState};
use crate::download::{download_verified_with, Corrupted, Limits};
use crate::installation::installed_dir;
use crate::instance::lock;
use crate::runner::{CommandRunner, Output};
use crate::setup::show_progress;
use crate::shortcut::{detail, WINDOW_PROGRAM};
use anyhow::{anyhow, bail, Context};
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

pub const RELEASES: &str = "https://github.com/NickNqck/RiotDroid/releases";

/// Adresse des versions publiées. Les builds de debug seulement peuvent la
/// remplacer par `RIOTDROID_RELEASES`, pour les essais avec un serveur local.
pub fn releases() -> String {
    // Absent des builds publiés, et non seulement désactivé.
    #[cfg(debug_assertions)]
    if let Ok(url) = std::env::var("RIOTDROID_RELEASES") {
        return url;
    }
    RELEASES.to_string()
}

/// Un des deux programmes installés, et ses noms.
struct Program {
    /// Nom que donne `--version`.
    name: &'static str,
    exe: &'static str,
    /// Téléchargé, pas encore en place.
    new: &'static str,
    /// Remplacé, gardé jusqu'au lancement suivant.
    old: &'static str,
}

const MAIN: Program = Program {
    name: "riotdroid",
    exe: "riotdroid.exe",
    new: "riotdroid.nouveau.exe",
    old: "riotdroid.ancien.exe",
};
/// La fenêtre des comptes.
const WINDOW: Program = Program {
    name: "riotdroidw",
    exe: WINDOW_PROGRAM,
    new: "riotdroidw.nouveau.exe",
    old: "riotdroidw.ancien.exe",
};

/// Version refusée. Le verrou des mises à jour est à côté : `maj.lock`.
const SKIPPED_FILE: &str = "maj.toml";
const ACCOUNTS_FILE: &str = "comptes.toml";
const BACKUPS: &str = "sauvegardes";
/// Clé écrite par l'installateur (`riotdroid.nsi`).
const UNINSTALL_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\RiotDroid";

/// Taille maximale de `version.toml`, en octets.
const MAX_DESCRIPTION: u64 = 4 * 1024;
/// Taille maximale annoncée pour chaque programme (100 Mo).
const MAX_SIZE: u64 = 100_000_000;
/// Durée maximale d'un essai du programme (un antivirus peut l'examiner avant).
const TRIAL_TIMEOUT: Duration = Duration::from_secs(60);
/// Durée pendant laquelle on réessaie quand Windows retient un fichier.
const FILE_WAIT: Duration = Duration::from_secs(3);
const FILE_PAUSE: Duration = Duration::from_millis(100);

/// Version `x.y.z`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

impl FromStr for Version {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> anyhow::Result<Version> {
        let numbers: Option<Vec<u32>> = text.split('.').map(|part| part.parse().ok()).collect();
        if let Some([major, minor, patch]) = numbers.as_deref() {
            let version = Version(*major, *minor, *patch);
            // Une seule écriture par version : ni « +1.0.0 » ni « 01.0.0 ».
            if version.to_string() == text {
                return Ok(version);
            }
        }
        bail!("Version invalide : « {text} »")
    }
}

/// Version de ce programme.
pub fn current() -> Version {
    env!("CARGO_PKG_VERSION")
        .parse()
        .expect("la version de Cargo.toml est de la forme x.y.z")
}

/// Un programme publié.
#[derive(Debug, PartialEq)]
pub struct Asset {
    pub sha256: String,
    pub size: u64,
}

/// Dernière version publiée.
#[derive(Debug, PartialEq)]
pub struct Latest {
    pub version: Version,
    /// `riotdroid.exe`.
    pub main: Asset,
    /// `riotdroidw.exe`.
    pub window: Asset,
}

/// Contenu de `version.toml`, écrit par `installateur/construire.sh`.
#[derive(Deserialize)]
struct Description {
    version: String,
    sha256: String,
    taille: u64,
    fenetre_sha256: String,
    fenetre_taille: u64,
}

/// Lit `<base>/latest/download/version.toml`, en `timeout` au plus pour le tout.
pub fn fetch_latest(base: &str, timeout: Duration) -> anyhow::Result<Latest> {
    let url = format!("{base}/latest/download/version.toml");
    let (sender, receiver) = mpsc::channel();
    // Le délai de reqwest repart à chaque lecture : un serveur au compte-gouttes
    // ferait attendre bien plus longtemps. Le fil est abandonné après le délai.
    thread::spawn(move || sender.send(read_description(&url, timeout)));
    let text = receiver
        .recv_timeout(timeout)
        .map_err(|_| anyhow!("Le serveur des mises à jour ne répond pas"))??;
    parse_description(&text).context("Réponse inattendue du serveur des mises à jour")
}

fn read_description(url: &str, timeout: Duration) -> anyhow::Result<String> {
    let response = reqwest::blocking::Client::builder()
        .timeout(timeout)
        // Une redirection ne peut pas faire quitter HTTPS.
        .https_only(url.starts_with("https://"))
        .build()?
        .get(url)
        .send()
        .context("Recherche de mise à jour impossible")?;
    let status = response.status();
    if !status.is_success() {
        bail!("Recherche de mise à jour impossible : le serveur a répondu {status}");
    }
    let mut bytes = Vec::new();
    response
        .take(MAX_DESCRIPTION + 1)
        .read_to_end(&mut bytes)
        .context("Recherche de mise à jour interrompue")?;
    if bytes.len() as u64 > MAX_DESCRIPTION {
        bail!("Réponse trop longue du serveur des mises à jour");
    }
    String::from_utf8(bytes).context("Réponse illisible du serveur des mises à jour")
}

fn parse_description(text: &str) -> anyhow::Result<Latest> {
    let description: Description = toml::from_str(text)?;
    Ok(Latest {
        version: description.version.parse()?,
        main: asset(description.sha256, description.taille)?,
        window: asset(description.fenetre_sha256, description.fenetre_taille)?,
    })
}

fn asset(sha256: String, size: u64) -> anyhow::Result<Asset> {
    if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("Empreinte invalide");
    }
    if size == 0 || size > MAX_SIZE {
        bail!("Taille invalide : {size} octets");
    }
    Ok(Asset { sha256, size })
}

/// Ce qu'il faut dire au lancement.
#[derive(Debug, PartialEq)]
pub enum Offer {
    /// Pas de version plus récente.
    Nothing,
    /// Proposer de l'installer.
    Ask,
    /// Déjà refusée : rappeler seulement `riotdroid maj`.
    Remind,
}

pub fn offer(current: Version, latest: Version, skipped: Option<Version>) -> Offer {
    if latest <= current {
        Offer::Nothing
    } else if skipped.is_some_and(|skipped| latest <= skipped) {
        Offer::Remind
    } else {
        Offer::Ask
    }
}

/// Contenu de `maj.toml`.
#[derive(Serialize, Deserialize)]
struct Skipped {
    ignoree: String,
}

/// Version refusée par l'utilisateur ; `None` si `maj.toml` est absent ou
/// illisible.
pub fn skipped(config_dir: &Path) -> Option<Version> {
    let text = fs::read_to_string(config_dir.join(SKIPPED_FILE)).ok()?;
    let skipped: Skipped = toml::from_str(&text).ok()?;
    skipped.ignoree.parse().ok()
}

/// Ne plus proposer la version `v`.
pub fn skip(config_dir: &Path, v: Version) -> anyhow::Result<()> {
    let path = config_dir.join(SKIPPED_FILE);
    let text = toml::to_string(&Skipped {
        ignoree: v.to_string(),
    })?;
    fs::create_dir_all(config_dir)
        .and_then(|()| fs::write(&path, text))
        .with_context(|| format!("Impossible d'enregistrer {}", path.display()))
}

/// Suite à donner au lancement.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// Ouvrir RiotDroid avec ce programme.
    Continue,
    /// La mise à jour est posée : relancer RiotDroid.
    Relaunch,
    /// `NotRestored` : ne rien ouvrir, l'instruction vient d'être affichée.
    Stop,
}

/// Cherche une mise à jour au lancement et la propose. Sans réponse du serveur,
/// rien n'est dit.
pub fn at_launch(
    current: Version,
    fetch: &dyn Fn() -> anyhow::Result<Latest>,
    config_dir: &Path,
    ask: &dyn Fn(&str) -> bool,
    apply: &dyn Fn(&Latest) -> anyhow::Result<()>,
    say: &dyn Fn(&str),
) -> Outcome {
    let Ok(latest) = fetch() else {
        return Outcome::Continue;
    };
    let version = latest.version;
    let remind = || {
        say(&format!(
            "RiotDroid {version} est disponible : « riotdroid maj » pour l'installer."
        ))
    };
    match offer(current, version, skipped(config_dir)) {
        Offer::Nothing => {}
        Offer::Remind => remind(),
        Offer::Ask => {
            let question = format!(
                "RiotDroid {version} est disponible (tu as la {current}). L'installer \
                 maintenant ? (O/n)"
            );
            if !ask(&question) {
                if let Err(e) = skip(config_dir, version) {
                    say(&format!("⚠ {e:#}"));
                }
                remind();
                return Outcome::Continue;
            }
            match apply(&latest) {
                Ok(()) => return Outcome::Relaunch,
                Err(e) if e.is::<NotRestored>() => {
                    say(&format!("✘ {e}"));
                    return Outcome::Stop;
                }
                Err(e) => {
                    let cause = format!("{e:#}");
                    say(&format!(
                        "⚠ Mise à jour impossible : {}. RiotDroid {current} continue.",
                        cause.trim_end_matches('.')
                    ));
                }
            }
        }
    }
    Outcome::Continue
}

/// Réponse à une question « (O/n) » : Entrée, « o » ou « oui ». `line` est la
/// ligne lue avec son retour ; vide, l'entrée est finie : c'est non.
pub fn is_yes(line: &str) -> bool {
    !line.is_empty() && matches!(line.trim().to_lowercase().as_str(), "" | "o" | "oui")
}

/// Propose de mettre à jour la caméra si celle qui est installée a changé. Un
/// refus ou un échec laisse le lancement continuer.
pub fn offer_camera(
    state: Option<InstallState>,
    ask: &dyn Fn(&str) -> bool,
    install: &dyn Fn() -> anyhow::Result<()>,
    say: &dyn Fn(&str),
) {
    const QUESTION: &str = "La caméra RiotDroid a changé. La mettre à jour ? Windows demandera \
                            les droits administrateur. (O/n)";
    if state != Some(InstallState::Outdated) || !ask(QUESTION) {
        return;
    }
    match install() {
        Ok(()) => say("Caméra RiotDroid mise à jour."),
        Err(e) => say(&format!("⚠ Caméra non mise à jour : {e:#}")),
    }
}

/// L'échange a échoué et un ancien programme n'a pas pu retrouver son nom. Pour
/// toute autre erreur de `apply`, les anciens sont en place. À reconnaître par
/// `error.is::<NotRestored>()`.
#[derive(Debug, thiserror::Error)]
#[error(
    "{program} n'a pas pu être remis en place. Dans « {} », {}renomme {} en {program}, ou \
     relance l'installateur : tes comptes sont gardés",
    .dir.display(),
    if *.replaced { format!("supprime {program}, puis ") } else { String::new() },
    .program.replace(".exe", ".ancien.exe")
)]
pub struct NotRestored {
    /// Dossier du programme.
    pub dir: PathBuf,
    /// `riotdroid.exe` ou `riotdroidw.exe`.
    pub program: &'static str,
    /// Le nouveau programme est resté sous ce nom ; sinon, il n'y a plus rien.
    pub replaced: bool,
}

/// Télécharge les deux programmes de `latest`, les essaie, puis les met à la place
/// de `exe` et de la fenêtre des comptes, à côté. En cas d'erreur, les anciens
/// restent en place (sauf `NotRestored`) et les comptes ne changent pas. Si un autre RiotDroid vient de poser cette version, ou
/// une plus récente, il n'y a rien à faire.
pub fn apply(
    r: &dyn CommandRunner,
    base: &str,
    exe: &Path,
    config_dir: &Path,
    latest: &Latest,
) -> anyhow::Result<()> {
    let named = exe
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(MAIN.exe));
    let Some(dir) = installed_dir(exe).filter(|_| named) else {
        bail!(
            "Cette copie n'a pas été posée par l'installateur : elle ne se met pas à jour \
             toute seule."
        );
    };
    let _lock = match lock(&config_dir.join(SKIPPED_FILE)) {
        Ok(Some(lock)) => lock,
        Ok(None) => bail!("Une mise à jour est déjà en cours."),
        Err(e) => return Err(e).context("Impossible de prendre le verrou des mises à jour"),
    };
    // Deux RiotDroid ont pu poser la question : le premier a déjà tout fait.
    if version_of(r, exe, &MAIN).is_ok_and(|installed| installed >= latest.version) {
        return Ok(());
    }
    // Un registre illisible arrête tout ici, avant de remplacer une bonne
    // sauvegarde et de télécharger. Il est relu juste avant l'essai.
    Registry::load(&config_dir.join(ACCOUNTS_FILE))?;
    back_up(config_dir)?;
    let done =
        prepare(r, base, &dir, config_dir, latest).and_then(|()| swap_both(&REAL_FILES, &dir));
    if done.is_err() {
        for program in [&MAIN, &WINDOW] {
            discard(&dir.join(program.new));
        }
    }
    done?;
    if let Err(e) = set_display_version(r, latest.version) {
        eprintln!("⚠ Version non mise à jour dans « Applications installées » : {e:#}");
    }
    Ok(())
}

/// Copie `comptes.toml` et `config.toml` dans `sauvegardes\<version actuelle>`.
fn back_up(config_dir: &Path) -> anyhow::Result<()> {
    let dir = config_dir.join(BACKUPS).join(current().to_string());
    for name in [ACCOUNTS_FILE, "config.toml"] {
        let copied = match fs::read(config_dir.join(name)) {
            Ok(bytes) => write_whole(&dir, name, &bytes),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        };
        copied.with_context(|| format!("Sauvegarde de {name} impossible"))?;
    }
    Ok(())
}

/// Écrit `dir\name` par un fichier temporaire, puis renommage : jamais de copie à
/// moitié écrite à la place d'une bonne.
fn write_whole(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist(dir.join(name))?;
    Ok(())
}

/// Télécharge les deux nouveaux programmes dans `dir` et les essaie.
fn prepare(
    r: &dyn CommandRunner,
    base: &str,
    dir: &Path,
    config_dir: &Path,
    latest: &Latest,
) -> anyhow::Result<()> {
    let assets = [(&MAIN, &latest.main), (&WINDOW, &latest.window)];
    for (program, asset) in assets {
        fetch_program(base, dir, latest.version, program, asset)?;
    }
    for (program, _) in assets {
        check_version(r, dir, program, latest.version)?;
    }
    let accounts = Registry::load(&config_dir.join(ACCOUNTS_FILE))?;
    check_accounts(r, &dir.join(MAIN.new), &accounts)
}

/// Télécharge `program` sous son nom d'essai et l'enregistre sur le disque.
fn fetch_program(
    base: &str,
    dir: &Path,
    version: Version,
    program: &Program,
    asset: &Asset,
) -> anyhow::Result<()> {
    let new = dir.join(program.new);
    let url = format!("{base}/download/v{version}/{}", program.exe);
    let limits = Limits {
        max_size: Some(asset.size),
        ..Limits::default()
    };
    let mut progress = |done, total: Option<u64>| show_progress(done, total.or(Some(asset.size)));
    let downloaded = download_verified_with(&url, &new, &asset.sha256, &limits, &mut progress);
    // Termine la ligne de progression.
    println!();
    downloaded.map_err(|e| {
        if e.is::<Corrupted>() {
            anyhow!("Téléchargement corrompu, réessaie plus tard avec « riotdroid maj »")
        } else {
            e
        }
    })?;
    // Sur le disque avant l'échange : une coupure de courant juste après ne doit
    // pas laisser un programme vide.
    OpenOptions::new()
        .write(true)
        .open(&new)
        .and_then(|file| file.sync_all())
        .with_context(|| format!("Impossible d'enregistrer {}", new.display()))
}

/// Lance `exe` avec un seul argument ; il doit finir à temps, sans erreur.
fn trial(r: &dyn CommandRunner, exe: &Path, arg: &str) -> anyhow::Result<Output> {
    let out = r
        .run_within(exe, &[OsStr::new(arg)], &[], TRIAL_TIMEOUT)
        .context("La nouvelle version ne démarre pas")?
        .ok_or_else(|| anyhow!("La nouvelle version ne répond pas"))?;
    if out.status != 0 {
        bail!("La nouvelle version a échoué (code {})", out.status);
    }
    Ok(out)
}

/// Version que donne `exe --version` (« riotdroid x.y.z » pour `MAIN`).
fn version_of(r: &dyn CommandRunner, exe: &Path, program: &Program) -> anyhow::Result<Version> {
    trial(r, exe, "--version")?
        .stdout
        .trim_end()
        .strip_prefix(program.name)
        .and_then(|rest| rest.strip_prefix(' '))
        .with_context(|| format!("Ce programme n'est pas {}", program.exe))?
        .parse()
}

/// Le nouveau `program` démarre et annonce `version`.
fn check_version(
    r: &dyn CommandRunner,
    dir: &Path,
    program: &Program,
    version: Version,
) -> anyhow::Result<()> {
    let found = version_of(r, &dir.join(program.new), program)?;
    if found != version {
        bail!(
            "Le {} téléchargé est en version {found}, pas {version}",
            program.exe
        );
    }
    Ok(())
}

/// `comptes` écrit un nom par ligne, ou « Aucun compte. » (`list_accounts`).
fn check_accounts(r: &dyn CommandRunner, exe: &Path, reg: &Registry) -> anyhow::Result<()> {
    let mut expected: Vec<&str> = reg.accounts.iter().map(|a| a.name.as_str()).collect();
    if expected.is_empty() {
        expected.push("Aucun compte.");
    }
    let out = trial(r, exe, "comptes")?;
    if !out.stdout.lines().eq(expected) {
        bail!("La nouvelle version ne lit pas la même liste de comptes");
    }
    Ok(())
}

/// Renommage et copie, remplacés dans les tests.
struct Files<'a> {
    rename: &'a dyn Fn(&Path, &Path) -> io::Result<()>,
    copy: &'a dyn Fn(&Path, &Path) -> io::Result<()>,
}

const REAL_FILES: Files<'static> = Files {
    rename: &|from, to| fs::rename(from, to),
    copy: &|from, to| fs::copy(from, to).map(drop),
};

/// Met en place les deux nouveaux programmes, `riotdroid.exe` en dernier. S'il ne
/// peut pas l'être, la fenêtre redevient ce qu'elle était.
fn swap_both(files: &Files, dir: &Path) -> anyhow::Result<()> {
    let window = dir.join(WINDOW.exe);
    let had_window = window.exists();
    if had_window {
        swap(files, dir, &WINDOW)?;
    } else {
        retry(|| (files.rename)(&dir.join(WINDOW.new), &window))
            .with_context(|| format!("Impossible de poser {}", WINDOW.exe))?;
    }
    let Err(error) = swap(files, dir, &MAIN) else {
        return Ok(());
    };
    if !had_window {
        // Si elle reste, elle marche aussi avec l'ancien `riotdroid.exe`.
        discard(&window);
        return Err(error);
    }
    let restored = retry(|| (files.rename)(&dir.join(WINDOW.old), &window));
    // Sans `riotdroid.exe`, rien ne marche : cette erreur-là passe avant.
    if restored.is_err() && !error.is::<NotRestored>() {
        return Err(NotRestored {
            dir: dir.to_path_buf(),
            program: WINDOW.exe,
            replaced: true,
        }
        .into());
    }
    Err(error)
}

/// L'ancien `program` prend le nom `old`, puis le nouveau prend sa place. Un
/// antivirus peut retenir un fichier un instant : on réessaie, avec l'ancien
/// programme en place entre deux essais.
fn swap(files: &Files, dir: &Path, program: &Program) -> anyhow::Result<()> {
    let deadline = Instant::now() + FILE_WAIT;
    loop {
        match swap_once(files, dir, program)? {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound || Instant::now() >= deadline => {
                return Err(e).with_context(|| format!("Impossible de remplacer {}", program.exe));
            }
            Err(_) => thread::sleep(FILE_PAUSE),
        }
    }
}

/// Un essai d'échange. Erreur intérieure : l'ancien programme est en place.
/// Erreur extérieure : il n'a pas pu retrouver son nom.
fn swap_once(files: &Files, dir: &Path, program: &Program) -> Result<io::Result<()>, NotRestored> {
    let [exe, old, new] = [program.exe, program.old, program.new].map(|name| dir.join(name));
    // Entre les deux renommages, il n'y a plus de programme sous ce nom.
    let _hold = interruption::hold();
    if let Err(e) = (files.rename)(&exe, &old) {
        return Ok(Err(e));
    }
    let Err(e) = (files.rename)(&new, &exe) else {
        return Ok(Ok(()));
    };
    let restored = retry(|| (files.rename)(&old, &exe)).or_else(|_| {
        (files.copy)(&old, &exe).inspect_err(|_| {
            // Pas de copie à moitié écrite sous le vrai nom.
            let _ = fs::remove_file(&exe);
        })
    });
    match restored {
        Ok(()) => Ok(Err(e)),
        Err(_) => Err(NotRestored {
            dir: dir.to_path_buf(),
            program: program.exe,
            replaced: false,
        }),
    }
}

/// Recommence `action` tant que Windows retient le fichier, `FILE_WAIT` au plus.
fn retry(action: impl Fn() -> io::Result<()>) -> io::Result<()> {
    let deadline = Instant::now() + FILE_WAIT;
    loop {
        match action() {
            Err(e) if e.kind() != ErrorKind::NotFound && Instant::now() < deadline => {
                thread::sleep(FILE_PAUSE);
            }
            result => return result,
        }
    }
}

/// Jette un programme refusé. S'il reste, l'essai suivant le remplacera.
fn discard(new: &Path) {
    let _ = retry(|| fs::remove_file(new));
}

fn set_display_version(r: &dyn CommandRunner, version: Version) -> anyhow::Result<()> {
    let version = version.to_string();
    let args = [
        "add",
        UNINSTALL_KEY,
        "/v",
        "DisplayVersion",
        "/t",
        "REG_SZ",
        "/d",
        &version,
        "/f",
    ]
    .map(OsStr::new);
    let out = r.run(&system_program(system32(), &[], "reg"), &args, &[])?;
    if out.status != 0 {
        bail!("{}", detail(&out));
    }
    Ok(())
}

/// Supprime les « .ancien.exe » des deux programmes, à côté de `exe`, sans erreur
/// s'ils servent encore. Celui d'un programme absent est gardé : c'est alors le
/// seul qui marche.
pub fn clean_old(exe: &Path) {
    for program in [&MAIN, &WINDOW] {
        if exe.with_file_name(program.exe).is_file() {
            let _ = fs::remove_file(exe.with_file_name(program.old));
        }
    }
}

/// Retarde Ctrl+C et la fermeture de la console pendant l'échange des noms.
#[cfg(windows)]
mod interruption {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;
    use std::time::Duration;

    type Handler = unsafe extern "system" fn(u32) -> i32;

    #[link(name = "kernel32")]
    extern "system" {
        fn SetConsoleCtrlHandler(handler: Option<Handler>, add: i32) -> i32;
    }

    static HOLDS: AtomicUsize = AtomicUsize::new(0);

    /// Appelée par Windows dans un fil à part : attend la fin de l'échange, puis
    /// laisse l'interruption suivre son cours (0).
    unsafe extern "system" fn wait(_event: u32) -> i32 {
        while HOLDS.load(Ordering::SeqCst) > 0 {
            thread::sleep(Duration::from_millis(10));
        }
        0
    }

    pub struct Hold;

    pub fn hold() -> Hold {
        HOLDS.fetch_add(1, Ordering::SeqCst);
        // SÛRETÉ : `wait` est une fonction du programme, toujours valide. Un échec
        // laisse seulement l'interruption immédiate.
        unsafe { SetConsoleCtrlHandler(Some(wait), 1) };
        Hold
    }

    impl Drop for Hold {
        fn drop(&mut self) {
            // Avant le retrait : Windows peut attendre la fin de `wait`.
            HOLDS.fetch_sub(1, Ordering::SeqCst);
            // SÛRETÉ : comme à la pose.
            unsafe { SetConsoleCtrlHandler(Some(wait), 0) };
        }
    }
}

#[cfg(not(windows))]
mod interruption {
    pub struct Hold;

    pub fn hold() -> Hold {
        Hold
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    type Rename<'a> = &'a dyn Fn(&Path, &Path) -> io::Result<()>;

    /// Dossier avec les deux programmes, « ancien » et « nouveau ».
    fn installed() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        for program in [&MAIN, &WINDOW] {
            fs::write(tmp.path().join(program.exe), "ancien").unwrap();
            fs::write(tmp.path().join(program.new), "nouveau").unwrap();
        }
        tmp
    }

    fn read(tmp: &tempfile::TempDir, name: &str) -> String {
        fs::read_to_string(tmp.path().join(name)).unwrap()
    }

    fn denied() -> io::Error {
        io::Error::from(ErrorKind::PermissionDenied)
    }

    /// Échange où `riotdroid.exe` ne peut être remplacé ni par un renommage vers
    /// lui, ni, si `copy` échoue, par une copie.
    fn blocked_swap(copy: Rename) -> (tempfile::TempDir, anyhow::Error) {
        let tmp = installed();
        let exe = tmp.path().join(MAIN.exe);
        let rename = |from: &Path, to: &Path| {
            if to == exe {
                Err(denied())
            } else {
                fs::rename(from, to)
            }
        };
        let files = Files {
            rename: &rename,
            copy,
        };
        let error = swap_both(&files, tmp.path()).unwrap_err();
        (tmp, error)
    }

    #[test]
    fn failed_restoration_has_its_own_error() {
        let half = |_: &Path, to: &Path| {
            fs::write(to, "anc")?;
            Err(io::Error::from(ErrorKind::StorageFull))
        };
        let (tmp, error) = blocked_swap(&half);
        let not_restored = error.downcast_ref::<NotRestored>().unwrap();
        assert_eq!(not_restored.dir, tmp.path());
        assert_eq!(
            error.to_string(),
            format!(
                "riotdroid.exe n'a pas pu être remis en place. Dans « {} », renomme \
                 riotdroid.ancien.exe en riotdroid.exe, ou relance l'installateur : tes comptes \
                 sont gardés",
                tmp.path().display()
            )
        );
        // L'ancien programme n'est pas perdu, et aucune copie partielle ne reste.
        assert_eq!(read(&tmp, MAIN.old), "ancien");
        assert!(!tmp.path().join(MAIN.exe).exists());
        clean_old(&tmp.path().join(MAIN.exe));
        assert!(tmp.path().join(MAIN.old).exists());
        // La fenêtre, elle, est revenue.
        assert_eq!(read(&tmp, WINDOW.exe), "ancien");
    }

    #[test]
    fn restoration_by_copy_is_an_ordinary_failure() {
        let (tmp, error) = blocked_swap(REAL_FILES.copy);
        assert!(!error.is::<NotRestored>());
        assert_eq!(read(&tmp, MAIN.exe), "ancien");
        assert_eq!(read(&tmp, WINDOW.exe), "ancien");
    }

    #[test]
    fn main_program_is_replaced_last() {
        let tmp = installed();
        let seen = RefCell::new(Vec::new());
        let name = |path: &Path| path.file_name().unwrap().to_str().unwrap().to_string();
        let rename = |from: &Path, to: &Path| {
            seen.borrow_mut().push((name(from), name(to)));
            fs::rename(from, to)
        };
        let files = Files {
            rename: &rename,
            copy: REAL_FILES.copy,
        };
        swap_both(&files, tmp.path()).unwrap();
        let expected = [
            ("riotdroidw.exe", "riotdroidw.ancien.exe"),
            ("riotdroidw.nouveau.exe", "riotdroidw.exe"),
            ("riotdroid.exe", "riotdroid.ancien.exe"),
            ("riotdroid.nouveau.exe", "riotdroid.exe"),
        ]
        .map(|(from, to)| (from.to_string(), to.to_string()));
        assert_eq!(*seen.borrow(), expected);
    }

    /// Échange où `riotdroid.exe` ne peut pas être renommé ; `window_back` dit si
    /// l'ancienne fenêtre peut reprendre son nom.
    fn held_main(tmp: &tempfile::TempDir, window_back: bool) -> anyhow::Error {
        let main = tmp.path().join(MAIN.exe);
        let old_window = tmp.path().join(WINDOW.old);
        let rename = |from: &Path, to: &Path| {
            if from == main || (from == old_window && !window_back) {
                Err(denied())
            } else {
                fs::rename(from, to)
            }
        };
        let files = Files {
            rename: &rename,
            copy: REAL_FILES.copy,
        };
        swap_both(&files, tmp.path()).unwrap_err()
    }

    #[test]
    fn failed_main_swap_restores_the_window() {
        let tmp = installed();
        let error = held_main(&tmp, true);
        assert!(!error.is::<NotRestored>());
        assert!(error.to_string().contains(MAIN.exe), "{error}");
        assert_eq!(read(&tmp, MAIN.exe), "ancien");
        assert_eq!(read(&tmp, WINDOW.exe), "ancien");
        assert!(!tmp.path().join(WINDOW.old).exists());
    }

    /// Une fenêtre qui n'existait pas avant ne reste pas ; un vieux
    /// « .ancien.exe » ne prend pas sa place.
    #[test]
    fn failed_main_swap_removes_a_window_that_was_missing() {
        let tmp = installed();
        fs::remove_file(tmp.path().join(WINDOW.exe)).unwrap();
        fs::write(tmp.path().join(WINDOW.old), "reste").unwrap();
        let error = held_main(&tmp, true);
        assert!(!error.is::<NotRestored>());
        assert_eq!(read(&tmp, MAIN.exe), "ancien");
        assert!(!tmp.path().join(WINDOW.exe).exists());
        assert_eq!(read(&tmp, WINDOW.old), "reste");
    }

    #[test]
    fn failed_window_restore_is_not_restored() {
        let tmp = installed();
        let error = held_main(&tmp, false);
        assert!(error.is::<NotRestored>());
        let text = error.to_string();
        assert!(
            text.contains("supprime riotdroidw.exe, puis renomme riotdroidw.ancien.exe"),
            "{text}"
        );
        // `riotdroid.exe` n'a pas bougé et l'ancienne fenêtre n'est pas perdue.
        assert_eq!(read(&tmp, MAIN.exe), "ancien");
        assert_eq!(read(&tmp, WINDOW.old), "ancien");
        assert_eq!(read(&tmp, WINDOW.exe), "nouveau");
    }
}
