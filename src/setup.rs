//! `riotdroid setup` : Java, hyperviseur, outils du SDK, licences, paquets,
//! appareil virtuel et Riot Mobile.

use crate::accounts::accounts_path;
use crate::apk;
use crate::app;
use crate::avd::{
    avd_complete, avd_dir, avd_home, has_user_data, patch_config_ini, uses_play_store,
    AVD_OVERRIDES,
};
use crate::camera_install::{self, InstallState};
use crate::config::Config;
use crate::doctor::{accel_usable, find_java_home, run_doctor, Check, FIX_HYPERVISOR};
use crate::download::download_verified;
use crate::emulator::{stop_if_installed, with_running};
use crate::installation::installed_dir;
use crate::instance::lock;
use crate::java;
use crate::prerequis::{offer_hypervisor, pick_app, prepare, Ready, REBOOT};
use crate::runner::{CommandRunner, Output};
use crate::sdk::{extract_cmdline_tools, SdkPaths, CMDLINE_TOOLS_SHA256, CMDLINE_TOOLS_URL};
use crate::shortcut::create_shortcut;
use anyhow::{anyhow, bail, Context};
use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const SYSTEM_IMAGE: &str = "system-images;android-34;google_apis;x86_64";
/// Image avec Play Store des versions précédentes, supprimée à la migration.
pub const OLD_SYSTEM_IMAGE: &str = "system-images;android-34;google_apis_playstore;x86_64";

/// Question posée avant de recréer un appareil fait avec l'image Play Store.
pub const MIGRATION: &str = "L'appareil virtuel utilise l'image avec Play Store, qui demande un compte Google. Il va être recréé sans Play Store : les données de l'émulateur seront effacées et l'ancienne image (~1,5 Go) supprimée. Continuer ? (o/N)";
/// Question posée avant de recréer un appareil incomplet qui contient des données.
pub const RECREATE: &str = "L'appareil Android est incomplet, mais il contient encore les données de tes comptes. Le recréer les effacera toutes. Continuer ? (o/N)";
/// Question posée quand la caméra n'est pas installée ou pas à jour.
const CAMERA_QUESTION: &str = "Installer la caméra RiotDroid (scan des QR codes) ? Windows demandera les droits administrateur. [o/N]";
/// Erreur quand la migration est refusée.
pub const REFUSED: &str = "Appareil virtuel gardé tel quel. RiotDroid ne peut pas l'utiliser sans compte Google : relance `riotdroid setup` pour le remplacer.";
/// Erreur quand la recréation d'un appareil qui contient des données est refusée.
fn kept(avd_home: &Path) -> String {
    format!(
        "Appareil Android gardé tel quel, avec les données de tes comptes. Il manque un de ses fichiers de réglages : réponds Non tant que le dossier « {} » n'est pas sauvegardé.",
        avd_home.display()
    )
}

const BASE_PACKAGES: [&str; 2] = ["platform-tools", "emulator"];

/// Variables d'environnement des outils du SDK (l'appareil reste dans le dossier RiotDroid).
pub fn sdk_env(cfg: &Config) -> Vec<(&'static str, OsString)> {
    vec![
        ("ANDROID_SDK_ROOT", cfg.sdk_dir.clone().into_os_string()),
        ("ANDROID_HOME", cfg.sdk_dir.clone().into_os_string()),
        ("ANDROID_AVD_HOME", avd_home(cfg).into_os_string()),
    ]
}

/// Environnement des outils du SDK (sdkmanager, avdmanager) : `sdk_env`, plus
/// `JAVA_HOME` pointant sur le JDK validé par le diagnostic s'il est connu.
pub fn tools_env(cfg: &Config, java_home: Option<&Path>) -> Vec<(&'static str, OsString)> {
    let mut env = sdk_env(cfg);
    if let Some(home) = java_home {
        env.push(("JAVA_HOME", home.as_os_str().to_os_string()));
    }
    env
}

/// Première colonne de la section « Installed packages: » de `sdkmanager --list_installed`.
/// Les lignes sont séparées par `\n`, `\r\n` ou `\r` seul (barres de progression).
pub fn parse_installed_packages(sdkmanager_list: &str) -> Vec<String> {
    let mut in_section = false;
    let mut found = Vec::new();
    let normalized = sdkmanager_list.replace("\r\n", "\n");
    for line in normalized.split(['\n', '\r']) {
        let t = line.trim();
        if t.starts_with("Installed packages") {
            in_section = true;
            continue;
        }
        if !in_section {
            continue;
        }
        if t.is_empty() || t.ends_with(':') {
            if !found.is_empty() || t.ends_with(':') {
                break;
            }
            continue;
        }
        let first = t.split('|').next().unwrap_or("").trim();
        if first.is_empty() || first == "Path" || first.starts_with("---") {
            continue;
        }
        found.push(first.to_string());
    }
    found
}

pub(crate) fn env_refs<'a>(env: &'a [(&'static str, OsString)]) -> Vec<(&'static str, &'a OsStr)> {
    env.iter().map(|(k, v)| (*k, v.as_os_str())).collect()
}

fn failure(what: &str, o: &Output) -> anyhow::Error {
    anyhow!(
        "{what} (code {}) : {}",
        o.status,
        if o.stderr.trim().is_empty() {
            o.stdout.trim()
        } else {
            o.stderr.trim()
        }
    )
}

/// Avancement d'un téléchargement, sur une seule ligne de la console.
pub(crate) fn show_progress(done: u64, total: Option<u64>) {
    let mo = done / (1024 * 1024);
    match total {
        Some(t) if t > 0 => print!(
            "\rTéléchargement : {mo} Mo / {} Mo ({} %)   ",
            t / (1024 * 1024),
            done * 100 / t
        ),
        _ => print!("\rTéléchargement : {mo} Mo   "),
    }
    let _ = std::io::stdout().flush();
}

/// Télécharge, vérifie et extrait les outils en ligne de commande du SDK.
pub fn fetch_tools_real(cfg: &Config) -> anyhow::Result<()> {
    let zip = cfg.sdk_dir.join("commandlinetools-win.zip");
    println!("Téléchargement des outils du SDK Android…");
    download_verified(
        CMDLINE_TOOLS_URL,
        &zip,
        CMDLINE_TOOLS_SHA256,
        &mut show_progress,
    )?;
    println!();
    let extracted = extract_cmdline_tools(&zip, &cfg.sdk_dir);
    let _ = std::fs::remove_file(&zip);
    extracted.context("Extraction des outils du SDK impossible")
}

/// Fait `setup` en tenant le verrou `path`, pour qu'une seule installation
/// tourne à la fois (celle que propose l'installateur et celle du raccourci).
pub fn with_setup_lock<T>(
    path: &Path,
    setup: impl FnOnce() -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    let Some(_lock) = lock(path).context("Impossible de prendre le verrou d'installation")? else {
        bail!("L'installation d'Android est déjà en cours dans une autre fenêtre.");
    };
    setup()
}

/// Java et hyperviseur, puis installation. `Reboot` : Windows doit redémarrer
/// avant la suite, le message est déjà affiché. Une seule à la fois.
pub fn run_setup(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<Ready> {
    let path = accounts_path()
        .ok_or_else(|| anyhow!("Dossier de configuration introuvable."))?
        .with_file_name("setup.lock");
    with_setup_lock(&path, || run_setup_alone(r, cfg))
}

/// Le raccourci du bureau d'une copie compilée soi-même. `None` pour une copie
/// installée : l'installateur a déjà demandé s'il en fallait un.
pub fn desktop_shortcut(r: &dyn CommandRunner, exe: &Path) -> anyhow::Result<Option<PathBuf>> {
    if installed_dir(exe).is_some() {
        return Ok(None);
    }
    create_shortcut(r, exe, None).map(Some)
}

fn run_setup_alone(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<Ready> {
    let java_home_env = std::env::var_os("JAVA_HOME")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from);
    let private = java::private_home(cfg);
    let java_found = find_java_home(r, java_home_env.clone(), &private).is_some();
    let mut ready = prepare(r, cfg, java_found, &ask_console, &java::install)?;
    if ready == Ready::Continue {
        // Cherché de nouveau : Java vient peut-être d'être installé.
        let java_home = find_java_home(r, java_home_env, &private);
        let camera_dir = camera_install::install_dir();
        ready = run_setup_with(
            r,
            cfg,
            &|| run_doctor(r, cfg),
            &fetch_tools_real,
            java_home.as_deref(),
            &|r| desktop_shortcut(r, &std::env::current_exe()?),
            &ask_console,
            camera_dir.as_deref().map(camera_install::state),
            &|r| match &camera_dir {
                Some(dir) => camera_install::request_install(r, &std::env::current_exe()?, dir),
                None => Ok(()),
            },
            &|r| offer_hypervisor(r, &ask_console),
            &|r| offer_app(r, cfg),
        )?;
    }
    if ready == Ready::Reboot {
        println!("{REBOOT}");
    }
    Ok(ready)
}

/// Fait choisir le fichier de Riot Mobile et l'installe. Annulé ou raté, un
/// avertissement : le reste de l'installation est fait.
fn offer_app(r: &dyn CommandRunner, cfg: &Config) {
    const LATER: &str = "Plus tard : `riotdroid install <fichier>`.";
    println!("Choisis le fichier Riot Mobile (.apk, .xapk ou .apkm) dans la fenêtre qui s'ouvre.");
    let done = pick_app(r).and_then(|picked| match picked {
        Some(file) => with_running(r, cfg, || apk::install(r, cfg, &file)).map(|()| true),
        None => Ok(false),
    });
    match done {
        Ok(true) => {
            app::remember(cfg, true);
            println!("Riot Mobile installé pour tous les comptes.");
        }
        Ok(false) => eprintln!("⚠ Aucun fichier choisi. {LATER}"),
        Err(e) => eprintln!("⚠ Riot Mobile non installé : {e:#}\n  {LATER}"),
    }
}

/// Pose la question dans la console : `o` ou `O` = oui, tout le reste = non.
fn ask_console(question: &str) -> bool {
    print!("{question} ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    if std::io::stdin().read_line(&mut line).is_err() {
        return false;
    }
    matches!(line.trim(), "o" | "O")
}

/// `java_home` : JDK validé par le diagnostic, transmis comme `JAVA_HOME` à
/// sdkmanager et avdmanager. `shortcut` crée le raccourci du bureau, s'il en
/// faut un (son échec n'arrête pas l'installation). `confirm` pose une question
/// oui/non (migration d'un appareil fait avec l'image Play Store, recréation d'un
/// appareil incomplet qui contient des données, caméra). `camera` est l'état de la webcam
/// (`None` hors de Windows) et `install_camera` l'installe si on l'accepte (son
/// échec n'arrête pas l'installation). `fix_accel` est appelé si l'accélération
/// manque après l'installation des paquets, et `offer_app` à la fin si
/// l'appareil vient d'être créé.
#[allow(clippy::too_many_arguments)]
pub fn run_setup_with(
    r: &dyn CommandRunner,
    cfg: &Config,
    doctor: &dyn Fn() -> Vec<Check>,
    fetch_tools: &dyn Fn(&Config) -> anyhow::Result<()>,
    java_home: Option<&Path>,
    shortcut: &dyn Fn(&dyn CommandRunner) -> anyhow::Result<Option<PathBuf>>,
    confirm: &dyn Fn(&str) -> bool,
    camera: Option<InstallState>,
    install_camera: &dyn Fn(&dyn CommandRunner) -> anyhow::Result<()>,
    fix_accel: &dyn Fn(&dyn CommandRunner) -> anyhow::Result<Ready>,
    offer_app: &dyn Fn(&dyn CommandRunner),
) -> anyhow::Result<Ready> {
    // Appareil fait avec l'image Play Store : recréé seulement avec l'accord de
    // l'utilisateur ; un refus ne touche à rien.
    let migrate = uses_play_store(cfg);
    if migrate {
        if !confirm(MIGRATION) {
            bail!("{REFUSED}");
        }
        stop_if_installed(r, cfg)?;
    }
    // Appareil incomplet avec des données : recréé seulement avec l'accord de
    // l'utilisateur. La question de migration annonce déjà leur effacement.
    let mut may_erase = migrate;
    if !migrate && !avd_complete(cfg) && has_user_data(cfg) {
        if !confirm(RECREATE) {
            bail!("{}", kept(&avd_home(cfg)));
        }
        may_erase = true;
        stop_if_installed(r, cfg)?;
    }

    let failures: Vec<String> = doctor()
        .into_iter()
        .filter_map(|c| match c {
            Check::Fail { what, .. } => Some(format!("  - {what}")),
            Check::Ok(_) | Check::Warn { .. } => None,
        })
        .collect();
    if !failures.is_empty() {
        bail!(
            "Le diagnostic a échoué, installation arrêtée. Lance `riotdroid doctor` pour la marche à suivre :\n{}",
            failures.join("\n")
        );
    }

    let paths = SdkPaths::new(&cfg.sdk_dir);
    if !paths.sdkmanager.is_file() {
        fetch_tools(cfg)?;
        if !paths.sdkmanager.is_file() {
            bail!(
                "sdkmanager est introuvable après l'extraction : {}",
                paths.sdkmanager.display()
            );
        }
    }

    let env_owned = tools_env(cfg, java_home);
    let env = env_refs(&env_owned);
    let sdk_root = OsString::from(format!("--sdk_root={}", cfg.sdk_dir.display()));

    println!("Licences Google : lis-les et réponds toi-même.");
    let code = r.run_interactive(
        &paths.sdkmanager,
        &[sdk_root.as_os_str(), OsStr::new("--licenses")],
        &env,
    )?;
    if code != 0 {
        bail!(
            "sdkmanager a échoué ou les licences n'ont pas été acceptées (code {code}). Installation arrêtée."
        );
    }

    let listed = r.run(
        &paths.sdkmanager,
        &[sdk_root.as_os_str(), OsStr::new("--list_installed")],
        &env,
    )?;
    if listed.status != 0 {
        return Err(failure(
            "Impossible de lister les paquets installés",
            &listed,
        ));
    }
    let installed = parse_installed_packages(&listed.stdout);
    let missing: Vec<&str> = BASE_PACKAGES
        .iter()
        .copied()
        .chain([SYSTEM_IMAGE])
        .filter(|p| !installed.iter().any(|i| i == p))
        .collect();
    if !missing.is_empty() {
        println!("Installation des paquets : {}", missing.join(", "));
        let mut args: Vec<&OsStr> = vec![sdk_root.as_os_str()];
        args.extend(missing.iter().map(|p| OsStr::new(*p)));
        // Sortie dans la console : la progression du téléchargement reste visible.
        let code = r.run_interactive(&paths.sdkmanager, &args, &env)?;
        if code != 0 {
            bail!("L'installation des paquets a échoué (code {code}).");
        }
    }

    if !accel_usable(r, cfg) {
        if fix_accel(r)? == Ready::Reboot {
            return Ok(Ready::Reboot);
        }
        if !accel_usable(r, cfg) {
            bail!(
                "L'émulateur ne peut pas utiliser l'accélération (WHPX), installation arrêtée. {FIX_HYPERVISOR}"
            );
        }
    }

    let dir = avd_dir(cfg);
    // Appareil absent, incomplet (création interrompue) ou à migrer : recréé par-dessus.
    let create = migrate || !avd_complete(cfg);
    if create {
        // Contrôlé de nouveau : l'état a pu changer pendant les licences et le
        // téléchargement, et `--force` efface tout.
        if !may_erase && has_user_data(cfg) {
            bail!("{}", kept(&avd_home(cfg)));
        }
        println!("Création de l'appareil virtuel « {} »…", cfg.avd_name);
        std::fs::create_dir_all(avd_home(cfg))
            .with_context(|| format!("Impossible de créer {}", avd_home(cfg).display()))?;
        let args: [&OsStr; 9] = [
            OsStr::new("create"),
            OsStr::new("avd"),
            OsStr::new("-n"),
            OsStr::new(&cfg.avd_name),
            OsStr::new("-k"),
            OsStr::new(SYSTEM_IMAGE),
            OsStr::new("-d"),
            OsStr::new("pixel_7"),
            OsStr::new("--force"),
        ];
        let o = r.run_with_stdin(&paths.avdmanager, &args, &env, "no\n")?;
        if o.status != 0 {
            return Err(failure("La création de l'appareil virtuel a échoué", &o));
        }
    }
    patch_config(&dir.join("config.ini"))?;
    if migrate {
        uninstall_old_image(r, &paths.sdkmanager, &sdk_root, &env);
    }
    match shortcut(r) {
        Ok(Some(lnk)) => println!("Raccourci créé : {}", lnk.display()),
        Ok(None) => {}
        Err(e) => eprintln!("Raccourci non créé : {e:#}"),
    }
    let wanted = cfg.camera && camera.is_some_and(|s| s != InstallState::Ready);
    if wanted && confirm(CAMERA_QUESTION) {
        match install_camera(r) {
            Ok(()) => println!("Caméra RiotDroid installée."),
            Err(e) => eprintln!("⚠ Caméra non installée : {e:#}"),
        }
    }
    if create {
        offer_app(r);
    }
    println!("Installation terminée.");
    Ok(Ready::Continue)
}

/// Désinstalle l'image avec Play Store ; un échec n'est qu'un avertissement.
fn uninstall_old_image(
    r: &dyn CommandRunner,
    sdkmanager: &Path,
    sdk_root: &OsStr,
    env: &[(&'static str, &OsStr)],
) {
    println!("Suppression de l'ancienne image avec Play Store…");
    let args = [
        sdk_root,
        OsStr::new("--uninstall"),
        OsStr::new(OLD_SYSTEM_IMAGE),
    ];
    let warning = match r.run(sdkmanager, &args, env) {
        Ok(o) if o.status == 0 => return,
        Ok(o) => failure("La suppression a échoué", &o),
        Err(e) => e,
    };
    eprintln!("⚠ Ancienne image avec Play Store non supprimée : {warning:#}");
}

fn patch_config(ini: &Path) -> anyhow::Result<()> {
    let original = std::fs::read_to_string(ini)
        .with_context(|| format!("Impossible de lire {}", ini.display()))?;
    let patched = patch_config_ini(&original, &AVD_OVERRIDES);
    if patched != original {
        std::fs::write(ini, patched)
            .with_context(|| format!("Impossible d'écrire {}", ini.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::FakeRunner;
    use std::net::TcpListener;

    fn out(stdout: &str) -> Output {
        Output {
            status: 0,
            stdout: stdout.to_string(),
            stderr: String::new(),
        }
    }

    #[test]
    fn app_installed_during_setup_is_remembered() {
        let dir = tempfile::tempdir().unwrap();
        // Port console pris et notre appareil au bout : l'émulateur est réutilisé.
        let port = TcpListener::bind("127.0.0.1:0").unwrap();
        let cfg = Config {
            sdk_dir: dir.path().join("sdk"),
            console_port: port.local_addr().unwrap().port(),
            ..Config::default()
        };
        std::fs::create_dir_all(crate::avd::avd_dir(&cfg)).unwrap();
        let apk = dir.path().join("riot.apk");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&apk).unwrap());
        zip.start_file(
            "AndroidManifest.xml",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        zip.finish().unwrap();

        let r = FakeRunner::new();
        r.expect("powershell", &[], out(apk.to_str().unwrap()));
        let device = format!(
            "List of devices attached\n{}\tdevice\n",
            crate::emulator::serial(&cfg)
        );
        r.expect("adb.exe", &["devices"], out(&device));
        r.expect("adb.exe", &["emu", "avd", "name"], out("riotdroid\nOK\n"));
        r.expect("adb.exe", &["sys.boot_completed"], out("1\n"));
        r.expect("adb.exe", &["install-multiple"], out("Success\n"));
        r.expect(
            "adb.exe",
            &["pm", "list", "packages"],
            out(&format!("package:{}\n", cfg.package)),
        );

        offer_app(&r, &cfg);

        assert!(r
            .calls()
            .iter()
            .any(|(_, a)| a.iter().any(|s| s == "install-multiple")));
        assert_eq!(app::remembered(&cfg), Some(true));
    }
}
