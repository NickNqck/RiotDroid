//! Mise à jour de RiotDroid : cherche la dernière version publiée, essaie le
//! nouveau `riotdroid.exe`, puis lui donne la place de l'ancien.
//!
//! Seul `riotdroid.exe` change. Tant que le nouveau programme n'a pas démarré et
//! lu la même liste de comptes, l'ancien n'est pas touché ; il est gardé ensuite
//! sous le nom `riotdroid.ancien.exe`.

use crate::accounts::Registry;
use crate::camera_install::{system32, system_program};
use crate::download::{download_verified, Corrupted};
use crate::installation::installed_dir;
use crate::instance::lock;
use crate::runner::{CommandRunner, Output};
use crate::setup::show_progress;
use crate::shortcut::detail;
use anyhow::{anyhow, bail, Context};
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

pub const RELEASES: &str = "https://github.com/NickNqck/RiotDroid/releases";

const EXE_NAME: &str = "riotdroid.exe";
const NEW_NAME: &str = "riotdroid.nouveau.exe";
const OLD_NAME: &str = "riotdroid.ancien.exe";
/// Version refusée. Le verrou des mises à jour est à côté : `maj.lock`.
const SKIPPED_FILE: &str = "maj.toml";
const BACKUPS: &str = "sauvegardes";
/// Clé écrite par l'installateur (`riotdroid.nsi`).
const UNINSTALL_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\RiotDroid";

/// Taille maximale de `version.toml`, en octets.
const MAX_DESCRIPTION: u64 = 4 * 1024;
/// Taille maximale annoncée pour `riotdroid.exe` (100 Mo).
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

/// Dernière version publiée.
#[derive(Debug, PartialEq)]
pub struct Latest {
    pub version: Version,
    pub sha256: String,
    pub size: u64,
}

/// Contenu de `version.toml`, écrit par `installateur/construire.sh`.
#[derive(Deserialize)]
struct Description {
    version: String,
    sha256: String,
    taille: u64,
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
    let version = description.version.parse()?;
    let sha256 = description.sha256;
    if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("Empreinte invalide");
    }
    let size = description.taille;
    if size == 0 || size > MAX_SIZE {
        bail!("Taille invalide : {size} octets");
    }
    Ok(Latest {
        version,
        sha256,
        size,
    })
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

/// Télécharge `latest`, l'essaie, puis la met à la place de `exe`. En cas
/// d'erreur, l'ancien programme reste en place et les comptes ne changent pas.
/// Si un autre RiotDroid vient de poser cette version, il n'y a rien à faire.
pub fn apply(
    r: &dyn CommandRunner,
    base: &str,
    exe: &Path,
    config_dir: &Path,
    latest: &Latest,
) -> anyhow::Result<()> {
    let named = exe
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(EXE_NAME));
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
    if check_version(r, exe, latest.version).is_ok() {
        return Ok(());
    }
    back_up(config_dir)?;
    let new = dir.join(NEW_NAME);
    let done = prepare(r, base, &new, config_dir, latest)
        .and_then(|()| swap(exe, &dir.join(OLD_NAME), &new));
    if done.is_err() {
        discard(&new);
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
    for name in ["comptes.toml", "config.toml"] {
        let copied = match fs::read(config_dir.join(name)) {
            Ok(bytes) => fs::create_dir_all(&dir).and_then(|()| fs::write(dir.join(name), bytes)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        };
        copied.with_context(|| format!("Sauvegarde de {name} impossible"))?;
    }
    Ok(())
}

/// Télécharge le nouveau programme vers `new` et l'essaie.
fn prepare(
    r: &dyn CommandRunner,
    base: &str,
    new: &Path,
    config_dir: &Path,
    latest: &Latest,
) -> anyhow::Result<()> {
    let url = format!("{base}/download/v{}/{EXE_NAME}", latest.version);
    let mut progress = |done, total: Option<u64>| show_progress(done, total.or(Some(latest.size)));
    let downloaded = download_verified(&url, new, &latest.sha256, &mut progress);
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
        .open(new)
        .and_then(|file| file.sync_all())
        .with_context(|| format!("Impossible d'enregistrer {}", new.display()))?;
    check_version(r, new, latest.version)?;
    check_accounts(r, new, &Registry::load(&config_dir.join("comptes.toml"))?)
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

fn check_version(r: &dyn CommandRunner, exe: &Path, version: Version) -> anyhow::Result<()> {
    let out = trial(r, exe, "--version")?;
    if out.stdout.trim_end() != format!("riotdroid {version}") {
        bail!("Le programme téléchargé n'est pas RiotDroid {version}");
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

/// `exe` devient `old`, puis `new` devient `exe`. Un antivirus peut retenir un
/// fichier un instant : on réessaie, avec l'ancien programme en place entre deux
/// essais.
fn swap(exe: &Path, old: &Path, new: &Path) -> anyhow::Result<()> {
    let deadline = Instant::now() + FILE_WAIT;
    loop {
        match swap_once(exe, old, new)? {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound || Instant::now() >= deadline => {
                return Err(e).context("Impossible de remplacer riotdroid.exe");
            }
            Err(_) => thread::sleep(FILE_PAUSE),
        }
    }
}

/// Un essai d'échange. Erreur intérieure : l'ancien programme est en place.
/// Erreur extérieure : il n'a pas pu retrouver son nom.
fn swap_once(exe: &Path, old: &Path, new: &Path) -> anyhow::Result<io::Result<()>> {
    // Entre les deux renommages, il n'y a plus de `riotdroid.exe`.
    let _hold = interruption::hold();
    if let Err(e) = fs::rename(exe, old) {
        return Ok(Err(e));
    }
    let Err(e) = fs::rename(new, exe) else {
        return Ok(Ok(()));
    };
    let restored = retry(|| fs::rename(old, exe)).or_else(|_| {
        fs::copy(old, exe).map(drop).inspect_err(|_| {
            // Pas de copie à moitié écrite sous le vrai nom.
            let _ = fs::remove_file(exe);
        })
    });
    match restored {
        Ok(()) => Ok(Err(e)),
        Err(_) => bail!(
            "riotdroid.exe n'a pas pu être remis en place. Dans « {} », renomme {OLD_NAME} en \
             {EXE_NAME}, ou relance l'installateur : tes comptes sont gardés",
            exe.parent().unwrap_or(exe).display()
        ),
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

/// Jette le programme refusé. S'il reste, l'essai suivant le remplacera.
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

/// Supprime `riotdroid.ancien.exe`, sans erreur s'il sert encore. Il est gardé
/// si `riotdroid.exe` manque : c'est alors le seul programme qui marche.
pub fn clean_old(exe: &Path) {
    let old: PathBuf = exe.with_file_name(OLD_NAME);
    if exe.is_file() && exe != old {
        let _ = fs::remove_file(old);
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
