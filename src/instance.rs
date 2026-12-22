//! Un seul RiotDroid à la fois : le premier écoute sur `127.0.0.1`, les
//! suivants lui envoient leur choix de compte.
//!
//! Demande : `RIOTDROID 1 <jeton>`, puis `compte` ou `nouveau`, puis le nom,
//! une ligne chacun. Réponse : `RIOTDROID OK` ou `RIOTDROID FERMETURE`.

use crate::accounts::{accounts_path, validate_name, Account};
use crate::menu::Selection;
use anyhow::{bail, Context};
use serde::{Deserialize, Serialize};
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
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
const ACCEPT_PAUSE: Duration = Duration::from_millis(50);
const CLOSED_CHECK: Duration = Duration::from_millis(200);
const RETRY_PAUSE: Duration = Duration::from_millis(500);
const CLOSING_WAIT: Duration = Duration::from_secs(90);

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
        tmp.persist(path)
            .map_err(|e| e.error)
            .with_context(write_err)?;
        Ok(())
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
    closed: Arc<AtomicBool>,
}

impl Inbox {
    /// Attend une demande et rend la plus récente ; `None` une fois la boîte
    /// fermée ou l'écoute arrêtée.
    pub fn next(&self) -> Option<Selection> {
        let requests = self.requests.lock().unwrap_or_else(PoisonError::into_inner);
        while !self.closed.load(Ordering::SeqCst) {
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
        self.closed.store(true, Ordering::SeqCst);
    }
}

/// Le RiotDroid qui reçoit les demandes, jusqu'à sa destruction.
pub struct Instance {
    pub inbox: Inbox,
    path: PathBuf,
    token: String,
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    listener: Option<JoinHandle<()>>,
}

impl Instance {
    /// Écoute sur un port libre de `127.0.0.1` et l'écrit, avec un jeton
    /// aléatoire, dans `path`.
    pub fn start(path: &Path) -> anyhow::Result<Instance> {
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
            closed: Arc::new(AtomicBool::new(false)),
        };
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (token, stop) = (token.clone(), stop.clone());
            let closed = inbox.closed.clone();
            thread::spawn(move || listen(&listener, &token, &sender, &closed, &stop))
        };
        Ok(Instance {
            inbox,
            path: path.to_path_buf(),
            token,
            addr,
            stop,
            listener: Some(thread),
        })
    }

    /// Adresse d'écoute.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.listener.take() {
            let _ = thread.join();
        }
        // Un autre RiotDroid a pu écrire le sien entre-temps : on le lui laisse.
        if Address::read(&self.path).is_some_and(|a| a.token == self.token) {
            let _ = std::fs::remove_file(&self.path);
        }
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
    closed: &AtomicBool,
    stop: &AtomicBool,
) {
    while !stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => serve(stream, token, requests, closed),
            Err(_) => thread::sleep(ACCEPT_PAUSE),
        }
    }
}

/// Répond à une demande ; si elle est invalide, coupe sans répondre.
fn serve(mut stream: TcpStream, token: &str, requests: &Sender<Selection>, closed: &AtomicBool) {
    // Sous Windows, la connexion acceptée hérite du mode non bloquant.
    if stream.set_nonblocking(false).is_err() || stream.set_write_timeout(Some(IO_TIMEOUT)).is_err()
    {
        return;
    }
    let Some(sel) = read_lines(&mut stream, 3).and_then(|text| parse_request(&text, token)) else {
        return;
    };
    let reply = if closed.load(Ordering::SeqCst) || requests.send(sel).is_err() {
        REPLY_CLOSING
    } else {
        REPLY_OK
    };
    let _ = stream.write_all(reply);
}

/// Lit `count` lignes en 2 s et 1024 octets au plus.
fn read_lines(stream: &mut TcpStream, count: usize) -> Option<String> {
    let deadline = Instant::now() + IO_TIMEOUT;
    let mut buf = [0; MAX_MESSAGE];
    let mut len = 0;
    while buf[..len].iter().filter(|&&b| b == b'\n').count() < count {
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
        "compte" => Some(Selection::Existing(Account { name, user: 0 })),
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
/// fermer, prévient par `say` et attend sa fin (90 s au plus).
pub fn hand_over(path: &Path, sel: &Selection, say: &dyn Fn(&str)) -> anyhow::Result<Handover> {
    let mut closing_since: Option<Instant> = None;
    loop {
        let Some(address) = Address::read(path) else {
            return Ok(Handover::NoInstance);
        };
        match exchange(&address, sel).as_deref().map(str::as_bytes) {
            Some(REPLY_OK) => return Ok(Handover::Accepted),
            Some(REPLY_CLOSING) => {}
            _ => return Ok(Handover::NoInstance),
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
