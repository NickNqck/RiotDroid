//! Un seul RiotDroid à la fois : le premier écoute sur `127.0.0.1`, les
//! suivants lui envoient leur choix de compte.
//!
//! Le premier est celui qui tient le verrou `instance.lock` : Windows le
//! libère à la fin du processus, même tué. `instance.toml` peut rester après
//! lui, il ne prouve rien.
//!
//! Demande : `RIOTDROID 1 <jeton>`, puis `compte` ou `nouveau`, puis le nom,
//! une ligne chacun ; ou `RIOTDROID 1 <jeton>` puis `fermer` (la fenêtre se ferme).
//! Réponse : `RIOTDROID OK` ou `RIOTDROID FERMETURE`.

use crate::accounts::{accounts_path, validate_name, Account};
use crate::menu::Selection;
use anyhow::{bail, Context};
use serde::{Deserialize, Serialize};
use std::collections::hash_map::RandomState;
use std::fs::{File, OpenOptions};
use std::hash::{BuildHasher, Hasher};
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const GREETING: &str = "RIOTDROID 1";
const REPLY_OK: &[u8] = b"RIOTDROID OK\n";
const REPLY_CLOSING: &[u8] = b"RIOTDROID FERMETURE\n";

/// Taille maximale d'une demande ou d'une réponse, en octets.
const MAX_MESSAGE: usize = 1024;
/// Durée maximale d'une lecture ou d'une écriture.
const IO_TIMEOUT: Duration = Duration::from_secs(2);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(1);
const PERSIST_PAUSE: Duration = Duration::from_millis(10);
const ACCEPT_PAUSE: Duration = Duration::from_millis(50);
const CLOSED_CHECK: Duration = Duration::from_millis(200);
const RETRY_PAUSE: Duration = Duration::from_millis(500);
/// Attente d'un RiotDroid qui se ferme : enregistrement de la veille (60 s au plus),
/// puis arrêt de l'émulateur (60 s au plus).
const CLOSING_WAIT: Duration = Duration::from_secs(150);

/// Contenu de `instance.toml` : où joindre le RiotDroid ouvert.
#[derive(Serialize, Deserialize)]
struct Address {
    port: u16,
    #[serde(rename = "jeton")]
    token: String,
}

impl Address {
    /// `None` si le fichier est absent ou illisible.
    fn read(path: &Path) -> Option<Address> {
        toml::from_str(&std::fs::read_to_string(path).ok()?).ok()
    }

    /// Fichier temporaire dans le même dossier, puis renommage.
    fn write(&self, path: &Path) -> anyhow::Result<()> {
        let dir = match path.parent() {
            Some(d) if !d.as_os_str().is_empty() => d,
            _ => Path::new("."),
        };
        std::fs::create_dir_all(dir)
            .with_context(|| format!("Impossible de créer le dossier {}", dir.display()))?;
        let text = toml::to_string(self).context("Impossible d'écrire le fichier d'instance")?;
        let write_err = || format!("Impossible d'enregistrer {}", path.display());
        let mut tmp = tempfile::NamedTempFile::new_in(dir).with_context(write_err)?;
        tmp.write_all(text.as_bytes()).with_context(write_err)?;
        // Sous Windows, le renommage est refusé tant qu'un autre RiotDroid lit
        // le fichier : sa lecture est brève, on réessaie.
        let deadline = Instant::now() + IO_TIMEOUT;
        loop {
            match tmp.persist(path) {
                Ok(_) => return Ok(()),
                Err(e)
                    if e.error.kind() == ErrorKind::PermissionDenied
                        && Instant::now() < deadline =>
                {
                    tmp = e.file;
                    thread::sleep(PERSIST_PAUSE);
                }
                Err(e) => return Err(e.error).with_context(write_err),
            }
        }
    }
}

/// Chemin du fichier d'instance, à côté de `comptes.toml`.
pub fn instance_path() -> Option<PathBuf> {
    accounts_path().map(|p| p.with_file_name("instance.toml"))
}

/// Demandes reçues des autres RiotDroid, à suivre par la fenêtre.
#[derive(Clone)]
pub struct Inbox {
    requests: Arc<Mutex<Receiver<Selection>>>,
    /// Tenu aussi pendant qu'une demande est acceptée : après la fermeture,
    /// aucune ne peut plus arriver. Se prend après `requests`, jamais avant.
    closed: Arc<Mutex<bool>>,
    /// Levé par `fermer` : la fenêtre doit se fermer.
    close_asked: Arc<AtomicBool>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Inbox {
    /// Vrai une fois qu'un `riotdroid fermer` valide a été reçu.
    pub fn close_asked(&self) -> bool {
        self.close_asked.load(Ordering::SeqCst)
    }

    /// Attend une demande et rend la plus récente ; `None` une fois la boîte
    /// fermée ou l'écoute arrêtée.
    pub fn next(&self) -> Option<Selection> {
        self.next_until(&|| false)
    }

    /// Comme `next`, et rend aussi `None` dès que `stop` est vrai. Une demande
    /// déjà reçue passe avant `stop`. La boîte reste ouverte.
    pub fn next_until(&self, stop: &dyn Fn() -> bool) -> Option<Selection> {
        let requests = locked(&self.requests);
        while !*locked(&self.closed) {
            if let Some(latest) = requests.try_iter().last() {
                return Some(latest);
            }
            if stop() {
                break;
            }
            match requests.recv_timeout(CLOSED_CHECK) {
                Ok(first) => return Some(requests.try_iter().last().unwrap_or(first)),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        None
    }

    /// Ferme la boîte : les demandes suivantes reçoivent `FERMETURE`.
    pub fn close(&self) {
        *locked(&self.closed) = true;
    }

    /// Ferme la boîte et rend la dernière demande déjà acceptée, sans attendre
    /// d'autre demande.
    pub fn close_and_take(&self) -> Option<Selection> {
        self.close();
        locked(&self.requests).try_iter().last()
    }

    /// Rend la dernière demande déjà acceptée en laissant la boîte ouverte ;
    /// sans demande, la ferme. `None` si elle était déjà fermée.
    pub(crate) fn take_or_close(&self) -> Option<Selection> {
        let requests = locked(&self.requests);
        let mut closed = locked(&self.closed);
        if *closed {
            return None;
        }
        let latest = requests.try_iter().last();
        *closed = latest.is_none();
        latest
    }
}

/// Prend le verrou à côté de `path` ; `None` si un autre RiotDroid le tient.
/// Il est rendu à la fermeture du fichier. (`File::try_lock` demande Rust 1.89.)
pub fn lock(path: &Path) -> std::io::Result<Option<File>> {
    let path = path.with_extension("lock");
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(false);
    open_locked(options, &path)
}

/// Vrai si un RiotDroid tient le verrou à côté de `path`. Ne crée rien.
pub fn is_open(path: &Path) -> bool {
    path.with_extension("lock").exists() && matches!(lock(path), Ok(None))
}

#[cfg(windows)]
fn open_locked(mut options: OpenOptions, path: &Path) -> std::io::Result<Option<File>> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 1;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    // Sans partage en écriture : une seconde ouverture échoue tant que la
    // première dure. La lecture reste permise (antivirus, sauvegarde).
    match options.share_mode(FILE_SHARE_READ).open(path) {
        Ok(file) => Ok(Some(file)),
        Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(unix)]
fn open_locked(options: OpenOptions, path: &Path) -> std::io::Result<Option<File>> {
    use std::os::fd::AsRawFd;
    extern "C" {
        fn flock(fd: i32, operation: i32) -> i32;
    }
    const LOCK_EX: i32 = 2;
    const LOCK_NB: i32 = 4;
    let file = options.open(path)?;
    // SAFETY : `flock` ne reçoit qu'un descripteur ouvert, celui de `file`.
    if unsafe { flock(file.as_raw_fd(), LOCK_EX | LOCK_NB) } == 0 {
        return Ok(Some(file));
    }
    let e = std::io::Error::last_os_error();
    if e.kind() == ErrorKind::WouldBlock {
        Ok(None)
    } else {
        Err(e)
    }
}

/// Ce que `instance.toml` doit à une instance.
#[derive(Clone)]
pub struct Claim {
    path: PathBuf,
    token: String,
}

impl Claim {
    /// Supprime le fichier, sauf si un autre RiotDroid y a écrit le sien.
    pub fn remove_file(&self) {
        if Address::read(&self.path).is_some_and(|a| a.token == self.token) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Le RiotDroid qui reçoit les demandes, jusqu'à sa destruction.
pub struct Instance {
    pub inbox: Inbox,
    claim: Claim,
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    listener: Option<JoinHandle<()>>,
    /// Fermé après `drop`, donc après la suppression du fichier.
    _lock: File,
}

impl Instance {
    /// Prend le verrou, écoute sur un port libre de `127.0.0.1` et l'écrit,
    /// avec un jeton aléatoire, dans `path`. Échoue si un autre tient le verrou.
    pub fn start(path: &Path) -> anyhow::Result<Instance> {
        match lock(path).context("Impossible de prendre le verrou d'instance")? {
            Some(lock) => Instance::listen_with(path, lock),
            None => bail!("Un autre RiotDroid est déjà ouvert."),
        }
    }

    fn listen_with(path: &Path, lock: File) -> anyhow::Result<Instance> {
        let listen_err = "Impossible d'écouter les autres RiotDroid";
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).context(listen_err)?;
        listener.set_nonblocking(true).context(listen_err)?;
        let addr = listener.local_addr().context(listen_err)?;
        let token = new_token();
        Address {
            port: addr.port(),
            token: token.clone(),
        }
        .write(path)?;

        let (sender, receiver) = mpsc::channel();
        let inbox = Inbox {
            requests: Arc::new(Mutex::new(receiver)),
            closed: Arc::new(Mutex::new(false)),
            close_asked: Arc::new(AtomicBool::new(false)),
        };
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (token, stop) = (token.clone(), stop.clone());
            let closed = inbox.closed.clone();
            let close_asked = inbox.close_asked.clone();
            thread::spawn(move || listen(&listener, &token, &sender, &closed, &close_asked, &stop))
        };
        Ok(Instance {
            inbox,
            claim: Claim {
                path: path.to_path_buf(),
                token,
            },
            _lock: lock,
            addr,
            stop,
            listener: Some(thread),
        })
    }

    /// Adresse d'écoute.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// De quoi retirer le fichier sans détruire l'instance (Ctrl+C).
    pub fn claim(&self) -> Claim {
        self.claim.clone()
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.listener.take() {
            let _ = thread.join();
        }
        self.claim.remove_file();
    }
}

fn new_token() -> String {
    let random = || RandomState::new().build_hasher().finish();
    format!("{:016x}{:016x}", random(), random())
}

/// Traite un client à la fois jusqu'à `stop`.
fn listen(
    listener: &TcpListener,
    token: &str,
    requests: &Sender<Selection>,
    closed: &Mutex<bool>,
    close_asked: &AtomicBool,
    stop: &AtomicBool,
) {
    while !stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => serve(stream, token, requests, closed, close_asked),
            Err(_) => thread::sleep(ACCEPT_PAUSE),
        }
    }
}

/// Répond à une demande ; si elle est invalide, coupe sans répondre.
fn serve(
    mut stream: TcpStream,
    token: &str,
    requests: &Sender<Selection>,
    closed: &Mutex<bool>,
    close_asked: &AtomicBool,
) {
    // Sous Windows, la connexion acceptée hérite du mode non bloquant.
    if stream.set_nonblocking(false).is_err() || stream.set_write_timeout(Some(IO_TIMEOUT)).is_err()
    {
        return;
    }
    let Some(text) = read_request(&mut stream) else {
        return;
    };
    if parse_close(&text, token) {
        close_asked.store(true, Ordering::SeqCst);
        let _ = stream.write_all(REPLY_OK);
        return;
    }
    let Some(sel) = parse_request(&text, token) else {
        return;
    };
    let reply = {
        let closed = locked(closed);
        if *closed || requests.send(sel).is_err() {
            REPLY_CLOSING
        } else {
            REPLY_OK
        }
    };
    let _ = stream.write_all(reply);
}

/// Lit une demande complète : `fermer` (deux lignes) ou une demande de compte (trois).
fn read_request(stream: &mut TcpStream) -> Option<String> {
    read_until(stream, |text| {
        let lines = text.matches('\n').count();
        lines >= 3 || (lines >= 2 && text.split('\n').nth(1) == Some("fermer"))
    })
}

/// Lit `count` lignes en 2 s et 1024 octets au plus.
fn read_lines(stream: &mut TcpStream, count: usize) -> Option<String> {
    read_until(stream, |text| text.matches('\n').count() >= count)
}

/// Lit jusqu'à ce que `done` soit vrai, en 2 s et 1024 octets au plus.
fn read_until(stream: &mut TcpStream, done: impl Fn(&str) -> bool) -> Option<String> {
    let deadline = Instant::now() + IO_TIMEOUT;
    let mut buf = [0; MAX_MESSAGE];
    let mut len = 0;
    while !done(&String::from_utf8_lossy(&buf[..len])) {
        let left = deadline.checked_duration_since(Instant::now())?;
        if len == buf.len() || left.is_zero() {
            return None;
        }
        stream.set_read_timeout(Some(left)).ok()?;
        match stream.read(&mut buf[len..]) {
            Ok(0) => return None,
            Ok(n) => len += n,
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
    String::from_utf8(buf[..len].to_vec()).ok()
}

/// Vrai si la demande est `fermer` avec le bon jeton.
fn parse_close(text: &str, token: &str) -> bool {
    let mut lines = text.split('\n');
    lines
        .next()
        .and_then(|greeting| greeting.strip_prefix(GREETING))
        .and_then(|rest| rest.strip_prefix(' '))
        .is_some_and(|t| t == token)
        && lines.next() == Some("fermer")
}

fn parse_request(text: &str, token: &str) -> Option<Selection> {
    let mut lines = text.split('\n');
    if lines.next()?.strip_prefix(GREETING)?.strip_prefix(' ')? != token {
        return None;
    }
    let kind = lines.next()?;
    let name = lines.next()?;
    validate_name(name).ok()?;
    let name = name.to_string();
    match kind {
        // Seul le nom est transmis : le registre est relu à l'arrivée.
        "compte" => Some(Selection::Existing(Account::new(name, 0))),
        "nouveau" => Some(Selection::New(name)),
        _ => None,
    }
}

/// Résultat d'un envoi au RiotDroid déjà ouvert.
#[derive(Debug, PartialEq)]
pub enum Handover {
    /// Personne ne répond : démarrer normalement.
    NoInstance,
    /// La demande est prise en charge par le RiotDroid ouvert.
    Accepted,
}

/// Envoie le choix au RiotDroid désigné par `path`. S'il est en train de se
/// fermer, prévient par `say` et attend sa fin (`CLOSING_WAIT` au plus).
pub fn hand_over(path: &Path, sel: &Selection, say: &dyn Fn(&str)) -> anyhow::Result<Handover> {
    let mut closing_since: Option<Instant> = None;
    loop {
        let Some(address) = Address::read(path) else {
            return Ok(Handover::NoInstance);
        };
        match exchange(&address, sel).as_deref().map(str::as_bytes) {
            Some(REPLY_OK) => return Ok(Handover::Accepted),
            Some(REPLY_CLOSING) => {}
            // Un autre RiotDroid a pu écrire le sien pendant l'échange.
            _ => match Address::read(path) {
                Some(newer) if newer.token != address.token => continue,
                _ => return Ok(Handover::NoInstance),
            },
        }
        let since = *closing_since.get_or_insert_with(|| {
            say("RiotDroid est en train de se fermer, un instant…");
            Instant::now()
        });
        if since.elapsed() >= CLOSING_WAIT {
            bail!("RiotDroid ne se ferme pas. Lance « riotdroid stop », puis réessaie.");
        }
        thread::sleep(RETRY_PAUSE);
    }
}

/// Rôle de ce lancement.
pub enum Role {
    /// La demande est prise en charge par le RiotDroid ouvert.
    Handed,
    /// Personne d'autre : ce RiotDroid reçoit les demandes suivantes.
    First(Instance),
    /// Démarrer sans recevoir de demandes (verrou ou écoute impossible).
    Alone(anyhow::Error),
}

/// Transmet le choix au RiotDroid ouvert, ou prend sa place s'il n'y en a pas.
/// Tant qu'un autre tient le verrou sans répondre (il démarre ou finit), on
/// réessaie, `CLOSING_WAIT` au plus.
pub fn join(path: &Path, sel: &Selection, say: &dyn Fn(&str)) -> anyhow::Result<Role> {
    let begin = Instant::now();
    let mut said = false;
    loop {
        let locked = lock(path);
        if let Ok(Some(lock)) = locked {
            return Ok(match Instance::listen_with(path, lock) {
                Ok(instance) => Role::First(instance),
                Err(e) => Role::Alone(e),
            });
        }
        if hand_over(path, sel, say)? == Handover::Accepted {
            return Ok(Role::Handed);
        }
        if let Err(e) = locked {
            let e = anyhow::Error::new(e).context("Impossible de prendre le verrou d'instance");
            return Ok(Role::Alone(e));
        }
        if begin.elapsed() >= CLOSING_WAIT {
            bail!(
                "Un autre RiotDroid ne répond pas. Termine « riotdroid.exe » dans le \
                 Gestionnaire des tâches, puis réessaie."
            );
        }
        if !said && begin.elapsed() >= IO_TIMEOUT {
            said = true;
            say("Un autre RiotDroid ne répond pas encore, un instant…");
        }
        thread::sleep(RETRY_PAUSE);
    }
}

/// Demande au RiotDroid ouvert de se fermer (`riotdroid fermer`). Échoue s'il n'est pas là ou ne répond pas.
pub fn ask_close(path: &Path) -> anyhow::Result<()> {
    let address = Address::read(path).context("Aucun RiotDroid ouvert.")?;
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, address.port));
    let mut stream =
        TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).context("Aucun RiotDroid ouvert.")?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    stream.write_all(format!("{GREETING} {}\nfermer\n", address.token).as_bytes())?;
    match read_lines(&mut stream, 1).as_deref() {
        Some("RIOTDROID OK\n") => Ok(()),
        _ => bail!("Le RiotDroid ouvert n'a pas accepté la demande."),
    }
}

/// Envoie la demande et rend la ligne de réponse ; `None` si personne ne répond.
fn exchange(address: &Address, sel: &Selection) -> Option<String> {
    let (kind, name) = match sel {
        Selection::Existing(account) => ("compte", &account.name),
        Selection::New(name) => ("nouveau", name),
    };
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, address.port));
    let mut stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).ok()?;
    stream.set_write_timeout(Some(IO_TIMEOUT)).ok()?;
    let request = format!("{GREETING} {}\n{kind}\n{name}\n", address.token);
    stream.write_all(request.as_bytes()).ok()?;
    read_lines(&mut stream, 1)
}
