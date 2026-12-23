//! Banc d'essai : recherche des applis inutiles, copie de l'appareil, reprise.

use riotdroid::accounts::{Account, Registry};
use riotdroid::bench::*;
use riotdroid::config::Config;
use riotdroid::emulator::Boot;
use riotdroid::runner::{CommandRunner, Output};
use std::cell::Cell;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::Mutex;
use std::time::Duration;

/// Le chronomètre est global : une ouverture simulée à la fois.
static ONE: Mutex<()> = Mutex::new(());

fn names(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("com.example.app{i:02}")).collect()
}

#[test]
fn nothing_needed_takes_one_try() {
    let all = names(32);
    let calls = Cell::new(0);
    let kept = needed(&all, &mut |_| {
        calls.set(calls.get() + 1);
        Ok(true)
    })
    .unwrap();
    assert!(kept.is_empty());
    assert_eq!(calls.get(), 1);
}

#[test]
fn needed_apps_are_found() {
    let all = names(32);
    let a = all[3].clone();
    let b = all[27].clone();
    let calls = Cell::new(0);
    let kept = needed(&all, &mut |off| {
        calls.set(calls.get() + 1);
        Ok(!off.contains(&a) && !off.contains(&b))
    })
    .unwrap();
    assert_eq!(kept, vec![a, b]);
    assert!(calls.get() <= 25, "{} essais", calls.get());
}

#[test]
fn apps_that_replace_each_other_keep_one() {
    let all = vec!["com.example.a".to_string(), "com.example.b".to_string()];
    let kept = needed(&all, &mut |off| {
        Ok(!(off.contains(&all[0]) && off.contains(&all[1])))
    })
    .unwrap();
    assert_eq!(kept.len(), 1, "{kept:?}");
}

#[test]
fn protected_and_riot_are_never_candidates() {
    let pm = "package:android\npackage:com.android.systemui\npackage:com.android.chrome\n\
              package:com.android.chrome.extra\npackage:com.google.android.gms\n\
              package:com.riotgames.mobile.leagueconnect\npackage:com.example.game\n";
    assert_eq!(candidates(pm), vec!["com.example.game".to_string()]);
    assert!(protected("com.google.android.gms.update"));
    assert!(!protected("com.android.chromecast"));
}

/// Un appareil factice : `riotdroid.ini` et son dossier `avd/riotdroid.avd`.
fn fake_device(root: &std::path::Path) -> Config {
    let cfg = Config {
        sdk_dir: root.join("sdk"),
        ..Config::default()
    };
    let home = riotdroid::avd::avd_home(&cfg);
    let dir = riotdroid::avd::avd_dir(&cfg);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        home.join("riotdroid.ini"),
        format!(
            "avd.ini.encoding=UTF-8\npath={}\npath.rel=avd/riotdroid.avd\n",
            dir.display()
        ),
    )
    .unwrap();
    std::fs::write(dir.join("config.ini"), "AvdId=riotdroid\nhw.ramSize=4096\n").unwrap();
    std::fs::write(dir.join("userdata-qemu.img"), b"donnees").unwrap();
    cfg
}

fn real_files(cfg: &Config) -> Vec<(String, Vec<u8>)> {
    let home = riotdroid::avd::avd_home(cfg);
    let dir = riotdroid::avd::avd_dir(cfg);
    let mut out = Vec::new();
    for p in [
        home.join("riotdroid.ini"),
        dir.join("config.ini"),
        dir.join("userdata-qemu.img"),
    ] {
        out.push((p.display().to_string(), std::fs::read(&p).unwrap()));
    }
    out
}

#[test]
fn the_real_device_is_never_touched() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = fake_device(dir.path());
    let before = real_files(&cfg);
    let copy = copy_device(&cfg).unwrap();
    assert_eq!(copy.avd_name, "riotdroid-banc");
    assert_eq!(real_files(&cfg), before, "après la copie");
    // Une erreur en plein essai ne touche pas l'appareil d'origine.
    let all = names(4);
    let failed = needed(&all, &mut |_| anyhow::bail!("adb a coupé"));
    assert!(failed.is_err());
    assert_eq!(real_files(&cfg), before, "après une erreur");
    remove_copy(&cfg).unwrap();
    assert_eq!(real_files(&cfg), before, "après nettoyage");
}

#[test]
fn bench_refuses_while_riotdroid_is_open() {
    assert!(ensure_closed(true, false).is_err());
    // Android préparé à l'avance, ou émulateur resté allumé.
    assert!(ensure_closed(false, true).is_err());
    assert!(ensure_closed(false, false).is_ok());
}

#[test]
fn progress_survives_an_interruption() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("banc.csv");
    let list = vec!["com.example.a".to_string(), "com.example.b".to_string()];
    let calls = Cell::new(0);
    let mut first = Journal::open(&path).unwrap();
    assert!(first
        .check(&list, &mut |_| {
            calls.set(calls.get() + 1);
            Ok(true)
        })
        .unwrap());
    // Nouvelle session après une interruption : le résultat est repris, pas refait.
    let mut again = Journal::open(&path).unwrap();
    assert!(again
        .check(&list, &mut |_| {
            calls.set(calls.get() + 1);
            Ok(false)
        })
        .unwrap());
    assert_eq!(calls.get(), 1);
}

#[test]
fn median_of_five() {
    assert_eq!(median(vec![50, 10, 40, 20, 30]), Some(30));
    assert_eq!(median(vec![]), None);
}

#[test]
fn app_state_is_read_from_the_log() {
    assert_eq!(app_ready("I/Foundation is now running"), Some(true));
    assert_eq!(
        app_ready("E FATAL EXCEPTION: main\nE Process: com.riotgames.mobile.leagueconnect, PID: 9"),
        Some(false)
    );
    // Une autre appli plante : Riot Mobile n'y est pour rien.
    assert_eq!(
        app_ready(
            "E FATAL EXCEPTION: main\nE Process: com.android.camera2, PID: 9\n\
             I START com.riotgames.mobile.leagueconnect\nI Foundation is now running"
        ),
        Some(true)
    );
    assert_eq!(app_ready("rien d'utile"), None);
}

/// Un disque qcow2 minimal dont la base est `backing`.
fn qcow2(backing: &str) -> Vec<u8> {
    let mut d = vec![0u8; 65536];
    d[..4].copy_from_slice(b"QFI\xfb");
    d[4..8].copy_from_slice(&3u32.to_be_bytes());
    d[8..16].copy_from_slice(&512u64.to_be_bytes());
    d[16..20].copy_from_slice(&(backing.len() as u32).to_be_bytes());
    d[20..24].copy_from_slice(&16u32.to_be_bytes());
    d[512..512 + backing.len()].copy_from_slice(backing.as_bytes());
    d
}

fn backing(d: &[u8]) -> String {
    let at = u64::from_be_bytes(d[8..16].try_into().unwrap()) as usize;
    let len = u32::from_be_bytes(d[16..20].try_into().unwrap()) as usize;
    String::from_utf8(d[at..at + len].to_vec()).unwrap()
}

/// Les disques de la copie ne doivent plus citer ceux de l'original.
#[test]
fn the_copy_reads_its_own_disks() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = fake_device(dir.path());
    let real = riotdroid::avd::avd_dir(&cfg);
    let path = "C:\\sdk\\avd\\riotdroid.avd\\userdata-qemu.img";
    std::fs::write(real.join("userdata-qemu.img.qcow2"), qcow2(path)).unwrap();
    std::fs::write(real.join("hardware-qemu.ini"), path).unwrap();
    std::fs::write(real.join("veille.toml"), "fingerprint = \"x\"").unwrap();
    std::fs::write(real.join("multiinstance.lock"), "").unwrap();
    std::fs::create_dir_all(real.join("snapshots").join("riotdroid")).unwrap();
    let copy = riotdroid::avd::avd_dir(&copy_device(&cfg).unwrap());
    let disk = std::fs::read(copy.join("userdata-qemu.img.qcow2")).unwrap();
    assert_eq!(
        backing(&disk),
        "C:\\sdk\\avd\\riotdroid-banc.avd\\userdata-qemu.img"
    );
    assert_eq!(disk.len(), 65536);
    let original = std::fs::read(real.join("userdata-qemu.img.qcow2")).unwrap();
    assert_eq!(backing(&original), path);
    for absent in [
        "hardware-qemu.ini",
        "veille.toml",
        "multiinstance.lock",
        "snapshots",
    ] {
        assert!(!copy.join(absent).exists(), "{absent}");
    }
}

/// Une copie interrompue n'est pas prise pour une copie complète.
#[test]
fn a_partial_copy_is_done_again() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = fake_device(dir.path());
    let home = riotdroid::avd::avd_home(&cfg);
    std::fs::create_dir_all(home.join("riotdroid-banc.avd")).unwrap();
    let copy = ensure_copy(&cfg).unwrap();
    let disk = riotdroid::avd::avd_dir(&copy).join("userdata-qemu.img");
    assert!(disk.is_file());
    // Complète, elle est gardée telle quelle.
    std::fs::write(&disk, b"essais").unwrap();
    ensure_copy(&cfg).unwrap();
    assert_eq!(std::fs::read(&disk).unwrap(), b"essais");
}

/// Un Android simulé : son journal, ses applis désactivées, Riot Mobile qui a
/// besoin de `com.example.vital`.
struct FakeAndroid {
    registry: PathBuf,
    log: Mutex<String>,
    off: Mutex<Vec<String>>,
    calls: Mutex<Vec<String>>,
}

const PKG: &str = "com.riotgames.mobile.leagueconnect";

impl CommandRunner for FakeAndroid {
    fn run(&self, _: &Path, args: &[&OsStr], _: &[(&str, &OsStr)]) -> anyhow::Result<Output> {
        let line = args
            .iter()
            .map(|a| a.to_string_lossy())
            .collect::<Vec<_>>()
            .join(" ");
        self.calls.lock().unwrap().push(line.clone());
        let mut log = self.log.lock().unwrap();
        let mut off = self.off.lock().unwrap();
        let text = if line.ends_with("id -u") {
            "0".into()
        } else if line.contains("get-max-users") {
            "Maximum supported users: 64".into()
        } else if line.contains("pm list users") {
            "Users:\n\tUserInfo{0:Owner:c13} running\n\tUserInfo{10:Test:410}".into()
        } else if line.contains("get-current-user") {
            "10".into()
        } else if line.contains("get-started-user-state") {
            "RUNNING_UNLOCKED".into()
        } else if line.contains("pm list packages -s -e") {
            "package:com.example.a\npackage:com.example.vital\npackage:com.example.b\npackage:android"
                .into()
        } else if line.contains("pm list packages -e") {
            String::new()
        } else if line.contains("pm list packages") {
            format!("package:{PKG}")
        } else if line.ends_with("logcat -c") {
            log.clear();
            String::new()
        } else if line.ends_with("logcat -d") {
            log.clone()
        } else if line.contains("resolve-activity") {
            format!("{PKG}/.Main")
        } else if line.contains("am start ") {
            if !off.iter().any(|p| p == "com.example.vital") {
                log.push_str("Foundation is now running\n");
            }
            String::new()
        } else if let Some((_, rest)) = line.split_once("for p in ") {
            let (list, command) = rest.split_once("; do").unwrap();
            for p in list.split_whitespace() {
                off.retain(|o| o != p);
                if command.contains("disable-user") {
                    off.push(p.to_string());
                }
            }
            // Le propriétaire et le compte, pas l'un sans l'autre.
            assert!(command.contains("in 0 10;"), "{command}");
            String::new()
        } else {
            String::new()
        };
        Ok(Output {
            status: 0,
            stdout: text,
            stderr: String::new(),
        })
    }

    fn spawn(
        &self,
        _: &Path,
        _: &[&OsStr],
        _: &[(&str, &OsStr)],
        _: Option<&Path>,
    ) -> anyhow::Result<Child> {
        anyhow::bail!("aucun vrai processus")
    }

    fn run_with_stdin(
        &self,
        _: &Path,
        _: &[&OsStr],
        _: &[(&str, &OsStr)],
        _: &str,
    ) -> anyhow::Result<Output> {
        anyhow::bail!("aucune entrée attendue")
    }

    fn run_interactive(&self, _: &Path, _: &[&OsStr], _: &[(&str, &OsStr)]) -> anyhow::Result<i32> {
        anyhow::bail!("aucune question attendue")
    }
}

fn android(dir: &Path) -> FakeAndroid {
    let registry = dir.join("comptes.toml");
    Registry {
        accounts: vec![Account::new("Test", 10)],
    }
    .save(&registry)
    .unwrap();
    FakeAndroid {
        registry,
        log: Mutex::new(String::new()),
        off: Mutex::new(Vec::new()),
        calls: Mutex::new(Vec::new()),
    }
}

/// Chaque essai part d'un journal vide : la réussite d'avant ne compte pas.
#[test]
fn lightening_finds_the_app_riot_needs() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let cfg = fake_device(dir.path());
    let r = android(dir.path());
    let account = Account::new("Test", 10);
    // Le temps passe sans attendre : au-delà du délai, l'essai est raté.
    let bench = Bench {
        r: &r,
        start: &|_, _| Ok(None),
        sleep: &|_| {},
        registry: &r.registry,
        account: &account,
        ready_within: Duration::from_millis(50),
        until: None,
    };
    let journal = dir.path().join("banc.csv");
    let found = bench.lighten(&cfg, &journal, &|_| {}).unwrap();
    assert_eq!(found.needed, ["com.example.vital"]);
    assert_eq!(found.useless, ["com.example.a", "com.example.b"]);
    assert!(!found.google_needed);
    // La copie reste réglée sur la liste trouvée, services Google rétablis.
    let mut off = r.off.lock().unwrap().clone();
    off.sort();
    assert_eq!(off, ["com.example.a", "com.example.b"]);
}

/// « À froid » vaut pour chaque ouverture, et rien n'est mis en veille.
#[test]
fn cold_measures_are_all_cold() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let cfg = fake_device(dir.path());
    let r = android(dir.path());
    let account = Account::new("Test", 10);
    let started = Mutex::new(Vec::new());
    let bench = Bench {
        r: &r,
        start: &|_, c| {
            started.lock().unwrap().push(riotdroid::hibernate::take(c));
            Ok(None)
        },
        sleep: &|_| {},
        registry: &r.registry,
        account: &account,
        ready_within: Duration::from_secs(5),
        until: None,
    };
    let copy = copy_device(&cfg).unwrap();
    let openings = bench.measure(&copy, 3, true, &|_| {}).unwrap();
    assert_eq!(openings.len(), 3);
    assert_eq!(*started.lock().unwrap(), [Boot::Cold; 3]);
    assert!(
        openings[0].steps.contains("switch="),
        "{}",
        openings[0].steps
    );
    assert!(!r
        .calls
        .lock()
        .unwrap()
        .iter()
        .any(|c| c.contains("snapshot save")));
}

/// À l'heure limite, la recherche s'arrête sans perdre ce qui est déjà noté.
#[test]
fn the_search_stops_on_time() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let cfg = fake_device(dir.path());
    let r = android(dir.path());
    let account = Account::new("Test", 10);
    let bench = Bench {
        r: &r,
        start: &|_, _| Ok(None),
        sleep: &|_| {},
        registry: &r.registry,
        account: &account,
        ready_within: Duration::from_millis(50),
        until: Some(std::time::Instant::now()),
    };
    let journal = dir.path().join("banc.csv");
    std::fs::write(&journal, "ok,com.example.a\n").unwrap();
    let e = bench.lighten(&cfg, &journal, &|_| {}).err().unwrap();
    assert!(format!("{e:#}").contains("Temps écoulé"), "{e:#}");
    assert_eq!(
        std::fs::read_to_string(&journal).unwrap(),
        "ok,com.example.a\n"
    );
}

/// Un Android qui ne répond plus est vu comme figé.
#[test]
fn a_silent_android_is_frozen() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = fake_device(dir.path());
    let r = android(dir.path());
    let account = Account::new("Test", 10);
    let bench = Bench {
        r: &r,
        start: &|_, _| Ok(None),
        sleep: &|_| {},
        registry: &r.registry,
        account: &account,
        ready_within: Duration::from_secs(5),
        until: None,
    };
    assert!(bench.frozen(&cfg).is_some());
}
