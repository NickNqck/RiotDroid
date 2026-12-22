use anyhow::anyhow;
use riotdroid::camera_install::InstallState;
use riotdroid::instance::Instance;
use riotdroid::runner::{CommandRunner, FakeRunner, Output, SystemRunner};
use riotdroid::update::*;
use sha2::{Digest, Sha256};
use std::cell::{Cell, RefCell};
use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const DELAY: Duration = Duration::from_secs(3);
const OLD: &[u8] = b"ancien programme";
const NEW: &[u8] = b"nouveau programme";
const OLD_WINDOW: &[u8] = "ancienne fenêtre".as_bytes();
const NEW_WINDOW: &[u8] = "nouvelle fenêtre".as_bytes();
const ACCOUNTS: &str =
    "[[compte]]\nnom = \"Test\"\nutilisateur = 10\n\n[[compte]]\nnom = \"Élise\"\nutilisateur = 11\n";
const CONFIG: &str = "# mes réglages\ngrpc_port = 9000\n";

fn v(text: &str) -> Version {
    text.parse().unwrap()
}

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Serveur local qui répond à une seule demande par `answer`. Rend son adresse
/// et les chemins demandés.
fn serve(answer: impl FnOnce(TcpStream) + Send + 'static) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let paths = Arc::new(Mutex::new(Vec::new()));
    let seen = paths.clone();
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 2048];
            let n = stream.read(&mut buf).unwrap_or(0);
            let request = String::from_utf8_lossy(&buf[..n]).into_owned();
            let path = request.split(' ').nth(1).unwrap_or_default().to_string();
            seen.lock().unwrap().push(path);
            answer(stream);
        }
    });
    (base, paths)
}

fn reply(status: &str, body: &[u8]) -> Vec<u8> {
    let mut reply = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    reply.extend_from_slice(body);
    reply
}

fn serve_body(status: &str, body: &[u8]) -> (String, Arc<Mutex<Vec<String>>>) {
    let reply = reply(status, body);
    serve(move |mut stream| {
        let _ = stream.write_all(&reply);
    })
}

/// Serveur local qui donne `NEW` et `NEW_WINDOW` selon le nom demandé. Rend son
/// adresse et les chemins demandés.
fn serve_programs() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let paths = Arc::new(Mutex::new(Vec::new()));
    let seen = paths.clone();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut buf = [0u8; 2048];
            let n = stream.read(&mut buf).unwrap_or(0);
            let request = String::from_utf8_lossy(&buf[..n]).into_owned();
            let path = request.split(' ').nth(1).unwrap_or_default().to_string();
            let body = match path.rsplit('/').next() {
                Some("riotdroid.exe") => reply("200 OK", NEW),
                Some("riotdroidw.exe") => reply("200 OK", NEW_WINDOW),
                _ => reply("404 Not Found", b""),
            };
            seen.lock().unwrap().push(path);
            let _ = stream.write_all(&body);
        }
    });
    (base, paths)
}

/// `version.toml`, avec les mêmes empreinte et taille pour les deux programmes.
fn version_toml(version: &str, sha256: &str, size: u64) -> String {
    // Mêmes lignes que `installateur/construire.sh`.
    format!(
        "version = \"{version}\"\nsha256 = \"{sha256}\"\ntaille = {size}\n\
         fenetre_sha256 = \"{sha256}\"\nfenetre_taille = {size}\n"
    )
}

fn fetch(status: &str, body: &str) -> anyhow::Result<Latest> {
    let (base, _) = serve_body(status, body.as_bytes());
    fetch_latest(&base, DELAY)
}

// --- Versions et recherche --------------------------------------------------

#[test]
fn version_parsing() {
    assert_eq!(v("1.10.0"), Version(1, 10, 0));
    assert!(v("1.10.0") > v("1.9.9"));
    assert!(v("2.0.0") > v("1.99.99"));
    assert_eq!(v("1.10.0").to_string(), "1.10.0");
    for bad in [
        "",
        "1.0",
        "1.0.0.0",
        "v1.0.0",
        "1.0.0-beta",
        "1.0.0/../x",
        "+1.0.0",
        "1..0",
        "1.0.0 ",
        "01.0.0",
        "1.0.4294967296",
        "1.0.٣",
    ] {
        assert!(bad.parse::<Version>().is_err(), "{bad:?}");
    }
    assert_eq!(current().to_string(), env!("CARGO_PKG_VERSION"));
}

#[test]
fn fetch_reads_the_latest() {
    let sha256 = "aB".repeat(32);
    let window = "0c".repeat(32);
    let text = format!(
        "version = \"1.1.0\"\nsha256 = \"{sha256}\"\ntaille = 1234\n\
         fenetre_sha256 = \"{window}\"\nfenetre_taille = 5678\n"
    );
    let (base, paths) = serve_body("200 OK", text.as_bytes());
    assert_eq!(
        fetch_latest(&base, DELAY).unwrap(),
        Latest {
            version: Version(1, 1, 0),
            main: Asset { sha256, size: 1234 },
            window: Asset {
                sha256: window,
                size: 5678
            },
        }
    );
    assert_eq!(*paths.lock().unwrap(), ["/latest/download/version.toml"]);
}

#[test]
fn fetch_rejects_html_page() {
    let sha256 = "a".repeat(64);
    let good = version_toml("1.1.0", &sha256, 100_000_000);
    assert!(fetch("200 OK", &good).is_ok());
    assert!(fetch("200 OK", "<!DOCTYPE html><html>Connexion à l'hôtel</html>").is_err());
    assert!(fetch("404 Not Found", &good).is_err());
    for bad in [
        version_toml("1.1.0", &"a".repeat(63), 10),
        version_toml("1.1.0", &"g".repeat(64), 10),
        version_toml("1.1.0", &sha256, 100_000_001),
        version_toml("1.1.0", &sha256, 0),
        version_toml("1.1.0/../..", &sha256, 10),
        format!("{good}# {}\n", "x".repeat(4096)),
    ] {
        assert!(fetch("200 OK", &bad).is_err(), "{bad}");
    }
}

#[test]
fn description_without_window_is_refused() {
    let sha256 = "a".repeat(64);
    let main = format!("version = \"1.1.0\"\nsha256 = \"{sha256}\"\ntaille = 10\n");
    let hash = |hash: &str| format!("fenetre_sha256 = \"{hash}\"\n");
    for bad in [
        main.clone(),
        format!("{main}{}", hash(&sha256)),
        format!("{main}fenetre_taille = 10\n"),
        format!("{main}{}fenetre_taille = 10\n", hash(&"g".repeat(64))),
        format!("{main}{}fenetre_taille = 0\n", hash(&sha256)),
        format!("{main}{}fenetre_taille = 100000001\n", hash(&sha256)),
    ] {
        assert!(fetch("200 OK", &bad).is_err(), "{bad}");
    }
}

#[test]
fn fetch_rejects_slow_server() {
    // Muet, puis au compte-gouttes : le délai vaut pour toute la réponse.
    let silent = |stream: TcpStream| {
        std::thread::sleep(Duration::from_secs(10));
        drop(stream);
    };
    let drip = |mut stream: TcpStream| {
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n");
        while stream.write_all(b"#").is_ok() {
            std::thread::sleep(Duration::from_millis(500));
        }
    };
    for base in [serve(silent).0, serve(drip).0] {
        let begin = Instant::now();
        assert!(fetch_latest(&base, DELAY).is_err());
        assert!(begin.elapsed() < Duration::from_secs(4));
    }
}

#[test]
fn offer_cases() {
    let (old, new, newer) = (v("1.0.0"), v("1.1.0"), v("1.2.0"));
    assert_eq!(offer(old, new, None), Offer::Ask);
    assert_eq!(offer(old, new, Some(new)), Offer::Remind);
    assert_eq!(offer(old, newer, Some(new)), Offer::Ask);
    assert_eq!(offer(old, old, None), Offer::Nothing);
    assert_eq!(offer(new, old, None), Offer::Nothing);
    assert_eq!(offer(new, new, Some(new)), Offer::Nothing);
}

#[test]
fn skipped_version_is_remembered() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("RiotDroid");
    assert_eq!(skipped(&dir), None);
    skip(&dir, v("1.1.0")).unwrap();
    assert_eq!(skipped(&dir), Some(v("1.1.0")));
    assert_eq!(
        std::fs::read_to_string(dir.join("maj.toml")).unwrap(),
        "ignoree = \"1.1.0\"\n"
    );
    skip(&dir, v("1.2.0")).unwrap();
    assert_eq!(skipped(&dir), Some(v("1.2.0")));
    std::fs::write(dir.join("maj.toml"), "abîmé").unwrap();
    assert_eq!(skipped(&dir), None);
}

// --- Pose -------------------------------------------------------------------

/// Copie installée, avec ses comptes, dans des dossiers temporaires.
struct Pc {
    _tmp: tempfile::TempDir,
    program: PathBuf,
    config: PathBuf,
}

impl Pc {
    fn new() -> Pc {
        let tmp = tempfile::tempdir().unwrap();
        let program = tmp.path().join("Programs é").join("RiotDroid");
        let config = tmp.path().join("Roaming").join("RiotDroid");
        std::fs::create_dir_all(&program).unwrap();
        std::fs::create_dir_all(&config).unwrap();
        std::fs::write(program.join("riotdroid.exe"), OLD).unwrap();
        std::fs::write(program.join("riotdroidw.exe"), OLD_WINDOW).unwrap();
        std::fs::write(program.join("Desinstaller.exe"), "").unwrap();
        std::fs::write(config.join("comptes.toml"), ACCOUNTS).unwrap();
        std::fs::write(config.join("config.toml"), CONFIG).unwrap();
        Pc {
            _tmp: tmp,
            program,
            config,
        }
    }

    fn exe(&self) -> PathBuf {
        self.program.join("riotdroid.exe")
    }

    fn read(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.program.join(name)).unwrap()
    }

    /// Met à jour vers la 1.1.0, servie avec `NEW` et `NEW_WINDOW`.
    fn apply(&self, r: &dyn CommandRunner) -> anyhow::Result<()> {
        self.apply_latest(r, &latest(v("1.1.0")))
    }

    fn apply_latest(&self, r: &dyn CommandRunner, latest: &Latest) -> anyhow::Result<()> {
        let (base, _) = serve_programs();
        apply(r, &base, &self.exe(), &self.config, latest)
    }

    /// Les anciens programmes marchent toujours, les comptes n'ont pas bougé et il ne
    /// reste rien de l'essai.
    fn assert_untouched(&self) {
        assert_eq!(self.read("riotdroid.exe"), OLD);
        assert_eq!(self.read("riotdroidw.exe"), OLD_WINDOW);
        let mut names: Vec<_> = std::fs::read_dir(&self.program)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(
            names,
            ["Desinstaller.exe", "riotdroid.exe", "riotdroidw.exe"]
        );
        self.assert_accounts_untouched();
    }

    fn assert_accounts_untouched(&self) {
        let read = |name: &str| std::fs::read(self.config.join(name)).unwrap();
        assert_eq!(read("comptes.toml"), ACCOUNTS.as_bytes());
        assert_eq!(read("config.toml"), CONFIG.as_bytes());
    }
}

fn latest(version: Version) -> Latest {
    Latest {
        version,
        main: Asset {
            sha256: sha(NEW),
            size: NEW.len() as u64,
        },
        window: Asset {
            sha256: sha(NEW_WINDOW),
            size: NEW_WINDOW.len() as u64,
        },
    }
}

fn out(status: i32, stdout: &str) -> Output {
    Output {
        status,
        stdout: stdout.to_string(),
        stderr: String::new(),
    }
}

/// Nouveau `riotdroid.exe` qui répond `version` et `accounts`, avec une bonne
/// fenêtre des comptes.
fn new_exe(version: &str, accounts: Output) -> FakeRunner {
    new_exes(version, "riotdroidw 1.1.0\r\n", accounts)
}

fn new_exes(version: &str, window: &str, accounts: Output) -> FakeRunner {
    let r = FakeRunner::new();
    r.expect("riotdroidw.nouveau.exe", &["--version"], out(0, window));
    r.expect("riotdroid.nouveau.exe", &["--version"], out(0, version));
    r.expect("riotdroid.nouveau.exe", &["comptes"], accounts);
    r.expect("reg", &["add"], out(0, ""));
    r
}

fn good_exe() -> FakeRunner {
    new_exe("riotdroid 1.1.0\r\n", out(0, "Test\r\nÉlise\r\n"))
}

#[test]
fn both_programs_are_replaced() {
    let pc = Pc::new();
    let r = good_exe();
    let (base, paths) = serve_programs();
    apply(&r, &base, &pc.exe(), &pc.config, &latest(v("1.1.0"))).unwrap();
    assert_eq!(pc.read("riotdroid.exe"), NEW);
    assert_eq!(pc.read("riotdroid.ancien.exe"), OLD);
    assert_eq!(pc.read("riotdroidw.exe"), NEW_WINDOW);
    assert_eq!(pc.read("riotdroidw.ancien.exe"), OLD_WINDOW);
    // Ni « .nouveau.exe », ni « .part ».
    assert_eq!(std::fs::read_dir(&pc.program).unwrap().count(), 5);
    let mut paths = paths.lock().unwrap().clone();
    paths.sort();
    assert_eq!(
        paths,
        [
            "/download/v1.1.0/riotdroid.exe",
            "/download/v1.1.0/riotdroidw.exe"
        ]
    );
    // Essayés avant l'échange, et la liste des comptes par `riotdroid` seul.
    let asked = |name: &str| -> Vec<OsString> {
        r.calls()
            .into_iter()
            .filter(|(program, _)| program.ends_with(name))
            .flat_map(|(_, args)| args)
            .collect()
    };
    assert_eq!(asked("riotdroid.nouveau.exe"), ["--version", "comptes"]);
    assert_eq!(asked("riotdroidw.nouveau.exe"), ["--version"]);
    let (_, reg) = r.calls().pop().unwrap();
    let expected = [
        "add",
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\RiotDroid",
        "/v",
        "DisplayVersion",
        "/t",
        "REG_SZ",
        "/d",
        "1.1.0",
        "/f",
    ];
    assert_eq!(reg, expected.map(OsString::from));
}

#[test]
fn clean_old_removes_both() {
    // Donné par l'un ou l'autre programme.
    for caller in ["riotdroid.exe", "riotdroidw.exe"] {
        let pc = Pc::new();
        pc.apply(&good_exe()).unwrap();
        for _ in 0..2 {
            clean_old(&pc.program.join(caller));
            assert!(!pc.program.join("riotdroid.ancien.exe").exists());
            assert!(!pc.program.join("riotdroidw.ancien.exe").exists());
            assert_eq!(pc.read("riotdroid.exe"), NEW);
            assert_eq!(pc.read("riotdroidw.exe"), NEW_WINDOW);
        }
    }
    // L'ancien d'un programme absent est le seul qui marche : il est gardé.
    for (missing, kept, removed) in [
        (
            "riotdroid.exe",
            "riotdroid.ancien.exe",
            "riotdroidw.ancien.exe",
        ),
        (
            "riotdroidw.exe",
            "riotdroidw.ancien.exe",
            "riotdroid.ancien.exe",
        ),
    ] {
        let pc = Pc::new();
        pc.apply(&good_exe()).unwrap();
        std::fs::remove_file(pc.program.join(missing)).unwrap();
        clean_old(&pc.exe());
        assert!(pc.program.join(kept).exists());
        assert!(!pc.program.join(removed).exists());
    }
}

#[test]
fn window_program_missing_before() {
    let pc = Pc::new();
    std::fs::remove_file(pc.program.join("riotdroidw.exe")).unwrap();
    pc.apply(&good_exe()).unwrap();
    assert_eq!(pc.read("riotdroid.exe"), NEW);
    assert_eq!(pc.read("riotdroidw.exe"), NEW_WINDOW);
    assert!(!pc.program.join("riotdroidw.ancien.exe").exists());
}

#[test]
fn corrupt_window_program_changes_nothing() {
    let pc = Pc::new();
    let r = good_exe();
    let mut bad = latest(v("1.1.0"));
    bad.window.sha256 = "0".repeat(64);
    let err = format!("{:#}", pc.apply_latest(&r, &bad).unwrap_err());
    assert!(err.contains("corrompu"), "{err}");
    pc.assert_untouched();
    let launched =
        |(program, _): &(PathBuf, Vec<OsString>)| program.ends_with("riotdroidw.nouveau.exe");
    assert!(
        !r.calls().iter().any(launched),
        "programme non vérifié lancé"
    );
}

#[test]
fn window_program_of_another_version() {
    for window in [
        "riotdroidw 9.9.9\n",
        // `riotdroid.exe` publié sous le nom de la fenêtre.
        "riotdroid 1.1.0\n",
        "",
    ] {
        let pc = Pc::new();
        let r = new_exes("riotdroid 1.1.0\n", window, out(0, "Test\nÉlise\n"));
        assert!(pc.apply(&r).is_err(), "{window:?}");
        pc.assert_untouched();
    }
}

#[test]
fn apply_succeeds_without_the_registry() {
    let pc = Pc::new();
    let r = FakeRunner::new();
    r.expect(
        "riotdroidw.nouveau.exe",
        &["--version"],
        out(0, "riotdroidw 1.1.0\n"),
    );
    r.expect(
        "riotdroid.nouveau.exe",
        &["--version"],
        out(0, "riotdroid 1.1.0\n"),
    );
    r.expect(
        "riotdroid.nouveau.exe",
        &["comptes"],
        out(0, "Test\nÉlise\n"),
    );
    pc.apply(&r).unwrap();
    assert_eq!(pc.read("riotdroid.exe"), NEW);
}

#[test]
fn apply_backs_up_accounts() {
    let pc = Pc::new();
    pc.apply(&good_exe()).unwrap();
    let saved = pc.config.join("sauvegardes").join(current().to_string());
    let read = |name: &str| std::fs::read(saved.join(name)).unwrap();
    assert_eq!(read("comptes.toml"), ACCOUNTS.as_bytes());
    assert_eq!(read("config.toml"), CONFIG.as_bytes());
    pc.assert_accounts_untouched();
}

#[test]
fn apply_stops_without_a_backup() {
    let pc = Pc::new();
    // Un fichier à la place du dossier des sauvegardes.
    std::fs::write(pc.config.join("sauvegardes"), "").unwrap();
    assert!(pc.apply(&good_exe()).is_err());
    pc.assert_untouched();
}

#[test]
fn apply_without_any_account() {
    let pc = Pc::new();
    std::fs::remove_file(pc.config.join("comptes.toml")).unwrap();
    std::fs::remove_file(pc.config.join("config.toml")).unwrap();
    pc.apply(&new_exe("riotdroid 1.1.0\n", out(0, "Aucun compte.\n")))
        .unwrap();
    assert_eq!(pc.read("riotdroid.exe"), NEW);
    assert!(!pc.config.join("comptes.toml").exists());
}

#[test]
fn apply_refuses_unreadable_accounts() {
    let pc = Pc::new();
    let saved = pc.config.join("sauvegardes").join(current().to_string());
    std::fs::create_dir_all(&saved).unwrap();
    std::fs::write(saved.join("comptes.toml"), ACCOUNTS).unwrap();
    std::fs::write(pc.config.join("comptes.toml"), "abîmé").unwrap();
    let (base, paths) = serve_programs();
    let err = apply(
        &good_exe(),
        &base,
        &pc.exe(),
        &pc.config,
        &latest(v("1.1.0")),
    )
    .unwrap_err();
    assert!(format!("{err:#}").contains("comptes.toml illisible"));
    assert_eq!(pc.read("riotdroid.exe"), OLD);
    let read = |path: PathBuf| std::fs::read_to_string(path).unwrap();
    assert_eq!(read(pc.config.join("comptes.toml")), "abîmé");
    // La bonne sauvegarde reste, et rien n'a été téléchargé.
    assert_eq!(read(saved.join("comptes.toml")), ACCOUNTS);
    assert!(paths.lock().unwrap().is_empty());
}

#[test]
fn backup_replaces_the_previous_one_and_leaves_no_other_file() {
    let pc = Pc::new();
    let saved = pc.config.join("sauvegardes").join(current().to_string());
    std::fs::create_dir_all(&saved).unwrap();
    std::fs::write(saved.join("comptes.toml"), "vieux").unwrap();
    pc.apply(&good_exe()).unwrap();
    assert_eq!(
        std::fs::read_to_string(saved.join("comptes.toml")).unwrap(),
        ACCOUNTS
    );
    assert_eq!(std::fs::read_dir(&saved).unwrap().count(), 2);
}

#[test]
fn apply_stops_an_oversized_download() {
    let pc = Pc::new();
    // Bonne empreinte, mais plus gros qu'annoncé.
    let mut small = latest(v("1.1.0"));
    small.main.size -= 1;
    assert!(pc.apply_latest(&good_exe(), &small).is_err());
    pc.assert_untouched();
    let mut small = latest(v("1.1.0"));
    small.window.size -= 1;
    assert!(pc.apply_latest(&good_exe(), &small).is_err());
    pc.assert_untouched();
}

#[test]
fn apply_refuses_bad_hash() {
    let pc = Pc::new();
    let r = good_exe();
    let mut bad = latest(v("1.1.0"));
    bad.main.sha256 = "0".repeat(64);
    let err = format!("{:#}", pc.apply_latest(&r, &bad).unwrap_err());
    assert!(
        err.contains("corrompu") && err.contains("riotdroid maj"),
        "{err}"
    );
    assert!(!err.contains("setup"), "{err}");
    pc.assert_untouched();
    let launched =
        |(program, _): &(PathBuf, Vec<OsString>)| program.ends_with("riotdroid.nouveau.exe");
    assert!(
        !r.calls().iter().any(launched),
        "programme non vérifié lancé"
    );
}

#[test]
fn apply_refuses_interrupted_download() {
    let pc = Pc::new();
    let (base, _) = serve(|mut stream| {
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 17\r\n\r\nnouveau");
    });
    let latest = latest(v("1.1.0"));
    assert!(apply(&good_exe(), &base, &pc.exe(), &pc.config, &latest).is_err());
    pc.assert_untouched();
}

#[test]
fn apply_refuses_wrong_version() {
    for r in [
        new_exe("riotdroid 1.0.9\n", out(0, "Test\nÉlise\n")),
        new_exe("autre 1.1.0\n", out(0, "Test\nÉlise\n")),
        new_exe("riotdroid 1.1.0-beta\n", out(0, "Test\nÉlise\n")),
    ] {
        let pc = Pc::new();
        assert!(pc.apply(&r).is_err());
        pc.assert_untouched();
    }
}

#[test]
fn apply_refuses_when_accounts_differ() {
    let version = "riotdroid 1.1.0\n";
    for accounts in [
        out(0, "Test\n"),
        out(0, "Test\nElise\n"),
        out(0, "Test\nÉlise\nSmurf\n"),
        out(0, "Aucun compte.\n"),
        out(1, "Test\nÉlise\n"),
    ] {
        let pc = Pc::new();
        assert!(pc.apply(&new_exe(version, accounts)).is_err());
        pc.assert_untouched();
    }
    // Aucune réponse programmée : le nouveau programme ne démarre pas.
    let pc = Pc::new();
    assert!(pc.apply(&FakeRunner::new()).is_err());
    pc.assert_untouched();
}

/// Lance `then` après la liste des comptes, dernier contrôle avant l'échange.
struct AfterChecks<F: Fn()> {
    inner: FakeRunner,
    then: F,
}

impl<F: Fn()> CommandRunner for AfterChecks<F> {
    fn run(
        &self,
        program: &Path,
        args: &[&OsStr],
        env: &[(&str, &OsStr)],
    ) -> anyhow::Result<Output> {
        let out = self.inner.run(program, args, env);
        if args == [OsStr::new("comptes")] {
            (self.then)();
        }
        out
    }

    fn run_with_stdin(
        &self,
        _: &Path,
        _: &[&OsStr],
        _: &[(&str, &OsStr)],
        _: &str,
    ) -> anyhow::Result<Output> {
        unreachable!()
    }

    fn run_interactive(&self, _: &Path, _: &[&OsStr], _: &[(&str, &OsStr)]) -> anyhow::Result<i32> {
        unreachable!()
    }

    fn spawn(
        &self,
        _: &Path,
        _: &[&OsStr],
        _: &[(&str, &OsStr)],
        _: Option<&Path>,
    ) -> anyhow::Result<Child> {
        unreachable!()
    }
}

#[test]
fn apply_rolls_back_failed_swap() {
    let pc = Pc::new();
    let new = pc.program.join("riotdroid.nouveau.exe");
    // Un antivirus retire le nouveau programme : le second renommage échoue.
    let r = AfterChecks {
        inner: good_exe(),
        then: || std::fs::remove_file(&new).unwrap(),
    };
    assert!(pc.apply(&r).is_err());
    pc.assert_untouched();
}

/// Un antivirus examine le nouveau programme juste après son essai.
#[cfg(windows)]
#[test]
fn apply_waits_for_a_file_held_by_windows() {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 1;
    let hold = |file: PathBuf, time: Duration| {
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(file)
            .unwrap();
        std::thread::spawn(move || {
            std::thread::sleep(time);
            drop(held);
        });
    };
    // Un instant : la mise à jour réussit. Trop longtemps : l'ancien reste.
    for (seconds, updated) in [(1, true), (5, false)] {
        let pc = Pc::new();
        let new = pc.program.join("riotdroid.nouveau.exe");
        let r = AfterChecks {
            inner: good_exe(),
            then: || hold(new.clone(), Duration::from_secs(seconds)),
        };
        assert_eq!(pc.apply(&r).is_ok(), updated);
        if updated {
            assert_eq!(pc.read("riotdroid.exe"), NEW);
        } else {
            pc.assert_untouched();
        }
    }
}

#[test]
fn apply_keeps_the_program_when_the_old_name_is_taken() {
    let pc = Pc::new();
    // Un dossier porte le nom : ni supprimé, ni remplacé.
    let old = pc.program.join("riotdroid.ancien.exe");
    std::fs::create_dir(&old).unwrap();
    std::fs::write(old.join("x"), "").unwrap();
    assert!(pc.apply(&good_exe()).is_err());
    assert_eq!(pc.read("riotdroid.exe"), OLD);
    assert_eq!(pc.read("riotdroidw.exe"), OLD_WINDOW);
    assert!(!pc.program.join("riotdroid.nouveau.exe").exists());
    assert!(!pc.program.join("riotdroidw.nouveau.exe").exists());
}

#[test]
fn apply_survives_leftovers() {
    let pc = Pc::new();
    for name in [
        "riotdroid.nouveau.exe",
        "riotdroid.nouveau.exe.part",
        "riotdroid.ancien.exe",
        "riotdroidw.nouveau.exe",
        "riotdroidw.nouveau.exe.part",
        "riotdroidw.ancien.exe",
    ] {
        std::fs::write(pc.program.join(name), "reste").unwrap();
    }
    pc.apply(&good_exe()).unwrap();
    assert_eq!(pc.read("riotdroid.exe"), NEW);
    assert_eq!(pc.read("riotdroid.ancien.exe"), OLD);
    assert_eq!(pc.read("riotdroidw.exe"), NEW_WINDOW);
    assert_eq!(pc.read("riotdroidw.ancien.exe"), OLD_WINDOW);
    assert_eq!(std::fs::read_dir(&pc.program).unwrap().count(), 5);
}

#[test]
fn only_one_update_at_a_time() {
    let pc = Pc::new();
    // Même verrou que l'instance : `maj.lock`, à côté de `maj.toml`.
    let held = Instance::start(&pc.config.join("maj.toml")).unwrap();
    let r = good_exe();
    let err = pc.apply(&r).unwrap_err();
    assert_eq!(err.to_string(), "Une mise à jour est déjà en cours.");
    assert!(r.calls().is_empty());
    pc.assert_untouched();
    drop(held);
    pc.apply(&r).unwrap();
}

#[test]
fn second_yes_does_not_update_again() {
    let pc = Pc::new();
    pc.apply(&good_exe()).unwrap();
    let saved = pc.config.join("sauvegardes").join(current().to_string());
    std::fs::write(saved.join("comptes.toml"), "première copie").unwrap();
    // D'autres RiotDroid, encore en 1.0.0, avaient posé la même question ; la
    // version posée depuis peut être plus récente que celle qu'ils ont vue.
    for installed in ["riotdroid 1.1.0\n", "riotdroid 1.2.0\n"] {
        let r = good_exe();
        r.expect("riotdroid.exe", &["--version"], out(0, installed));
        apply(
            &r,
            "http://127.0.0.1:1",
            &pc.exe(),
            &pc.config,
            &latest(v("1.1.0")),
        )
        .unwrap();
        assert_eq!(r.calls().len(), 1);
    }
    assert_eq!(pc.read("riotdroid.exe"), NEW);
    assert_eq!(pc.read("riotdroid.ancien.exe"), OLD);
    assert_eq!(
        std::fs::read_to_string(saved.join("comptes.toml")).unwrap(),
        "première copie"
    );
}

#[test]
fn only_the_installed_copy_is_updated() {
    let pc = Pc::new();
    let latest = latest(v("1.1.0"));
    let old = pc.program.join("riotdroid.ancien.exe");
    std::fs::write(&old, OLD).unwrap();
    assert!(apply(&good_exe(), "http://127.0.0.1:1", &old, &pc.config, &latest).is_err());
    std::fs::remove_file(&old).unwrap();
    std::fs::remove_file(pc.program.join("Desinstaller.exe")).unwrap();
    let err = pc.apply(&good_exe()).unwrap_err();
    assert!(err.to_string().contains("installateur"), "{err}");
    assert_eq!(pc.read("riotdroid.exe"), OLD);
    assert!(!pc.config.join("sauvegardes").exists());
}

/// Les vrais programmes, copiés sous leur nom d'essai, répondent ce que `apply`
/// attend.
#[test]
fn real_programs_pass_the_version_check() {
    let tmp = tempfile::tempdir().unwrap();
    let version = |program: &str, name: &str| {
        let copy = tmp.path().join(name);
        std::fs::copy(program, &copy).unwrap();
        SystemRunner
            .run(&copy, &[OsStr::new("--version")], &[])
            .unwrap()
            .stdout
    };
    let main = version(env!("CARGO_BIN_EXE_riotdroid"), "riotdroid.nouveau.exe");
    let window = version(env!("CARGO_BIN_EXE_riotdroidw"), "riotdroidw.nouveau.exe");
    let pc = Pc::new();
    pc.apply_latest(
        &new_exes(&main, &window, out(0, "Test\nÉlise\n")),
        &latest(current()),
    )
    .unwrap();
}

/// `comptes` lit un dossier temporaire (`XDG_CONFIG_HOME`), jamais le vrai.
#[cfg(target_os = "linux")]
#[test]
fn real_program_passes_the_accounts_check() {
    for with_accounts in [true, false] {
        let pc = Pc::new();
        if !with_accounts {
            std::fs::remove_file(pc.config.join("comptes.toml")).unwrap();
        }
        let list = SystemRunner
            .run(
                Path::new(env!("CARGO_BIN_EXE_riotdroid")),
                &[OsStr::new("comptes")],
                &[("XDG_CONFIG_HOME", pc.config.parent().unwrap().as_os_str())],
            )
            .unwrap();
        assert_eq!(list.stdout.contains("Élise"), with_accounts);
        pc.apply(&new_exe("riotdroid 1.1.0\n", list)).unwrap();
    }
}

// --- Au lancement -----------------------------------------------------------

const QUESTION: &str =
    "RiotDroid 1.1.0 est disponible (tu as la 1.0.0). L'installer maintenant ? (O/n)";
const REMINDER: &str = "RiotDroid 1.1.0 est disponible : « riotdroid maj » pour l'installer.";

/// Ce qui s'est passé pendant `at_launch`, avec la 1.1.0 publiée.
struct Launch {
    outcome: Outcome,
    asked: Vec<String>,
    said: Vec<String>,
    applied: Vec<Version>,
}

fn launch(
    config: &Path,
    yes: bool,
    fetched: anyhow::Result<Latest>,
    apply: impl Fn() -> anyhow::Result<()>,
) -> Launch {
    let fetched = RefCell::new(Some(fetched));
    let (asked, said, applied) = <(RefCell<Vec<_>>, RefCell<Vec<_>>, RefCell<Vec<_>>)>::default();
    let outcome = at_launch(
        v("1.0.0"),
        &|| fetched.borrow_mut().take().unwrap(),
        config,
        &|question| {
            asked.borrow_mut().push(question.to_string());
            yes
        },
        &|latest| {
            applied.borrow_mut().push(latest.version);
            apply()
        },
        &|line| said.borrow_mut().push(line.to_string()),
    );
    Launch {
        outcome,
        asked: asked.into_inner(),
        said: said.into_inner(),
        applied: applied.into_inner(),
    }
}

#[test]
fn launch_offline_says_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let l = launch(tmp.path(), true, Err(anyhow!("pas de réseau")), || Ok(()));
    assert_eq!(l.outcome, Outcome::Continue);
    assert!(l.said.is_empty() && l.asked.is_empty() && l.applied.is_empty());
}

#[test]
fn launch_without_a_newer_version_says_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let l = launch(tmp.path(), true, Ok(latest(v("1.0.0"))), || Ok(()));
    assert_eq!(l.outcome, Outcome::Continue);
    assert!(l.said.is_empty() && l.asked.is_empty() && l.applied.is_empty());
}

#[test]
fn launch_accepts() {
    let tmp = tempfile::tempdir().unwrap();
    let l = launch(tmp.path(), true, Ok(latest(v("1.1.0"))), || Ok(()));
    assert_eq!(l.asked, [QUESTION]);
    assert_eq!(l.applied, [v("1.1.0")]);
    assert_eq!(l.outcome, Outcome::Relaunch);
    assert_eq!(skipped(tmp.path()), None);
}

#[test]
fn launch_refuses_once() {
    let tmp = tempfile::tempdir().unwrap();
    let first = launch(tmp.path(), false, Ok(latest(v("1.1.0"))), || Ok(()));
    assert_eq!(first.outcome, Outcome::Continue);
    assert_eq!(first.asked, [QUESTION]);
    assert_eq!(first.said, [REMINDER]);
    assert!(first.applied.is_empty());
    assert_eq!(skipped(tmp.path()), Some(v("1.1.0")));

    let next = launch(tmp.path(), true, Ok(latest(v("1.1.0"))), || Ok(()));
    assert_eq!(next.outcome, Outcome::Continue);
    assert!(next.asked.is_empty() && next.applied.is_empty());
    assert_eq!(next.said, [REMINDER]);
}

#[test]
fn launch_failed_update_continues() {
    // Avec ou sans point final dans la cause, jamais « .. ».
    for cause in ["disque plein", "Une mise à jour est déjà en cours."] {
        let tmp = tempfile::tempdir().unwrap();
        let l = launch(tmp.path(), true, Ok(latest(v("1.1.0"))), || {
            Err(anyhow!(cause))
        });
        assert_eq!(l.outcome, Outcome::Continue);
        let cause = cause.trim_end_matches('.');
        assert_eq!(
            l.said,
            [format!(
                "⚠ Mise à jour impossible : {cause}. RiotDroid 1.0.0 continue."
            )]
        );
        assert_eq!(skipped(tmp.path()), None);
    }
}

#[test]
fn launch_stops_when_the_program_is_gone() {
    let tmp = tempfile::tempdir().unwrap();
    let error = || NotRestored {
        dir: PathBuf::from("dossier"),
        program: "riotdroid.exe",
        replaced: false,
    };
    let expected = format!("✘ {}", error());
    let l = launch(tmp.path(), true, Ok(latest(v("1.1.0"))), || {
        Err(error().into())
    });
    assert_eq!(l.outcome, Outcome::Stop);
    assert_eq!(l.said, [expected]);
}

#[test]
fn only_enter_or_yes_accepts() {
    for yes in ["\n", "\r\n", "o\n", "O\r\n", " oui \n"] {
        assert!(is_yes(yes), "{yes:?}");
    }
    // Ligne vide sans retour : l'entrée est finie.
    for no in ["", "n\n", "non\n", "y\n", "?\n"] {
        assert!(!is_yes(no), "{no:?}");
    }
}

#[test]
fn changed_camera_is_offered() {
    const ASK: &str = "La caméra RiotDroid a changé. La mettre à jour ? Windows demandera les \
                       droits administrateur. (O/n)";
    let run = |state, yes: bool, fails: bool| {
        let (asked, installed, said) =
            <(RefCell<Vec<String>>, Cell<u32>, RefCell<Vec<String>>)>::default();
        offer_camera(
            state,
            &|q| {
                asked.borrow_mut().push(q.to_string());
                yes
            },
            &|| {
                installed.set(installed.get() + 1);
                if fails {
                    Err(anyhow!("refusé"))
                } else {
                    Ok(())
                }
            },
            &|line| said.borrow_mut().push(line.to_string()),
        );
        (asked.into_inner(), installed.get(), said.into_inner())
    };
    for state in [None, Some(InstallState::Missing), Some(InstallState::Ready)] {
        assert_eq!(run(state, true, false), (vec![], 0, vec![]));
    }
    let outdated = Some(InstallState::Outdated);
    let asked = vec![ASK.to_string()];
    assert_eq!(run(outdated, false, false), (asked.clone(), 0, vec![]));
    assert_eq!(
        run(outdated, true, false),
        (
            asked.clone(),
            1,
            vec!["Caméra RiotDroid mise à jour.".to_string()]
        )
    );
    assert_eq!(
        run(outdated, true, true),
        (
            asked,
            1,
            vec!["⚠ Caméra non mise à jour : refusé".to_string()]
        )
    );
}

/// `maj` hors d'une copie installée : le dire, sans rien chercher.
#[test]
fn update_command_needs_the_installed_copy() {
    let tmp = tempfile::tempdir().unwrap();
    let exe = tmp.path().join("riotdroid.exe");
    std::fs::copy(env!("CARGO_BIN_EXE_riotdroid"), &exe).unwrap();
    let out = SystemRunner.run(&exe, &[OsStr::new("maj")], &[]).unwrap();
    assert_eq!(out.status, 1);
    assert!(
        out.stderr.contains(
            "Cette copie n'a pas été posée par l'installateur : elle ne se met pas à jour \
             toute seule."
        ),
        "{}",
        out.stderr
    );
}
