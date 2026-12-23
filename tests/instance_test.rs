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
    Selection::Existing(Account::new(name.to_string(), 11))
}

/// Le protocole ne transporte que le nom : l'utilisateur vaut 0 à l'arrivée.
fn arrived(name: &str) -> Selection {
    Selection::Existing(Account::new(name.to_string(), 0))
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
fn received_request_wins_over_stop() {
    let (_dir, path, instance) = start();
    assert_eq!(send(&path, &existing("Un")), Handover::Accepted);
    assert_eq!(send(&path, &existing("Deux")), Handover::Accepted);
    assert_eq!(instance.inbox.next_until(&|| true), Some(arrived("Deux")));
    assert_eq!(instance.inbox.next_until(&|| true), None);
    // `next_until` ne ferme pas la boîte.
    assert_eq!(send(&path, &existing("Trois")), Handover::Accepted);
}

#[test]
fn close_and_take_returns_the_latest_request() {
    let (_dir, path, instance) = start();
    assert_eq!(send(&path, &existing("Un")), Handover::Accepted);
    assert_eq!(send(&path, &existing("Deux")), Handover::Accepted);
    // Déjà fermée par la fin du travail : la demande acceptée n'est pas perdue.
    instance.inbox.close();
    assert_eq!(instance.inbox.close_and_take(), Some(arrived("Deux")));
    assert_eq!(instance.inbox.close_and_take(), None);
}

#[test]
fn close_and_take_refuses_later_requests() {
    let (_dir, path, instance) = start();
    assert_eq!(instance.inbox.close_and_take(), None);
    let request = format!("RIOTDROID 1 {}\ncompte\nTest\n", token(&path));
    assert_eq!(
        raw(instance.addr(), request.as_bytes()),
        b"RIOTDROID FERMETURE\n"
    );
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

/// Programme muet : accepte les connexions, les garde et ne répond jamais.
fn silent_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        let _held: Vec<_> = listener.incoming().collect();
    });
    port
}

/// Lance un RiotDroid après `delay` ; il reste ouvert jusqu'à la fin du test.
fn launch(path: &Path, name: &str, delay: Duration) -> thread::JoinHandle<Role> {
    let (path, sel) = (path.to_path_buf(), existing(name));
    thread::spawn(move || {
        thread::sleep(delay);
        join(&path, &sel, &|_| {}).unwrap()
    })
}

/// La seule instance parmi les rôles obtenus ; les autres ont transmis.
fn only_instance(roles: Vec<Role>) -> Instance {
    let count = roles.len();
    let mut instances: Vec<Instance> = roles
        .into_iter()
        .filter_map(|role| match role {
            Role::First(instance) => Some(instance),
            Role::Handed => None,
            Role::Alone(e) => panic!("{e:#}"),
        })
        .collect();
    assert_eq!(instances.len(), 1, "{count} lancements");
    instances.pop().unwrap()
}

#[test]
fn two_launches_on_a_silent_stale_port_make_one_instance() {
    let dir = tempfile::tempdir().unwrap();
    let path = file_for_port(dir.path(), silent_port());
    let a = launch(&path, "Un", Duration::ZERO);
    let b = launch(&path, "Deux", Duration::from_millis(400));
    let instance = only_instance(vec![a.join().unwrap(), b.join().unwrap()]);
    assert_eq!(instance.inbox.next(), Some(arrived("Deux")));
}

#[test]
fn simultaneous_launches_make_one_instance() {
    for _ in 0..5 {
        let dir = tempfile::tempdir().unwrap();
        let path = file_for_port(dir.path(), silent_port());
        let launches: Vec<_> = (0..4)
            .map(|_| launch(&path, "Test2", Duration::ZERO))
            .collect();
        only_instance(launches.into_iter().map(|l| l.join().unwrap()).collect());
    }
}

/// Sous Windows, un fichier ouvert en lecture ne peut pas être remplacé tout de
/// suite.
#[test]
fn start_succeeds_while_the_file_is_being_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = file_for_port(dir.path(), 1);
    let reader = std::fs::File::open(&path).unwrap();
    let release = thread::spawn(move || {
        thread::sleep(Duration::from_millis(200));
        drop(reader);
    });
    Instance::start(&path).unwrap();
    release.join().unwrap();
}

#[test]
fn second_instance_cannot_start() {
    let (_dir, path, instance) = start();
    let before = std::fs::read_to_string(&path).unwrap();
    assert!(Instance::start(&path).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    drop(instance);
    Instance::start(&path).unwrap();
}

#[test]
fn new_token_during_an_exchange_is_followed() {
    let dir = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let path = file_for_port(dir.path(), port);
    let server = {
        let path = path.clone();
        thread::spawn(move || {
            // Coupe sans répondre, après avoir remplacé le fichier.
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            let _ = stream.read(&mut request).unwrap();
            std::fs::write(&path, format!("port = {port}\njeton = \"nouveau\"\n")).unwrap();
            drop(stream);
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut request).unwrap();
            stream.write_all(b"RIOTDROID OK\n").unwrap();
        })
    };
    assert_eq!(send(&path, &existing("Test2")), Handover::Accepted);
    server.join().unwrap();
}

#[test]
fn claim_removes_only_its_own_file() {
    let (dir, path, instance) = start();
    let claim = instance.claim();
    file_for_port(dir.path(), 1);
    claim.remove_file();
    assert!(path.exists());
    drop(instance);
    std::fs::remove_file(&path).unwrap();
    let instance = Instance::start(&path).unwrap();
    instance.claim().remove_file();
    assert!(!path.exists());
}

#[test]
fn is_open_follows_the_lock() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("absent").join("instance.toml");
    assert!(!is_open(&path));
    assert!(!path.parent().unwrap().exists(), "rien n'est créé");
    let instance = Instance::start(&path).unwrap();
    assert!(is_open(&path));
    drop(instance);
    assert!(!is_open(&path));
    // Le verrou n'est pas gardé.
    Instance::start(&path).unwrap();
}

#[test]
fn close_request_is_accepted_with_the_token() {
    let (_dir, path, instance) = start();
    ask_close(&path).unwrap();
    assert!(instance.inbox.close_asked());
}

#[test]
fn close_request_with_wrong_token_is_ignored() {
    let (_dir, _path, instance) = start();
    let request = b"RIOTDROID 1 00000000000000000000000000000000\nfermer\n";
    assert_eq!(raw(instance.addr(), request), b"");
    assert!(!instance.inbox.close_asked());
}

#[test]
fn close_request_without_instance_says_so() {
    let dir = tempfile::tempdir().unwrap();
    assert!(ask_close(&dir.path().join("instance.toml")).is_err());
}
