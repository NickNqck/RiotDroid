use riotdroid::app::*;
use riotdroid::avd::avd_dir;
use riotdroid::config::Config;
use riotdroid::runner::{CommandRunner, FakeRunner, Output};
use std::cell::{Cell, RefCell};
use std::ffi::OsStr;
use std::path::Path;
use std::time::{Duration, Instant};

const PKG: &str = "com.riotgames.mobile.leagueconnect";

fn out(status: i32, stdout: &str, stderr: &str) -> Output {
    Output {
        status,
        stdout: stdout.to_string(),
        stderr: stderr.to_string(),
    }
}

fn cfg() -> Config {
    Config {
        sdk_dir: Path::new("/sdk dir/é").to_path_buf(),
        ..Config::default()
    }
}

fn texts(r: &FakeRunner) -> Vec<Vec<String>> {
    r.calls()
        .iter()
        .map(|(_, a)| a.iter().map(|s| s.to_string_lossy().into_owned()).collect())
        .collect()
}

fn expect_list(r: &FakeRunner, stdout: &str) {
    r.expect(
        "adb.exe",
        &["pm", "list", "packages", PKG],
        out(0, stdout, ""),
    );
}

#[test]
fn exact_package_match() {
    let r = FakeRunner::new();
    expect_list(&r, &format!("package:{PKG}.beta\r\n"));
    assert!(!is_installed(&r, &cfg()).unwrap());
    assert_eq!(
        texts(&r)[0],
        [
            "-s",
            "emulator-5554",
            "shell",
            "pm",
            "list",
            "packages",
            PKG
        ]
    );
}

#[test]
fn exact_package_match_accepts_crlf_and_other_lines() {
    let r = FakeRunner::new();
    expect_list(&r, &format!("package:other\r\npackage:{PKG}\r\n"));
    assert!(is_installed(&r, &cfg()).unwrap());
}

#[test]
fn empty_output_means_not_installed() {
    let r = FakeRunner::new();
    expect_list(&r, "");
    assert!(!is_installed(&r, &cfg()).unwrap());
}

#[test]
fn list_failure_is_an_error() {
    let r = FakeRunner::new();
    r.expect("adb.exe", &["pm"], out(1, "", "device offline"));
    let e = is_installed(&r, &cfg()).unwrap_err().to_string();
    assert!(e.contains("device offline"), "{e}");
}

#[test]
fn installed_launches_app() {
    let r = FakeRunner::new();
    expect_list(&r, &format!("package:{PKG}\n"));
    r.expect(
        "adb.exe",
        &["monkey", "-p", PKG],
        out(0, "Events injected: 1", ""),
    );
    launch(&r, &cfg(), &|| false).unwrap();
    let calls = texts(&r);
    assert_eq!(
        *calls.last().unwrap(),
        [
            "-s",
            "emulator-5554",
            "shell",
            "monkey",
            "-p",
            PKG,
            "-c",
            "android.intent.category.LAUNCHER",
            "1"
        ]
    );
}

#[test]
fn missing_app_is_an_error_with_install_hint() {
    let r = FakeRunner::new();
    expect_list(&r, "");
    let e = format!("{:#}", launch(&r, &cfg(), &|| false).unwrap_err());
    assert_eq!(e, NOT_INSTALLED);
    assert!(e.contains("riotdroid install"), "{e}");
    assert_eq!(r.calls().len(), 1);
    assert!(!texts(&r).iter().flatten().any(|a| a.contains("market://")));
}

#[test]
fn monkey_failure_is_an_error_with_stderr() {
    let r = FakeRunner::new();
    expect_list(&r, &format!("package:{PKG}\n"));
    r.expect("adb.exe", &["monkey"], out(1, "", "monkey aborted"));
    let e = launch(&r, &cfg(), &|| false).unwrap_err().to_string();
    assert!(e.contains("monkey aborted"), "{e}");
}

#[test]
fn not_installed_message_is_exact() {
    assert_eq!(
        NOT_INSTALLED,
        "Riot Mobile n'est pas installé dans l'émulateur. Télécharge-le (.apk, .xapk ou .apkm) puis lance `riotdroid install <fichier>`."
    );
}

/// Configuration dont le dossier `.avd` existe, sous un dossier temporaire.
fn cfg_with_avd() -> (tempfile::TempDir, Config) {
    let dir = tempfile::tempdir().unwrap();
    let cfg = Config {
        sdk_dir: dir.path().join("sdk é"),
        ..Config::default()
    };
    std::fs::create_dir_all(avd_dir(&cfg)).unwrap();
    (dir, cfg)
}

#[test]
fn nothing_remembered_without_a_known_content() {
    let (_dir, cfg) = cfg_with_avd();
    assert_eq!(remembered(&cfg), None);
    std::fs::write(avd_dir(&cfg).join("riot-mobile.txt"), "peut-être").unwrap();
    assert_eq!(remembered(&cfg), None);
}

#[test]
fn the_last_answer_is_remembered() {
    let (_dir, cfg) = cfg_with_avd();
    remember(&cfg, true);
    assert_eq!(remembered(&cfg), Some(true));
    remember(&cfg, false);
    assert_eq!(remembered(&cfg), Some(false));
}

#[test]
fn remembering_without_a_device_creates_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = Config {
        sdk_dir: dir.path().join("sdk"),
        ..Config::default()
    };
    remember(&cfg, true);
    assert!(!avd_dir(&cfg).exists());
    assert_eq!(remembered(&cfg), None);
}

#[test]
fn launch_remembers_what_it_saw() {
    for (stdout, expected) in [(format!("package:{PKG}\n"), true), (String::new(), false)] {
        let (_dir, cfg) = cfg_with_avd();
        let r = FakeRunner::new();
        expect_list(&r, &stdout);
        r.expect("adb.exe", &["monkey"], out(0, "Events injected: 1", ""));
        assert_eq!(launch(&r, &cfg, &|| false).is_ok(), expected);
        assert_eq!(remembered(&cfg), Some(expected));
    }
}

/// Extraits d'un relevé fait pendant un vrai démarrage (`dumpsys connectivity`).
const NO_NETWORK: &str = "Active default network: none\r\n\r\nCurrent Networks:\r\n";
const CONNECTED: &str = "Active default network: 100\r\n\
  NetworkAgentInfo{network{100}  handle{432902426637}  ni{WIFI CONNECTED extra: } \
  Score(Policies : TRANSPORT_PRIMARY&IS_UNMETERED ; KeepConnected : 0)  \
  nc{[ Transports: WIFI Capabilities: NOT_METERED&INTERNET&NOT_VPN&NOT_ROAMING LinkUpBandwidth>=12000Kbps]}}\r\n";
const ONLINE: &str = "Active default network: 100\r\n\
  NetworkAgentInfo{network{100}  handle{432902426637}  ni{WIFI CONNECTED extra: } \
  Score(Policies : TRANSPORT_PRIMARY&EVER_VALIDATED&IS_VALIDATED ; KeepConnected : 0)  \
  nc{[ Transports: WIFI Capabilities: NOT_METERED&INTERNET&NOT_VPN&VALIDATED&NOT_ROAMING LinkUpBandwidth>=12000Kbps]}}\r\n";

#[test]
fn online_needs_a_validated_default_network() {
    assert_eq!(parse_online(NO_NETWORK), Some(false));
    assert_eq!(parse_online(CONNECTED), Some(false));
    assert_eq!(parse_online(ONLINE), Some(true));
    // Validé autrefois, plus maintenant.
    let lost = ONLINE.replace("&VALIDATED&NOT_ROAMING", "&NOT_ROAMING");
    assert_eq!(parse_online(&lost), Some(false));
    // Un autre réseau validé, ou une ligne du journal, ne compte pas.
    let other = ONLINE.replace("network: 100", "network: 10");
    assert_eq!(parse_online(&other), Some(false));
    let logged = ONLINE.replace(
        "NetworkAgentInfo{",
        "registerNetworkAgent NetworkAgentInfo{",
    );
    assert_eq!(parse_online(&logged), Some(false));
    assert_eq!(parse_online("Can't find service: connectivity"), None);
}

/// Android dont le réseau répond `networks` tour à tour (le dernier reste), avec
/// une fausse horloge. Note l'ordre des appels `dumpsys` et `monkey`.
struct Booting {
    networks: Vec<Output>,
    asked: Cell<usize>,
    log: RefCell<Vec<&'static str>>,
}

impl Booting {
    fn new(networks: &[Output]) -> Booting {
        Booting {
            networks: networks.to_vec(),
            asked: Cell::new(0),
            log: RefCell::new(Vec::new()),
        }
    }

    /// Le temps attendu ; `closed_after` : fermeture après tant de lectures.
    fn launch(&self, closed_after: usize) -> Duration {
        let start = Instant::now();
        let elapsed = Cell::new(Duration::ZERO);
        launch_with(
            self,
            &cfg(),
            &|| self.asked.get() >= closed_after,
            &|d| elapsed.set(elapsed.get() + d),
            &|| start + elapsed.get(),
        )
        .unwrap();
        elapsed.get()
    }

    fn launched(&self) -> bool {
        self.log.borrow().last() == Some(&"monkey")
    }
}

impl CommandRunner for Booting {
    fn run(&self, _: &Path, args: &[&OsStr], _: &[(&str, &OsStr)]) -> anyhow::Result<Output> {
        let has = |word: &str| args.iter().any(|a| *a == word);
        if has("dumpsys") {
            self.log.borrow_mut().push("dumpsys");
            let i = self.asked.get();
            self.asked.set(i + 1);
            return Ok(self.networks[i.min(self.networks.len() - 1)].clone());
        }
        if has("monkey") {
            self.log.borrow_mut().push("monkey");
            return Ok(out(0, "Events injected: 1", ""));
        }
        Ok(out(0, &format!("package:{PKG}\n"), ""))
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
    ) -> anyhow::Result<std::process::Child> {
        unreachable!()
    }
}

#[test]
fn riot_mobile_starts_only_once_android_is_online() {
    let android = Booting::new(&[
        out(0, NO_NETWORK, ""),
        out(1, "", "device offline"),
        out(0, CONNECTED, ""),
        out(0, ONLINE, ""),
    ]);
    android.launch(usize::MAX);
    assert_eq!(
        *android.log.borrow(),
        ["dumpsys", "dumpsys", "dumpsys", "dumpsys", "monkey"]
    );
}

#[test]
fn ready_network_costs_no_wait() {
    let android = Booting::new(&[out(0, ONLINE, "")]);
    assert_eq!(android.launch(usize::MAX), Duration::ZERO);
    assert!(android.launched());
}

#[test]
fn without_internet_riot_mobile_still_opens_after_a_while() {
    let android = Booting::new(&[out(0, NO_NETWORK, "")]);
    let waited = android.launch(usize::MAX);
    assert_eq!(waited, NETWORK_WAIT);
    assert!(android.launched());
}

#[test]
fn unreadable_network_state_does_not_delay() {
    let android = Booting::new(&[out(0, "Can't find service: connectivity", "")]);
    assert_eq!(android.launch(usize::MAX), Duration::ZERO);
    assert!(android.launched());
}

#[test]
fn window_closed_while_waiting_for_the_network_launches_nothing() {
    let android = Booting::new(&[out(0, NO_NETWORK, "")]);
    assert!(android.launch(3) < NETWORK_WAIT);
    assert!(!android.launched());
}

#[test]
fn app_is_started_directly() {
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["resolve-activity"],
        out(
            0,
            "priority=0 preferredOrder=0\nfr.riot/.MainActivity\n",
            "",
        ),
    );
    r.expect(
        "adb.exe",
        &["am", "start"],
        out(0, "Starting: Intent\n", ""),
    );
    start_app(&r, &cfg(), 10).unwrap();
    let calls = format!("{:?}", r.calls());
    assert!(calls.contains("fr.riot/.MainActivity"), "{calls}");
    // Comme l'icône de l'écran d'accueil : l'appli déjà ouverte revient, sans doublon.
    assert!(calls.contains("android.intent.action.MAIN"), "{calls}");
    assert!(!calls.contains("monkey"), "{calls}");
}

#[test]
fn unresolved_activity_falls_back_to_monkey() {
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["resolve-activity"],
        out(0, "No activity found\n", ""),
    );
    r.expect("adb.exe", &["monkey"], out(0, "Events injected: 1\n", ""));
    start_app(&r, &cfg(), 10).unwrap();
    assert!(format!("{:?}", r.calls()).contains("monkey"));
}

#[test]
fn refused_direct_start_falls_back_to_monkey() {
    let r = FakeRunner::new();
    r.expect(
        "adb.exe",
        &["resolve-activity"],
        out(0, "fr.riot/.MainActivity\n", ""),
    );
    // `am start` rend 0 même quand il refuse.
    r.expect("adb.exe", &["am", "start"], out(0, "", "Error type 3\n"));
    r.expect("adb.exe", &["monkey"], out(0, "Events injected: 1\n", ""));
    start_app(&r, &cfg(), 10).unwrap();
    assert!(format!("{:?}", r.calls()).contains("monkey"));
}
