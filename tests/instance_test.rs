use riotdroid::accounts::Account;
use riotdroid::instance::*;
use riotdroid::menu::Selection;
use std::cell::RefCell;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

fn existing(name: &str) -> Selection {
    Selection::Existing(Account {
        name: name.to_string(),
        user: 11,
    })
}

/// Le protocole ne transporte que le nom : l'utilisateur vaut 0 à l'arrivée.
fn arrived(name: &str) -> Selection {
    Selection::Existing(Account {
        name: name.to_string(),
        user: 0,
    })
}

/// Instance qui écoute, avec son dossier temporaire et le chemin de son fichier.
fn start() -> (tempfile::TempDir, PathBuf, Instance) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("instance.toml");
    let instance = Instance::start(&path).unwrap();
    (dir, path, instance)
}

fn send(path: &Path, sel: &Selection) -> Handover {
    hand_over(path, sel, &|_| {}).unwrap()
}

/// Jeton écrit dans le fichier.
fn token(path: &Path) -> String {
    let text = std::fs::read_to_string(path).unwrap();
    let table: toml::Table = toml::from_str(&text).unwrap();
    table["jeton"].as_str().unwrap().to_string()
}

/// Envoie des octets bruts et rend la réponse (vide si la connexion est coupée).
fn raw(addr: SocketAddr, request: &[u8]) -> Vec<u8> {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    // La connexion peut être coupée avant la fin de l'envoi.
    let _ = stream.write_all(request);
    let mut reply = Vec::new();
    if let Err(e) = stream.read_to_end(&mut reply) {
        assert!(
            !matches!(
                e.kind(),
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
            ),
            "connexion restée ouverte"
        );
    }
    reply
}

/// Vérifie qu'aucune demande n'attend, puis ferme la boîte.
fn assert_empty(inbox: &Inbox) {
    let (tx, rx) = mpsc::channel();
    let reader = inbox.clone();
    thread::spawn(move || tx.send(reader.next()));
    assert!(rx.recv_timeout(Duration::from_millis(500)).is_err());
    inbox.close();
    assert_eq!(rx.recv_timeout(Duration::from_secs(2)), Ok(None));
}

/// Fichier qui désigne un programme qui n'est pas RiotDroid.
fn file_for_port(dir: &Path, port: u16) -> PathBuf {
    let path = dir.join("instance.toml");
    std::fs::write(
        &path,
        format!("port = {port}\njeton = \"0123456789abcdef0123456789abcdef\"\n"),
    )
    .unwrap();
    path
}

#[test]
fn request_reaches_the_running_instance() {
    let (_dir, path, instance) = start();
    assert_eq!(send(&path, &existing("Élise Main")), Handover::Accepted);
    assert_eq!(instance.inbox.next(), Some(arrived("Élise Main")));
}

#[test]
fn new_account_request() {
    let (_dir, path, instance) = start();
    let sel = Selection::New("Smurf".to_string());
    assert_eq!(send(&path, &sel), Handover::Accepted);
    assert_eq!(instance.inbox.next(), Some(sel));
}

#[test]
fn request_before_window_is_kept() {
    let (_dir, path, instance) = start();
    assert_eq!(send(&path, &existing("Test2")), Handover::Accepted);
    thread::sleep(Duration::from_millis(300));
    assert_eq!(instance.inbox.next(), Some(arrived("Test2")));
}

#[test]
fn only_the_latest_request_is_followed() {
    let (_dir, path, instance) = start();
    for name in ["Un", "Deux", "Trois"] {
        assert_eq!(send(&path, &existing(name)), Handover::Accepted);
    }
    assert_eq!(instance.inbox.next(), Some(arrived("Trois")));
    assert_empty(&instance.inbox);
}

#[test]
fn no_file_means_no_instance() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("instance.toml");
    assert_eq!(send(&path, &existing("Test2")), Handover::NoInstance);
}

#[test]
fn stale_file_refused_connection() {
    let (_dir, path, instance) = start();
    let text = std::fs::read_to_string(&path).unwrap();
    drop(instance);
    assert!(!path.exists());
    std::fs::write(&path, text).unwrap();
    assert_eq!(send(&path, &existing("Test2")), Handover::NoInstance);
}

#[test]
fn stale_file_silent_program() {
    let dir = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let path = file_for_port(dir.path(), listener.local_addr().unwrap().port());
    let server = thread::spawn(move || listener.accept().unwrap());
    let begin = Instant::now();
    assert_eq!(send(&path, &existing("Test2")), Handover::NoInstance);
    assert!(begin.elapsed() < Duration::from_secs(3));
    drop(server.join().unwrap());
}

#[test]
fn stale_file_other_program() {
    let dir = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let path = file_for_port(dir.path(), listener.local_addr().unwrap().port());
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 1024];
        let _ = stream.read(&mut request).unwrap();
        stream.write_all(b"HTTP/1.1 400\r\n").unwrap();
    });
    let begin = Instant::now();
    assert_eq!(send(&path, &existing("Test2")), Handover::NoInstance);
    assert!(begin.elapsed() < Duration::from_secs(3));
    server.join().unwrap();
}

#[test]
fn wrong_token_is_ignored() {
    let (_dir, _path, instance) = start();
    let request = b"RIOTDROID 1 00000000000000000000000000000000\ncompte\nTest2\n";
    assert_eq!(raw(instance.addr(), request), b"");
    assert_empty(&instance.inbox);
}

#[test]
fn web_page_request_is_ignored() {
    let (_dir, _path, instance) = start();
    let request = b"POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\n\r\n";
    assert_eq!(raw(instance.addr(), request), b"");
    assert_empty(&instance.inbox);
}

#[test]
fn invalid_name_is_ignored() {
    let (_dir, path, instance) = start();
    for name in ["../x".to_string(), "a".repeat(33)] {
        let request = format!("RIOTDROID 1 {}\ncompte\n{name}\n", token(&path));
        assert_eq!(raw(instance.addr(), request.as_bytes()), b"");
    }
    assert_empty(&instance.inbox);
}

#[test]
fn huge_request_is_cut() {
    let (_dir, path, instance) = start();
    assert_eq!(raw(instance.addr(), &vec![b'a'; 1 << 20]), b"");
    assert_eq!(send(&path, &existing("Test2")), Handover::Accepted);
    assert_eq!(instance.inbox.next(), Some(arrived("Test2")));
}

#[test]
fn closing_instance_is_waited_for() {
    let (_dir, path, instance) = start();
    instance.inbox.close();
    let closer = thread::spawn(move || {
        thread::sleep(Duration::from_millis(700));
        drop(instance);
    });
    let said = RefCell::new(Vec::new());
    let say = |line: &str| said.borrow_mut().push(line.to_string());
    assert_eq!(
        hand_over(&path, &existing("Test2"), &say).unwrap(),
        Handover::NoInstance
    );
    assert_eq!(
        *said.borrow(),
        ["RiotDroid est en train de se fermer, un instant…"]
    );
    closer.join().unwrap();
}

#[test]
fn drop_keeps_a_newer_file() {
    let (dir, path, instance) = start();
    file_for_port(dir.path(), 1);
    let newer = std::fs::read_to_string(&path).unwrap();
    drop(instance);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), newer);
}

#[test]
fn listens_on_loopback_only() {
    let (_dir, path, instance) = start();
    assert_eq!(instance.addr().ip(), IpAddr::V4(Ipv4Addr::LOCALHOST));
    assert_eq!(token(&path).len(), 32);
    assert!(token(&path).chars().all(|c| c.is_ascii_hexdigit()));
}
