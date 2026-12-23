//! Lancement de Riot Mobile dans l'émulateur.

use crate::avd::avd_dir;

use crate::config::Config;
use crate::emulator::{adb, serial};
use crate::runner::{CommandRunner, Output};
use anyhow::bail;
use std::time::{Duration, Instant};

/// Erreur quand Riot Mobile n'est pas installée dans l'émulateur.
pub const NOT_INSTALLED: &str = "Riot Mobile n'est pas installé dans l'émulateur. Télécharge-le (.apk, .xapk ou .apkm) puis lance `riotdroid install <fichier>`.";

/// Mémoire « Riot Mobile installé », à côté du disque d'Android : recréer
/// l'appareil l'efface avec lui.
const MEMORY: &str = "riot-mobile.txt";

/// Ce qui a été retenu de Riot Mobile ; `None` : inconnu.
pub fn remembered(cfg: &Config) -> Option<bool> {
    match std::fs::read_to_string(avd_dir(cfg).join(MEMORY))
        .ok()?
        .trim()
    {
        "oui" => Some(true),
        "non" => Some(false),
        _ => None,
    }
}

/// Retient si Riot Mobile est installé. Un échec (pas d'appareil) est ignoré :
/// ce n'est qu'un indice pour la fenêtre des comptes.
pub fn remember(cfg: &Config, installed: bool) {
    let text = if installed { "oui" } else { "non" };
    let _ = std::fs::write(avd_dir(cfg).join(MEMORY), text);
}

/// Retient l'absence de Riot Mobile si l'ouverture d'un compte l'a constatée.
pub(crate) fn remember_refusal(cfg: &Config, error: &anyhow::Error) {
    if error.to_string() == NOT_INSTALLED {
        remember(cfg, false);
    }
}

/// Attente maximale d'Internet dans Android avant de lancer Riot Mobile. Au-delà
/// (PC hors ligne), il est lancé quand même et le dit lui-même.
pub const NETWORK_WAIT: Duration = Duration::from_secs(15);
const NETWORK_PAUSE: Duration = Duration::from_millis(500);

fn check(what: &str, o: &Output) -> anyhow::Result<()> {
    if o.status != 0 {
        bail!("{what} a échoué (code {}) : {}", o.status, o.stderr.trim());
    }
    Ok(())
}

/// Vrai si le package de Riot Mobile est installé (ligne exacte `package:<package>`).
pub fn is_installed(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<bool> {
    let serial = serial(cfg);
    let o = adb(
        r,
        cfg,
        &[
            "-s",
            &serial,
            "shell",
            "pm",
            "list",
            "packages",
            &cfg.package,
        ],
    )?;
    check("`pm list packages`", &o)?;
    let wanted = format!("package:{}", cfg.package);
    Ok(o.stdout.lines().any(|l| l.trim() == wanted))
}

/// Lit `dumpsys connectivity` : vrai si le réseau par défaut d'Android a Internet
/// (capacité `VALIDATED`). `None` si la réponse n'est pas celle attendue.
pub fn parse_online(dump: &str) -> Option<bool> {
    let mut lines = dump.lines().map(str::trim);
    let network = lines.find_map(|l| l.strip_prefix("Active default network:"))?;
    // Le même texte existe ailleurs dans la ligne (`IS_VALIDATED`,
    // `EVER_VALIDATED`) et dans le journal des anciens réseaux, plus bas.
    let agent = format!("NetworkAgentInfo{{network{{{}}}", network.trim());
    Some(lines.any(|l| {
        l.starts_with(&agent)
            && l.split_once(" Capabilities: ")
                .and_then(|(_, rest)| rest.split_whitespace().next())
                .is_some_and(|caps| caps.split('&').any(|cap| cap == "VALIDATED"))
    }))
}

/// Attend qu'Android ait Internet : juste après son démarrage il se dit prêt
/// plusieurs secondes avant, et Riot Mobile annoncerait une absence d'Internet.
/// S'arrête à `NETWORK_WAIT`, si `closed`, ou si l'état du réseau est illisible.
fn wait_online(
    r: &dyn CommandRunner,
    cfg: &Config,
    closed: &dyn Fn() -> bool,
    sleep: &dyn Fn(Duration),
    now: &dyn Fn() -> Instant,
) {
    let serial = serial(cfg);
    let deadline = now() + NETWORK_WAIT;
    loop {
        let online = match adb(r, cfg, &["-s", &serial, "shell", "dumpsys", "connectivity"]) {
            Ok(o) if o.status == 0 => parse_online(&o.stdout),
            // adb répond mal : pas encore prêt.
            Ok(_) => Some(false),
            Err(_) => None,
        };
        if online != Some(false) || now() >= deadline || closed() {
            return;
        }
        sleep(NETWORK_PAUSE);
    }
}

/// Lance Riot Mobile si elle est installée, sinon erreur `NOT_INSTALLED`, dès
/// qu'Android a Internet. Rien n'est lancé si `closed` (fenêtre fermée) le dit
/// pendant cette attente.
/// Ouvre Riot Mobile pour l'utilisateur `user` : son activité est lue et lancée
/// directement, sinon `monkey` la lance comme avant.
pub fn start_app(r: &dyn CommandRunner, cfg: &Config, user: u32) -> anyhow::Result<()> {
    let serial = serial(cfg);
    let user = user.to_string();
    let o = adb(
        r,
        cfg,
        &[
            "-s",
            &serial,
            "shell",
            "cmd",
            "package",
            "resolve-activity",
            "--brief",
            "--user",
            &user,
            "-c",
            "android.intent.category.LAUNCHER",
            &cfg.package,
        ],
    )?;
    let component = o
        .stdout
        .lines()
        .map(str::trim)
        .rfind(|l| l.contains('/') && !l.contains(' '))
        .map(str::to_string);
    if let (0, Some(component)) = (o.status, component) {
        let o = adb(
            r,
            cfg,
            &[
                "-s", &serial, "shell", "am", "start", "--user", &user, "-n", &component,
            ],
        )?;
        return check("Le lancement de Riot Mobile (am start)", &o);
    }
    let o = adb(
        r,
        cfg,
        &[
            "-s",
            &serial,
            "shell",
            "monkey",
            "-p",
            &cfg.package,
            "-c",
            "android.intent.category.LAUNCHER",
            "1",
        ],
    )?;
    check("Le lancement de Riot Mobile (monkey)", &o)
}

pub fn launch(
    r: &dyn CommandRunner,
    cfg: &Config,
    closed: &dyn Fn() -> bool,
) -> anyhow::Result<()> {
    launch_with(r, cfg, closed, &std::thread::sleep, &Instant::now)
}

/// Comme `launch`, avec l'horloge fournie.
/// Ouvre Riot Mobile pour le compte `user` : lancement direct de son activité.
pub fn launch_as(
    r: &dyn CommandRunner,
    cfg: &Config,
    user: u32,
    closed: &dyn Fn() -> bool,
) -> anyhow::Result<()> {
    launch_inner(
        r,
        cfg,
        Some(user),
        closed,
        &std::thread::sleep,
        &Instant::now,
    )
}

pub fn launch_with(
    r: &dyn CommandRunner,
    cfg: &Config,
    closed: &dyn Fn() -> bool,
    sleep: &dyn Fn(Duration),
    now: &dyn Fn() -> Instant,
) -> anyhow::Result<()> {
    launch_inner(r, cfg, None, closed, sleep, now)
}

fn launch_inner(
    r: &dyn CommandRunner,
    cfg: &Config,
    user: Option<u32>,
    closed: &dyn Fn() -> bool,
    sleep: &dyn Fn(Duration),
    now: &dyn Fn() -> Instant,
) -> anyhow::Result<()> {
    let installed = is_installed(r, cfg)?;
    remember(cfg, installed);
    if !installed {
        bail!("{NOT_INSTALLED}");
    }
    wait_online(r, cfg, closed, sleep, now);
    if closed() {
        return Ok(());
    }
    if let Some(user) = user {
        return start_app(r, cfg, user);
    }
    let serial = serial(cfg);
    let o = adb(
        r,
        cfg,
        &[
            "-s",
            &serial,
            "shell",
            "monkey",
            "-p",
            &cfg.package,
            "-c",
            "android.intent.category.LAUNCHER",
            "1",
        ],
    )?;
    check("Le lancement de Riot Mobile (monkey)", &o)
}
