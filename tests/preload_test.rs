use riotdroid::accounts::Account;
use riotdroid::instance::{hand_over, lock, Handover, Instance};
use riotdroid::menu::Selection;
use riotdroid::preload::{failure, follow_early, gone, wait_choice, watch};
use riotdroid::state::{Phase, State};
use std::cell::RefCell;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

fn start() -> (tempfile::TempDir, PathBuf, Instance) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("instance.toml");
    let instance = Instance::start(&path).unwrap();
    (dir, path, instance)
}

fn account(name: &str) -> Selection {
    Selection::Existing(Account {
        name: name.to_string(),
        user: 0,
    })
}

fn send(path: &Path, name: &str) {
    let sent = hand_over(path, &account(name), &|_| {}).unwrap();
    assert_eq!(sent, Handover::Accepted);
}

/// Vrai si une demande reçoit `FERMETURE` ; l'instance est alors détruite pour
/// que l'attente finisse.
fn refuses(path: &Path, instance: Instance) -> bool {
    let (said, heard) = mpsc::channel();
    let path = path.to_path_buf();
    let client = thread::spawn(move || {
        let say = |text: &str| said.send(text.to_string()).unwrap();
        hand_over(&path, &account("Test"), &say).unwrap()
    });
    let closing = heard.recv_timeout(Duration::from_secs(5)).is_ok();
    drop(instance);
    client.join().unwrap();
    closing
}

#[test]
fn waiting_account_wins_over_a_closed_window() {
    let (_dir, path, instance) = start();
    send(&path, "Test");
    assert_eq!(
        wait_choice(&instance.inbox, &|| true),
        Some(account("Test"))
    );
    // Le compte s'ouvre : la boîte doit encore suivre les changements de compte.
    send(&path, "Autre");
    assert_eq!(instance.inbox.next(), Some(account("Autre")));
}

#[test]
fn account_sent_while_the_window_closes_is_not_lost() {
    let (_dir, path, instance) = start();
    let gone = || {
        send(&path, "Test");
        true
    };
    assert_eq!(wait_choice(&instance.inbox, &gone), Some(account("Test")));
}

#[test]
fn account_is_waited_for_while_the_window_is_open() {
    let (_dir, path, instance) = start();
    let sender = thread::spawn(move || {
        thread::sleep(Duration::from_millis(500));
        send(&path, "Test");
    });
    assert_eq!(
        wait_choice(&instance.inbox, &|| false),
        Some(account("Test"))
    );
    sender.join().unwrap();
}

/// Suit les demandes pendant qu'Android démarre ; `asked` est appelé avec le
/// nombre de demandes déjà vues. Rend les noms vus et le compte retenu.
fn early(
    instance: &Instance,
    ready: &AtomicBool,
    asked: &dyn Fn(usize),
) -> (Vec<String>, Option<Selection>) {
    let seen = RefCell::new(Vec::new());
    let latest = follow_early(&instance.inbox, ready, &|sel| {
        seen.borrow_mut().push(sel.name().to_string());
        asked(seen.borrow().len());
    });
    (seen.into_inner(), latest)
}

#[test]
fn accounts_requested_while_android_starts_are_seen_at_once_and_the_latest_wins() {
    let (_dir, path, instance) = start();
    let ready = AtomicBool::new(false);
    send(&path, "Test");
    let (seen, latest) = early(&instance, &ready, &|count| match count {
        1 => send(&path, "Autre"),
        _ => ready.store(true, Ordering::SeqCst),
    });
    assert_eq!(seen, ["Test", "Autre"]);
    assert_eq!(latest, Some(account("Autre")));
    // La boîte doit encore suivre les changements de compte.
    send(&path, "Test");
    assert_eq!(instance.inbox.next(), Some(account("Test")));
}

#[test]
fn nothing_is_shown_while_android_starts_without_a_request() {
    let (_dir, _path, instance) = start();
    let (seen, latest) = early(&instance, &AtomicBool::new(true), &|_| {});
    assert!(seen.is_empty());
    assert_eq!(latest, None);
}

#[test]
fn closing_the_window_ends_the_early_wait() {
    let (_dir, path, instance) = start();
    send(&path, "Test");
    let (seen, _) = early(&instance, &AtomicBool::new(false), &|_| {
        instance.inbox.close()
    });
    assert_eq!(seen, ["Test"]);
}

#[test]
fn closed_window_stops_an_unused_android() {
    let (_dir, path, instance) = start();
    let begin = Instant::now();
    assert_eq!(wait_choice(&instance.inbox, &|| true), None);
    assert!(begin.elapsed() < Duration::from_secs(1));
    assert!(refuses(&path, instance));
}

#[test]
fn closed_window_waits_for_the_job_to_finish() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("travail.lock");
    let held = RefCell::new(None);
    let job = lock(&work).unwrap().unwrap();
    assert!(!gone(true, true, &work, &held), "travail en cours");
    assert!(held.borrow().is_none());
    drop(job);
    assert!(gone(true, true, &work, &held), "travail fini");
}

#[test]
fn no_job_starts_once_android_is_to_stop() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("travail.lock");
    let held = RefCell::new(None);
    assert!(gone(true, true, &work, &held));
    assert!(lock(&work).unwrap().is_none(), "verrou gardé");
    // Le verrou gardé ici n'est pas celui d'un travail.
    assert!(gone(true, true, &work, &held));
    held.take();
    assert!(lock(&work).unwrap().is_some());
}

#[test]
fn stopped_android_ends_the_wait_even_during_a_job() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("travail.lock");
    let _job = lock(&work).unwrap().unwrap();
    for window_closed in [false, true] {
        assert!(gone(window_closed, false, &work, &RefCell::new(None)));
    }
}

#[test]
fn open_window_keeps_android_and_leaves_the_lock_to_jobs() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("travail.lock");
    let held = RefCell::new(None);
    assert!(!gone(false, true, &work, &held));
    assert!(held.borrow().is_none());
}

#[test]
fn watch_turns_true_when_the_pipe_closes() {
    for written in [&b""[..], b"des octets\n"] {
        let (reader, mut writer) = std::io::pipe().unwrap();
        let gone = watch(reader);
        writer.write_all(written).unwrap();
        thread::sleep(Duration::from_millis(200));
        assert!(!gone.load(Ordering::SeqCst), "tube encore ouvert");
        drop(writer);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !gone.load(Ordering::SeqCst) {
            assert!(Instant::now() < deadline, "fin du tube non vue");
            thread::sleep(Duration::from_millis(10));
        }
    }
}

#[test]
fn failure_is_published_only_for_a_requested_account() {
    let error = anyhow::anyhow!("adb: x").context("Démarrage impossible");
    assert_eq!(failure(None, &error), None);
    for pending in [account("Test"), Selection::New("Test".to_string())] {
        assert_eq!(
            failure(Some(pending), &error),
            Some(State {
                phase: Phase::Failed,
                account: Some("Test".to_string()),
                message: Some("Démarrage impossible: adb: x".to_string()),
            })
        );
    }
}

/// Le vrai programme, avec un dossier personnel jetable et de faux outils
/// Android (scripts).
#[cfg(unix)]
mod program {
    use riotdroid::avd::{avd_dir, avd_home};
    use riotdroid::config::Config;
    use riotdroid::instance::lock;
    use riotdroid::sdk::SdkPaths;
    use std::net::TcpListener;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::sync::{Mutex, MutexGuard, PoisonError};
    use std::thread;
    use std::time::{Duration, Instant};
    use tempfile::TempDir;

    /// Un script écrit pendant qu'un autre test lance un programme resterait
    /// ouvert en écriture dans celui-ci (« Text file busy ») : un test à la fois.
    static ONE: Mutex<()> = Mutex::new(());

    struct Home {
        dir: TempDir,
        _one: MutexGuard<'static, ()>,
    }

    impl Home {
        fn new() -> Home {
            let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
            let dir = tempfile::tempdir().unwrap();
            std::fs::create_dir_all(dir.path().join("config/RiotDroid")).unwrap();
            Home { dir, _one }
        }

        fn file(&self, name: &str) -> PathBuf {
            self.dir.path().join("config/RiotDroid").join(name)
        }

        fn state(&self) -> Option<String> {
            std::fs::read_to_string(self.file("etat.toml")).ok()
        }

        /// Les appels aux faux outils.
        fn calls(&self) -> String {
            std::fs::read_to_string(self.dir.path().join("appels")).unwrap_or_default()
        }

        /// Un SDK complet : l'émulateur occupe ses ports jusqu'à `emu kill`.
        fn install_android(&self) {
            // Réservés ensemble, donc différents.
            let sockets = [(); 2].map(|()| TcpListener::bind("127.0.0.1:0").unwrap());
            let [console_port, grpc_port] =
                sockets.map(|socket| socket.local_addr().unwrap().port());
            let dir = self.dir.path();
            let cfg = Config {
                sdk_dir: dir.join("sdk"),
                console_port,
                grpc_port,
                camera: false,
                ..Config::default()
            };
            std::fs::write(self.file("config.toml"), toml::to_string(&cfg).unwrap()).unwrap();
            let paths = SdkPaths::new(&cfg.sdk_dir);
            for file in [
                &paths.sdkmanager,
                &paths.emulator,
                &paths.adb,
                &avd_dir(&cfg).join("config.ini"),
                &avd_home(&cfg).join("riotdroid.ini"),
            ] {
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(file, "").unwrap();
            }
            let home = dir.display();
            let (console, grpc) = (console_port, grpc_port);
            script(
                &paths.emulator,
                &format!(
                    "echo $$ > '{home}/pid'\nexec python3 -c \"\n\
                     import socket, time\n\
                     held = [socket.create_server(('127.0.0.1', p)) for p in ({console}, {grpc})]\n\
                     time.sleep(60)\n\""
                ),
            );
            // Android met une seconde à démarrer, ou attend la fin de `bloque`.
            script(
                &paths.adb,
                &format!(
                    "echo \"$*\" >> '{home}/appels'\n\
                     case \"$*\" in\n\
                     devices) printf 'List of devices attached\\nemulator-{console}\\tdevice\\n';;\n\
                     *'avd name') printf 'riotdroid\\nOK\\n';;\n\
                     *boot_completed) sleep 1; [ -e '{home}/bloque' ] || echo 1;;\n\
                     *'emu kill') kill \"$(cat '{home}/pid')\";;\n\
                     *'pm list packages'*) echo package:com.riotgames.mobile.leagueconnect;;\n\
                     esac"
                ),
            );
        }

        /// Android ne finit pas de démarrer avant `unblock_android`.
        fn block_android(&self) {
            std::fs::write(self.dir.path().join("bloque"), "").unwrap();
        }

        fn unblock_android(&self) {
            std::fs::remove_file(self.dir.path().join("bloque")).unwrap();
        }

        fn phase(&self, word: &str) -> bool {
            self.state()
                .is_some_and(|text| text.contains(&format!("phase = \"{word}\"")))
        }

        fn add_account(&self) {
            std::fs::write(
                self.file("comptes.toml"),
                "[[compte]]\nnom = \"Test\"\nutilisateur = 10\n",
            )
            .unwrap();
        }

        fn preload(&self) -> Command {
            let home = self.dir.path();
            let mut command = Command::new(env!("CARGO_BIN_EXE_riotdroid"));
            command
                .arg("prechauffe")
                .env("HOME", home)
                .env("XDG_CONFIG_HOME", home.join("config"))
                .env("XDG_DATA_HOME", home.join("data"))
                .env_remove("RIOTDROID_TRAVAIL")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            command
        }
    }

    fn script(path: &Path, body: &str) {
        std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(path, PermissionsExt::from_mode(0o755)).unwrap();
    }

    /// Attend au plus 60 s ; arrête `child` avant d'échouer.
    fn wait(child: &mut Child, what: &str, ready: impl Fn(&mut Child) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !ready(child) {
            if Instant::now() >= deadline {
                let _ = child.kill();
                panic!("rien après 60 s : {what}");
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn preload_without_android_does_nothing() {
        let home = Home::new();
        let out = home.preload().output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{out:?}");
        assert!(out.stdout.is_empty() && out.stderr.is_empty(), "{out:?}");
        assert!(!home.file("instance.lock").exists());
        assert_eq!(home.state(), None);
    }

    #[test]
    fn preload_leaves_an_open_riotdroid_alone() {
        let home = Home::new();
        home.install_android();
        let _riot = lock(&home.file("instance.toml")).unwrap().unwrap();
        std::fs::write(home.file("etat.toml"), "phase = \"ouvert\"\n").unwrap();
        let out = home.preload().output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{out:?}");
        assert!(out.stdout.is_empty() && out.stderr.is_empty(), "{out:?}");
        assert_eq!(home.state().as_deref(), Some("phase = \"ouvert\"\n"));
        assert_eq!(home.calls(), "");
    }

    #[test]
    fn failed_preload_leaves_no_state() {
        let home = Home::new();
        home.install_android();
        std::fs::write(
            home.file("etat.toml"),
            "phase = \"echec\"\nmessage = \"ancien\"\n",
        )
        .unwrap();
        // Sans écran, la fenêtre ne peut pas exister.
        let out = home
            .preload()
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("WAYLAND_SOCKET")
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert_eq!(home.state(), None);
        assert_eq!(home.calls(), "");
    }

    #[test]
    #[ignore = "demande un écran : xvfb-run cargo test --test preload_test -- --ignored"]
    fn closing_the_pipe_stops_android() {
        let home = Home::new();
        home.install_android();
        let mut child = home.preload().spawn().unwrap();
        let phase = |word: &str| home.state().is_some_and(|text| text.contains(word));
        wait(&mut child, "prechauffage", |_| {
            phase("phase = \"prechauffage\"")
        });
        wait(&mut child, "pret", |_| phase("phase = \"pret\""));
        // Le tube ouvert garde Android.
        thread::sleep(Duration::from_secs(1));
        assert!(child.try_wait().unwrap().is_none());
        assert!(!home.calls().contains("emu kill"));
        drop(child.stdin.take());
        wait(&mut child, "fin", |c| c.try_wait().unwrap().is_some());
        assert_eq!(child.wait().unwrap().code(), Some(0));
        assert_eq!(home.calls().matches("emu kill").count(), 1);
        assert_eq!(home.state(), None);
        assert!(!home.file("instance.toml").exists());
    }

    /// Fermer la fenêtre pendant un travail : Android ne s'arrête qu'après lui.
    #[test]
    #[ignore = "demande un écran : xvfb-run cargo test --test preload_test -- --ignored"]
    fn closing_the_pipe_during_a_job_waits_for_it() {
        let home = Home::new();
        home.install_android();
        let mut child = home.preload().spawn().unwrap();
        wait(&mut child, "pret", |_| {
            home.state()
                .is_some_and(|text| text.contains("phase = \"pret\""))
        });
        let job = lock(&home.file("travail.lock")).unwrap().unwrap();
        drop(child.stdin.take());
        thread::sleep(Duration::from_secs(2));
        assert!(!home.calls().contains("emu kill"), "travail en cours");
        assert!(child.try_wait().unwrap().is_none());
        drop(job);
        wait(&mut child, "fin", |c| c.try_wait().unwrap().is_some());
        assert_eq!(child.wait().unwrap().code(), Some(0));
        assert_eq!(home.calls().matches("emu kill").count(), 1);
        assert_eq!(home.state(), None);
    }

    /// Un compte demandé pendant le démarrage s'ouvre sans second clic, et la
    /// fermeture du tube n'y change rien.
    #[test]
    #[ignore = "demande un écran : xvfb-run cargo test --test preload_test -- --ignored"]
    fn account_requested_while_warming_is_opened() {
        let home = Home::new();
        home.install_android();
        std::fs::write(
            home.file("comptes.toml"),
            "[[compte]]\nnom = \"Test\"\nutilisateur = 10\n",
        )
        .unwrap();
        let mut child = home.preload().spawn().unwrap();
        wait(&mut child, "prechauffage", |_| {
            home.state()
                .is_some_and(|text| text.contains("prechauffage"))
        });
        let sent = home_run(&home);
        assert_eq!(sent.status.code(), Some(0), "{sent:?}");
        drop(child.stdin.take());
        // Le faux adb refuse `root` (20 s) : l'ouverture échoue, avec le
        // compte nommé, au lieu d'être oubliée.
        wait(&mut child, "fin", |c| c.try_wait().unwrap().is_some());
        let state = home.state().unwrap();
        assert!(state.contains("phase = \"echec\""), "{state}");
        assert!(state.contains("compte = \"Test\""), "{state}");
        assert_eq!(home.calls().matches("emu kill").count(), 1);
    }

    /// Nombre de fenêtres de RiotDroid à l'écran ; `close` : demande leur
    /// fermeture, comme la croix.
    fn windows(close: bool) -> usize {
        const SCRIPT: &str = r#"
import ctypes, sys
from ctypes import byref, c_char_p, c_int, c_long, c_uint, c_ulong, c_void_p
x = ctypes.CDLL('libX11.so.6')
x.XOpenDisplay.restype = c_void_p
x.XDefaultRootWindow.argtypes = [c_void_p]
x.XDefaultRootWindow.restype = c_ulong
x.XInternAtom.argtypes = [c_void_p, c_char_p, c_int]
x.XInternAtom.restype = c_ulong
x.XQueryTree.argtypes = [c_void_p, c_ulong] + [c_void_p] * 4
x.XFetchName.argtypes = [c_void_p, c_ulong, c_void_p]
x.XSendEvent.argtypes = [c_void_p, c_ulong, c_int, c_long, c_void_p]
x.XSync.argtypes = [c_void_p, c_int]
class Message(ctypes.Structure):
    _fields_ = [('type', c_int), ('serial', c_ulong), ('sent', c_int), ('display', c_void_p),
                ('window', c_ulong), ('kind', c_ulong), ('format', c_int), ('data', c_long * 5)]
class Event(ctypes.Union):
    _fields_ = [('message', Message), ('pad', c_long * 24)]
d = x.XOpenDisplay(None)
a, b, count = c_ulong(), c_ulong(), c_uint()
children = ctypes.POINTER(c_ulong)()
x.XQueryTree(d, x.XDefaultRootWindow(d), byref(a), byref(b), byref(children), byref(count))
found = 0
for window in children[:count.value]:
    name = c_char_p()
    x.XFetchName(d, window, byref(name))
    if not (name.value or b'').startswith(b'RiotDroid'):
        continue
    found += 1
    if sys.argv[1] == 'fermer':
        event = Event()
        event.message.type = 33
        event.message.window = window
        event.message.kind = x.XInternAtom(d, b'WM_PROTOCOLS', 0)
        event.message.format = 32
        event.message.data[0] = x.XInternAtom(d, b'WM_DELETE_WINDOW', 0)
        x.XSendEvent(d, window, 0, 0, byref(event))
x.XSync(d, 0)
print(found)
"#;
        let out = Command::new("python3")
            .args(["-c", SCRIPT, if close { "fermer" } else { "compter" }])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout)
            .unwrap()
            .trim()
            .parse()
            .unwrap()
    }

    /// « Ouvrir » pendant « Android se prépare… » : la fenêtre de Riot Mobile
    /// s'ouvre tout de suite. La fermer annule l'ouverture.
    #[test]
    #[ignore = "demande un écran : xvfb-run cargo test --test preload_test -- --ignored"]
    fn window_opens_at_the_click_while_warming_and_closing_it_cancels() {
        let home = Home::new();
        home.install_android();
        home.add_account();
        home.block_android();
        let mut child = home.preload().spawn().unwrap();
        wait(&mut child, "prechauffage", |_| home.phase("prechauffage"));
        thread::sleep(Duration::from_secs(1));
        assert_eq!(windows(false), 0, "aucun compte demandé");

        let sent = home_run(&home);
        assert_eq!(sent.status.code(), Some(0), "{sent:?}");
        // Android est toujours bloqué.
        let deadline = Instant::now() + Duration::from_secs(10);
        while windows(false) == 0 {
            if Instant::now() >= deadline {
                let _ = child.kill();
                panic!("pas de fenêtre avant la fin du démarrage d'Android");
            }
            thread::sleep(Duration::from_millis(50));
        }
        let state = home.state().unwrap();
        assert!(state.contains("phase = \"demarrage\""), "{state}");
        assert!(state.contains("compte = \"Test\""), "{state}");

        assert_eq!(windows(true), 1);
        // La ligne du compte ne reste pas sur « Démarrage… ».
        wait(&mut child, "fermeture", |_| home.phase("fermeture"));
        assert!(!home.calls().contains("emu kill"), "Android démarre encore");
        home.unblock_android();
        wait(&mut child, "fin", |c| c.try_wait().unwrap().is_some());
        assert_eq!(child.wait().unwrap().code(), Some(0));
        let calls = home.calls();
        for call in ["root", "switch-user", "monkey"] {
            assert!(!calls.contains(call), "{call} : {calls}");
        }
        assert_eq!(calls.matches("emu kill").count(), 1);
        assert_eq!(home.state(), None);
    }

    /// `riotdroid --compte Test`.
    fn home_run(home: &Home) -> std::process::Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_riotdroid"));
        let dir = home.dir.path();
        command
            .args(["--compte", "Test"])
            .env("HOME", dir)
            .env("XDG_CONFIG_HOME", dir.join("config"))
            .env("XDG_DATA_HOME", dir.join("data"))
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }
}
