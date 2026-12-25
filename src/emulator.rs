//! Cycle de vie de l'émulateur : démarrage sans fenêtre, attente du démarrage
//! d'Android et arrêt.

use crate::config::Config;
use crate::flow::StartFn;
use crate::runner::{CommandRunner, Output};
use crate::sdk::SdkPaths;
use crate::setup::{env_refs, sdk_env};
use anyhow::{anyhow, bail, Context};
use std::ffi::{OsStr, OsString};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Child;
use std::time::{Duration, Instant};

/// Nombre de lignes du journal de l'émulateur affichées quand il s'arrête.
const LOG_TAIL_LINES: usize = 20;
/// Attente entre deux lectures de l'état de l'appareil pendant son démarrage.
pub const BOOT_POLL: Duration = Duration::from_millis(250);
/// Délai laissé au processus de l'émulateur pour se terminer après `emu kill`.
pub const EXIT_WAIT: Duration = Duration::from_secs(60);
/// Délai laissé à `adb shell sync` avant `emu kill`.
const SYNC_TIMEOUT: Duration = Duration::from_secs(10);

/// Numéro de série adb de l'émulateur : `emulator-<port console>`.
pub fn serial(cfg: &Config) -> String {
    format!("emulator-{}", cfg.console_port)
}

/// Journal de l'émulateur : `sdk_dir/emulator.log`.
pub fn log_path(cfg: &Config) -> PathBuf {
    cfg.sdk_dir.join("emulator.log")
}

/// Comment démarrer Android : à froid, ou en reprenant l'instantané de veille.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Boot {
    Cold,
    Resume,
}

/// Arguments de l'émulateur : sans fenêtre, avec l'API gRPC, et à froid ou repris.
pub fn emulator_args(cfg: &Config, boot: Boot) -> Vec<OsString> {
    let mut args = vec![
        "-avd".to_string(),
        cfg.avd_name.clone(),
        "-port".to_string(),
        cfg.console_port.to_string(),
        "-grpc".to_string(),
        cfg.grpc_port.to_string(),
        "-no-window".to_string(),
        "-no-boot-anim".to_string(),
        "-gpu".to_string(),
        cfg.gpu.clone(),
        "-no-audio".to_string(),
        "-feature".to_string(),
        "-Vulkan".to_string(),
    ];
    match boot {
        // Démarrage à froid : aucun instantané chargé.
        Boot::Cold => args.push("-no-snapshot".to_string()),
        // Reprise : seul notre instantané est chargé, et rien n'est enregistré à la
        // sortie. L'enregistrement se fait à la fermeture, et seulement s'il réussit.
        Boot::Resume => args.extend([
            "-snapshot".to_string(),
            crate::hibernate::SNAPSHOT.to_string(),
            "-no-snapshot-save".to_string(),
        ]),
    }
    if let Some(webcam) = &cfg.camera_webcam {
        args.extend([
            "-camera-back".to_string(),
            webcam.clone(),
            "-camera-front".to_string(),
            webcam.clone(),
        ]);
    }
    args.into_iter().map(OsString::from).collect()
}

/// Appareils listés par `adb devices` : (série, état).
pub fn parse_adb_devices(stdout: &str) -> Vec<(String, String)> {
    let mut in_list = false;
    let mut devices = Vec::new();
    for line in stdout.lines() {
        let line = line.trim();
        if line.starts_with("List of devices attached") {
            in_list = true;
            continue;
        }
        if !in_list || line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        if let (Some(serial), Some(state)) = (parts.next(), parts.next()) {
            devices.push((serial.to_string(), state.to_string()));
        }
    }
    devices
}

/// Les `n` dernières lignes de `text`, jointes par `\n` (fins de ligne `\r\n` acceptées).
pub fn log_tail(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortState {
    /// Les ports sont libres.
    Free,
    /// Notre émulateur (`avd_name`) tourne déjà : on le réutilise.
    OurEmulator,
    /// Un autre programme occupe un des ports.
    Other,
}

pub(crate) fn adb(r: &dyn CommandRunner, cfg: &Config, args: &[&str]) -> anyhow::Result<Output> {
    let paths = SdkPaths::new(&cfg.sdk_dir);
    let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
    r.run(&paths.adb, &args, &[])
}

fn list_devices(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<Vec<(String, String)>> {
    let o = adb(r, cfg, &["devices"])?;
    if o.status != 0 {
        bail!(
            "`adb devices` a échoué (code {}) : {}",
            o.status,
            o.stderr.trim()
        );
    }
    Ok(parse_adb_devices(&o.stdout))
}

pub fn port_state(
    r: &dyn CommandRunner,
    cfg: &Config,
    devices: &[(String, String)],
    tcp_in_use: bool,
) -> PortState {
    if !tcp_in_use {
        return PortState::Free;
    }
    let serial = serial(cfg);
    if !devices.iter().any(|(s, _)| *s == serial) {
        return PortState::Other;
    }
    if is_our_avd(r, cfg, &serial) {
        PortState::OurEmulator
    } else {
        PortState::Other
    }
}

/// Vrai si l'émulateur `serial` est notre appareil virtuel (`emu avd name`).
fn is_our_avd(r: &dyn CommandRunner, cfg: &Config, serial: &str) -> bool {
    matches!(
        adb(r, cfg, &["-s", serial, "emu", "avd", "name"]),
        Ok(o) if o.status == 0
            && o.stdout.lines().next().map(str::trim) == Some(cfg.avd_name.as_str())
    )
}

/// Vrai si un des ports (console ou gRPC) ne peut pas être ouvert sur 127.0.0.1.
fn ports_in_use(cfg: &Config) -> bool {
    [cfg.console_port, cfg.grpc_port]
        .iter()
        .any(|p| TcpListener::bind(("127.0.0.1", *p)).is_err())
}

/// Vrai tant que l'émulateur occupe un de ses ports.
pub fn running(cfg: &Config) -> bool {
    ports_in_use(cfg)
}

/// Démarre l'émulateur, ou réutilise le nôtre s'il tourne déjà (`Ok(None)`).
pub fn start(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<Option<Child>> {
    start_with(
        r,
        cfg,
        ports_in_use(cfg),
        &std::thread::sleep,
        &Instant::now,
    )
}

pub fn start_with(
    r: &dyn CommandRunner,
    cfg: &Config,
    tcp_in_use: bool,
    sleep: &dyn Fn(Duration),
    now: &dyn Fn() -> Instant,
) -> anyhow::Result<Option<Child>> {
    let devices = if tcp_in_use {
        list_devices(r, cfg).map_err(|e| anyhow!("adb ne répond pas : {e:#}"))?
    } else {
        Vec::new()
    };
    match port_state(r, cfg, &devices, tcp_in_use) {
        PortState::OurEmulator => {
            // Notre émulateur peut être encore en train de démarrer.
            wait_boot(r, cfg, None, sleep, now)?;
            return Ok(None);
        }
        PortState::Other => bail!(
            "Le port {} ou {} est déjà utilisé par un autre programme (un autre émulateur ?). \
             Ferme-le ou change les ports dans config.toml.",
            cfg.console_port,
            cfg.grpc_port
        ),
        PortState::Free => {}
    }
    // Un appareil installé avant une mise à jour reçoit le profil actuel avant son lancement.
    if let Err(e) = crate::avd::sync_profile(cfg) {
        eprintln!("⚠ Profil de l'appareil non mis à jour : {e:#}");
    }
    // La marque de veille est lue ici, une seule fois.
    let boot = crate::hibernate::take(cfg);
    match launch_once(r, cfg, boot, sleep, now) {
        Err(e) if boot == Boot::Resume => {
            // Une reprise qui échoue : un seul redémarrage à froid, puis on oublie l'instantané.
            eprintln!("⚠ Reprise d'Android impossible, redémarrage à froid : {e:#}");
            crate::hibernate::forget(r, cfg);
            launch_once(r, cfg, Boot::Cold, sleep, now).map(Some)
        }
        first => first.map(Some),
    }
}

/// Lance l'émulateur une fois et attend Android ; un échec ne laisse aucun émulateur.
fn launch_once(
    r: &dyn CommandRunner,
    cfg: &Config,
    boot: Boot,
    sleep: &dyn Fn(Duration),
    now: &dyn Fn() -> Instant,
) -> anyhow::Result<Child> {
    let paths = SdkPaths::new(&cfg.sdk_dir);
    let args = emulator_args(cfg, boot);
    let arg_refs: Vec<&OsStr> = args.iter().map(OsString::as_os_str).collect();
    let env_owned = sdk_env(cfg);
    let env = env_refs(&env_owned);
    let mut child = r.spawn(&paths.emulator, &arg_refs, &env, Some(&log_path(cfg)))?;
    let wait_cfg = Config {
        boot_timeout_secs: boot_wait(cfg, boot).as_secs(),
        ..cfg.clone()
    };
    if let Err(e) = wait_boot(r, &wait_cfg, Some(&mut child), sleep, now) {
        // Pas d'émulateur orphelin : on l'arrête avant de rendre l'erreur.
        if let Err(stop_err) = stop(r, cfg) {
            eprintln!("✘ Arrêt de l'émulateur impossible : {stop_err:#}");
        }
        wait_or_kill(&mut child);
        return Err(e);
    }
    Ok(child)
}

/// Attend la fin du processus jusqu'à `EXIT_WAIT`, puis le tue. Rend `true` si
/// le processus s'est arrêté tout seul.
pub fn wait_or_kill(child: &mut Child) -> bool {
    wait_or_kill_within(child, EXIT_WAIT)
}

/// Attend la fin du processus jusqu'à `timeout`, puis le tue. Rend `true` si
/// le processus s'est arrêté tout seul.
pub fn wait_or_kill_within(child: &mut Child, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if !matches!(child.try_wait(), Ok(None)) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    kill_tree(child);
    false
}

/// Tue l'émulateur et tous ses programmes : `emulator.exe` n'est que le lanceur de
/// la machine virtuelle, qui garderait sinon les ports et le disque.
pub fn kill_tree(child: &mut Child) {
    #[cfg(windows)]
    {
        let pid = child.id().to_string();
        let args = ["/F", "/T", "/PID", &pid].map(OsStr::new);
        let _ = crate::runner::SystemRunner.run(std::path::Path::new("taskkill"), &args, &[]);
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn dead_emulator_error(cfg: &Config, code: Option<i32>) -> anyhow::Error {
    let log = std::fs::read(log_path(cfg))
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    anyhow!(
        "L'émulateur s'est arrêté (code {}). Fin du journal :\n{}",
        code.map_or_else(|| "inconnu".to_string(), |c| c.to_string()),
        log_tail(&log, LOG_TAIL_LINES)
    )
}

/// Attente maximale d'une réponse d'Android pendant son démarrage.
const ANSWER_WITHIN: Duration = Duration::from_secs(10);

/// Attente maximale d'une reprise de veille : elle prend une dizaine de secondes, et
/// une reprise bloquée doit vite laisser place à un démarrage à froid.
const RESUME_WAIT: Duration = Duration::from_secs(40);

/// Attente maximale d'Android selon le démarrage.
pub fn boot_wait(cfg: &Config, boot: Boot) -> Duration {
    let cold = Duration::from_secs(cfg.boot_timeout_secs);
    match boot {
        Boot::Cold => cold,
        Boot::Resume => cold.min(RESUME_WAIT),
    }
}

/// Attend la fin du démarrage d'Android (`sys.boot_completed` == `1`).
pub fn wait_boot(
    r: &dyn CommandRunner,
    cfg: &Config,
    mut child: Option<&mut Child>,
    sleep: &dyn Fn(Duration),
    now: &dyn Fn() -> Instant,
) -> anyhow::Result<()> {
    let deadline = now() + Duration::from_secs(cfg.boot_timeout_secs);
    let adb = SdkPaths::new(&cfg.sdk_dir).adb;
    let serial = serial(cfg);
    let check_child = |child: &mut Option<&mut Child>| -> anyhow::Result<()> {
        if let Some(c) = child.as_deref_mut() {
            if let Some(status) = c.try_wait().context("Impossible de suivre l'émulateur")? {
                return Err(dead_emulator_error(cfg, status.code()));
            }
        }
        Ok(())
    };
    check_child(&mut child)?;
    loop {
        check_child(&mut child)?;
        // Une erreur ou un code non nul signifie seulement « pas encore prêt ».
        // Bornée : un Android figé peut ne jamais répondre.
        let args = ["-s", &serial, "shell", "getprop", "sys.boot_completed"].map(OsStr::new);
        let answer = r.run_within(&adb, &args, &[], ANSWER_WITHIN);
        let ready = matches!(answer, Ok(Some(o)) if o.status == 0 && o.stdout.trim() == "1");
        if ready {
            return Ok(());
        }
        if now() >= deadline {
            bail!(
                "Android n'a pas fini de démarrer en {} s. Lance `riotdroid doctor`.",
                cfg.boot_timeout_secs
            );
        }
        sleep(BOOT_POLL);
    }
}

/// Arrête notre émulateur ; sans émulateur riotdroid en marche, ne fait rien.
pub fn stop(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<()> {
    let serial = serial(cfg);
    if !list_devices(r, cfg)?.iter().any(|(s, _)| *s == serial) {
        return Ok(());
    }
    // Ne tue que notre appareil virtuel, jamais l'émulateur d'un autre programme.
    if !is_our_avd(r, cfg, &serial) {
        return Ok(());
    }
    sync_disk(r, cfg, &serial);
    let o = adb(r, cfg, &["-s", &serial, "emu", "kill"])?;
    if o.status != 0 {
        bail!(
            "Impossible d'arrêter l'émulateur (code {}) : {}",
            o.status,
            o.stderr.trim()
        );
    }
    Ok(())
}

/// Écrit sur le disque virtuel ce qu'Android garde encore en mémoire : `emu kill`
/// coupe sans extinction, et une connexion toute récente pourrait être perdue au
/// démarrage à froid suivant. Borné, et un échec n'empêche pas l'arrêt.
/// Rend vrai si Android l'a confirmé à temps.
pub(crate) fn sync_disk(r: &dyn CommandRunner, cfg: &Config, serial: &str) -> bool {
    let paths = SdkPaths::new(&cfg.sdk_dir);
    let args = ["-s", serial, "shell", "sync"].map(OsStr::new);
    let done = r.run_within(&paths.adb, &args, &[], SYNC_TIMEOUT);
    matches!(done, Ok(Some(o)) if o.status == 0)
}

/// Comme `stop`, mais sans rien faire si adb n'est pas encore installé
/// (Ctrl+C pendant l'installation).
pub fn stop_if_installed(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<()> {
    if !SdkPaths::new(&cfg.sdk_dir).adb.is_file() {
        return Ok(());
    }
    stop(r, cfg)
}

/// Démarre l'émulateur (sans caméra), exécute `f`, puis arrête l'émulateur
/// seulement si RiotDroid l'a lui-même démarré, y compris quand `f` échoue.
pub fn with_running<T>(
    r: &dyn CommandRunner,
    cfg: &Config,
    f: impl FnOnce() -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    with_running_with(r, cfg, &start, f)
}

pub fn with_running_with<T>(
    r: &dyn CommandRunner,
    cfg: &Config,
    start: &StartFn<'_>,
    f: impl FnOnce() -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    let no_camera = Config {
        camera_webcam: None,
        ..cfg.clone()
    };
    let child = start(r, &no_camera)?;
    let result = f();
    if let Some(mut child) = child {
        // L'erreur de `f` l'emporte sur celle de l'arrêt (affichée seulement).
        if let Err(e) = stop(r, cfg) {
            eprintln!("✘ Arrêt de l'émulateur impossible : {e:#}");
        }
        wait_or_kill(&mut child);
    }
    result
}
