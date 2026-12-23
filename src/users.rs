//! Utilisateurs Android : un compte Riot = un utilisateur Android secondaire
//! (id ≥ 10), créé, listé, ouvert et supprimé par `adb shell`.
//!
//! `adb shell` recolle ses arguments en une seule ligne pour le shell d'Android :
//! toute valeur variable passe donc par `sh_quote`.

use crate::app;
use crate::avd::avd_dir;
use crate::config::Config;
use crate::emulator::{adb, serial};
use crate::runner::{CommandRunner, Output};
use anyhow::bail;
use std::time::{Duration, Instant};

/// Nombre d'utilisateurs Android permis (`fw.max_users`), propriétaire compris.
pub const MAX_USERS: u32 = 64;
/// Plus petit id d'un utilisateur secondaire, donc d'un compte.
pub const FIRST_ACCOUNT_ID: u32 = 10;
/// Attente entre deux lectures des utilisateurs Android.
pub const ACCOUNT_POLL: Duration = Duration::from_millis(200);
const ROOT_TIMEOUT: Duration = Duration::from_secs(20);
const ROOT_REFUSED: &str = "Cette image ne permet pas adb root : relance `riotdroid setup`.";

/// Applis Google de l'image Android, inutiles à Riot Mobile. Toutes démarrent
/// avec Android, pour le propriétaire puis pour le compte : Riot Mobile mettait
/// alors plus de 15 s à se lancer et annonçait « Connexion hors ligne ». Ni le
/// navigateur ni les services Google, dont sa connexion a besoin.
pub const UNNEEDED_APPS: [&str; 16] = [
    "com.android.printspooler",
    "com.google.android.apps.docs",
    "com.google.android.apps.maps",
    "com.google.android.apps.messaging",
    "com.google.android.apps.photos",
    "com.google.android.apps.wellbeing",
    "com.google.android.apps.youtube.music",
    "com.google.android.as",
    "com.google.android.as.oss",
    "com.google.android.calendar",
    "com.google.android.deskclock",
    "com.google.android.gm",
    "com.google.android.googlequicksearchbox",
    "com.google.android.projection.gearhead",
    "com.google.android.tts",
    "com.google.android.youtube",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AndroidUser {
    pub id: u32,
    pub name: String,
    pub running: bool,
}

/// Valeur entre apostrophes simples pour le shell d'Android (`'` → `'\''`).
pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Id de l'utilisateur créé (`Success: created user id <N>`).
pub fn parse_created_user(stdout: &str) -> Option<u32> {
    stdout.lines().find_map(|l| {
        l.trim()
            .strip_prefix("Success: created user id ")
            .and_then(|n| n.trim().parse().ok())
    })
}

/// Utilisateurs de `pm list users` (lignes `UserInfo{10:Mon Smurf:410} running`).
pub fn parse_users(stdout: &str) -> Vec<AndroidUser> {
    stdout
        .lines()
        .filter_map(|l| {
            let rest = l.trim().strip_prefix("UserInfo{")?;
            let (inner, after) = rest.split_once('}')?;
            let (id, rest) = inner.split_once(':')?;
            let (name, _flags) = rest.rsplit_once(':')?;
            Some(AndroidUser {
                id: id.trim().parse().ok()?,
                name: name.to_string(),
                running: after.split_whitespace().any(|w| w == "running"),
            })
        })
        .collect()
}

/// Limite lue dans `pm get-max-users` (`Maximum supported users: 64`).
pub fn parse_max_users(stdout: &str) -> Option<u32> {
    stdout.lines().find_map(|l| {
        l.trim()
            .strip_prefix("Maximum supported users:")
            .and_then(|n| n.trim().parse().ok())
    })
}

fn shell(r: &dyn CommandRunner, cfg: &Config, args: &[&str]) -> anyhow::Result<Output> {
    let serial = serial(cfg);
    let mut all = vec!["-s", serial.as_str(), "shell"];
    all.extend_from_slice(args);
    adb(r, cfg, &all)
}

fn shell_ok(r: &dyn CommandRunner, cfg: &Config, args: &[&str]) -> anyhow::Result<Output> {
    let o = shell(r, cfg, args)?;
    if o.status != 0 {
        bail!(
            "`{}` a échoué (code {}) : {}",
            args.join(" "),
            o.status,
            both(&o)
        );
    }
    Ok(o)
}

/// Sorties standard et d'erreur réunies, sans blancs autour.
fn both(o: &Output) -> String {
    format!("{}\n{}", o.stdout.trim(), o.stderr.trim())
        .trim()
        .to_string()
}

/// Interroge `ready` tous les `ACCOUNT_POLL` jusqu'à `timeout` ; la pause ne dépasse
/// jamais le temps restant, et n'a pas lieu quand il ne reste rien.
fn wait_until(timeout: Duration, mut ready: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if ready() {
            return true;
        }
        let now = Instant::now();
        if now >= deadline {
            return false;
        }
        std::thread::sleep(ACCOUNT_POLL.min(deadline - now));
    }
}

/// À chaque session : `adb root`, puis limite d'utilisateurs levée à `MAX_USERS`.
/// Rend la limite lue (`pm get-max-users`, propriétaire compris).
pub fn prepare(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<u32> {
    let serial = serial(cfg);
    let o = adb(r, cfg, &["-s", &serial, "root"])?;
    if both(&o).contains("cannot run as root") {
        bail!("{ROOT_REFUSED}");
    }
    if o.status != 0 {
        bail!("`adb root` a échoué (code {}) : {}", o.status, both(&o));
    }
    // adbd redémarre : une erreur signifie seulement « pas encore prêt ».
    let rooted = wait_until(ROOT_TIMEOUT, || {
        shell(r, cfg, &["id", "-u"])
            .map(|o| o.status == 0 && o.stdout.trim() == "0")
            .unwrap_or(false)
    });
    if !rooted {
        bail!(
            "`adb root` n'a pas pris effet en {} s : relance RiotDroid.",
            ROOT_TIMEOUT.as_secs()
        );
    }
    let max = MAX_USERS.to_string();
    shell_ok(r, cfg, &["setprop", "fw.max_users", &max])?;
    let o = shell_ok(r, cfg, &["pm", "get-max-users"])?;
    let Some(n) = parse_max_users(&o.stdout) else {
        bail!("Limite d'utilisateurs illisible : {}", both(&o));
    };
    if n < 2 {
        bail!("Android limite les comptes à {n} : impossible d'en ajouter.");
    }
    Ok(n)
}

/// Version des réglages d'allègement : un compte allégé avec une autre version est relu.
pub const LIGHT_VERSION: u32 = 2;

/// Mémoire des comptes déjà allégés : une ligne `<id> <version>` par compte.
fn light_lines(cfg: &Config) -> Vec<String> {
    std::fs::read_to_string(avd_dir(cfg).join("allege.txt"))
        .map(|t| t.lines().map(str::to_string).collect())
        .unwrap_or_default()
}

fn write_light(cfg: &Config, lines: &[String]) {
    // Sans dossier d'appareil, rien à mémoriser.
    if avd_dir(cfg).is_dir() {
        let _ = std::fs::write(
            avd_dir(cfg).join("allege.txt"),
            lines.iter().map(|l| format!("{l}\n")).collect::<String>(),
        );
    }
}

fn already_lightened(cfg: &Config, id: u32) -> bool {
    let want = format!("{id} {LIGHT_VERSION}");
    light_lines(cfg).contains(&want)
}

fn forget_light(cfg: &Config, id: u32) {
    let lines = light_lines(cfg);
    let kept: Vec<String> = lines
        .iter()
        .filter(|l| l.split_whitespace().next() != Some(id.to_string().as_str()))
        .cloned()
        .collect();
    if kept.len() != lines.len() {
        write_light(cfg, &kept);
    }
}

/// Allège le compte `id`, sauf s'il l'a déjà été avec la version courante.
pub fn lighten(r: &dyn CommandRunner, cfg: &Config, id: u32) -> anyhow::Result<()> {
    if already_lightened(cfg, id) {
        return Ok(());
    }
    lighten_now(r, cfg, id)?;
    forget_light(cfg, id);
    let mut lines = light_lines(cfg);
    lines.push(format!("{id} {LIGHT_VERSION}"));
    write_light(cfg, &lines);
    Ok(())
}

/// Désactive pour l'utilisateur `id` celles de `UNNEEDED_APPS` encore actives.
fn lighten_now(r: &dyn CommandRunner, cfg: &Config, id: u32) -> anyhow::Result<()> {
    let user = id.to_string();
    let o = shell_ok(r, cfg, &["pm", "list", "packages", "-e", "--user", &user])?;
    let enabled: Vec<&str> = o
        .stdout
        .lines()
        .filter_map(|l| l.trim().strip_prefix("package:"))
        .filter(|p| UNNEEDED_APPS.contains(p))
        .collect();
    if enabled.is_empty() {
        return Ok(());
    }
    // Une seule commande adb pour toutes.
    let script: Vec<String> = enabled
        .iter()
        .map(|p| format!("pm disable-user --user {user} {p}"))
        .collect();
    let o = shell(r, cfg, &[&script.join("; ")])?;
    let done = o.stdout.matches("new state: disabled-user").count();
    if done < enabled.len() {
        bail!(
            "{done} applis désactivées sur {} : {}",
            enabled.len(),
            both(&o)
        );
    }
    Ok(())
}

/// Refuse une création quand les utilisateurs Android (propriétaire compris)
/// ont déjà atteint la limite `max` lue par `prepare`.
pub fn check_room(users: &[AndroidUser], max: u32) -> anyhow::Result<()> {
    if users.len() >= max as usize {
        bail!(
            "Android limite les comptes à {} : supprime un compte ou réduis le nombre de comptes.",
            max.saturating_sub(1)
        );
    }
    Ok(())
}

/// Crée l'utilisateur Android du compte et renvoie son id.
pub fn create(r: &dyn CommandRunner, cfg: &Config, name: &str) -> anyhow::Result<u32> {
    let quoted = sh_quote(name);
    let o = shell(r, cfg, &["pm", "create-user", &quoted])?;
    let Some(id) = parse_created_user(&o.stdout) else {
        bail!("Création du compte impossible : {}", both(&o));
    };
    let user = id.to_string();
    let finish = || -> anyhow::Result<()> {
        shell_ok(
            r,
            cfg,
            &[
                "settings",
                "put",
                "--user",
                &user,
                "secure",
                "user_setup_complete",
                "1",
            ],
        )?;
        if app::is_installed(r, cfg)? {
            install_existing(r, cfg, &user)?;
        }
        Ok(())
    };
    if let Err(e) = finish() {
        // Pas d'utilisateur Android à moitié prêt : on le retire.
        if let Err(e2) = remove(r, cfg, id) {
            eprintln!("⚠ L'utilisateur Android {id} n'a pas pu être supprimé : {e2:#}");
        }
        bail!("Création du compte impossible : {e:#}");
    }
    Ok(id)
}

fn install_existing(r: &dyn CommandRunner, cfg: &Config, user: &str) -> anyhow::Result<()> {
    let pkg = sh_quote(&cfg.package);
    shell_ok(r, cfg, &["pm", "install-existing", "--user", user, &pkg])?;
    Ok(())
}

/// Supprime l'utilisateur Android d'un compte (et toutes ses données).
/// Les utilisateurs d'id < 10 (dont le propriétaire, 0) sont refusés.
pub fn remove(r: &dyn CommandRunner, cfg: &Config, id: u32) -> anyhow::Result<()> {
    if id < FIRST_ACCOUNT_ID {
        bail!("L'utilisateur Android {id} n'est pas un compte : il ne peut pas être supprimé.");
    }
    let user = id.to_string();
    let o = shell(r, cfg, &["pm", "remove-user", &user])?;
    if !o.stdout.contains("Success: removed user") {
        bail!("Suppression du compte impossible : {}", both(&o));
    }
    // Android peut redonner ce numéro à un nouveau compte, à alléger lui aussi.
    forget_light(cfg, id);
    Ok(())
}

/// Utilisateurs Android de l'émulateur.
pub fn list(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<Vec<AndroidUser>> {
    let o = shell_ok(r, cfg, &["pm", "list", "users"])?;
    Ok(parse_users(&o.stdout))
}

/// Bascule sur l'utilisateur `id`, attend qu'Android l'ait ouvert et déverrouillé
/// (`timeout` au plus), puis arrête les autres comptes encore en marche.
pub fn switch_to(
    r: &dyn CommandRunner,
    cfg: &Config,
    id: u32,
    timeout: Duration,
) -> anyhow::Result<()> {
    let user = id.to_string();
    shell_ok(r, cfg, &["am", "switch-user", &user])?;
    // Dernières réponses lues, pour le message d'erreur.
    let mut current = String::new();
    let mut state = String::new();
    // Pas `sys.user.<id>.ce_available` : Android 14 ne la pose que pour
    // l'utilisateur 0, jamais pour un compte.
    let ready = wait_until(timeout, || {
        let read = |args: &[&str]| match shell(r, cfg, args) {
            // Un avertissement d'adb sur stderr ne doit pas masquer la réponse.
            Ok(o) if !o.stdout.trim().is_empty() => o.stdout.trim().to_string(),
            Ok(o) => both(&o),
            Err(e) => format!("{e:#}"),
        };
        current = read(&["am", "get-current-user"]);
        state = read(&["am", "get-started-user-state", &user]);
        current == user && state == "RUNNING_UNLOCKED"
    });
    if !ready {
        bail!(
            "Le compte n'a pas démarré dans l'émulateur en {} s (utilisateur ouvert : {current}, état : {state}).",
            timeout.as_secs()
        );
    }
    // Arrêter les autres comptes économise la mémoire, sans être indispensable.
    let users = match list(r, cfg) {
        Ok(users) => users,
        Err(e) => {
            eprintln!("⚠ Liste des comptes Android impossible : {e:#}");
            return Ok(());
        }
    };
    for other in users {
        if other.id >= FIRST_ACCOUNT_ID && other.id != id && other.running {
            let other_id = other.id.to_string();
            if let Err(e) = shell_ok(r, cfg, &["am", "stop-user", &other_id]) {
                eprintln!("⚠ Arrêt du compte Android {other_id} impossible : {e:#}");
            }
        }
    }
    Ok(())
}

/// Vrai si Riot Mobile est (ou vient d'être rendu) disponible pour l'utilisateur
/// `id` ; faux s'il n'est pas installé non plus pour le propriétaire.
pub fn ensure_app(r: &dyn CommandRunner, cfg: &Config, id: u32) -> anyhow::Result<bool> {
    let user = id.to_string();
    let pkg = sh_quote(&cfg.package);
    let o = shell_ok(r, cfg, &["pm", "list", "packages", "--user", &user, &pkg])?;
    let wanted = format!("package:{}", cfg.package);
    if o.stdout.lines().any(|l| l.trim() == wanted) {
        return Ok(true);
    }
    if !app::is_installed(r, cfg)? {
        return Ok(false);
    }
    install_existing(r, cfg, &user)?;
    Ok(true)
}
