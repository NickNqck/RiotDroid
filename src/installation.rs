//! Ce que l'installateur demande à RiotDroid : après la pose des fichiers,
//! raccourcis et commande `riotdroid` ; avant la désinstallation, leur retrait.

use crate::accounts::Registry;
use crate::camera_install;
use crate::config::Config;
use crate::emulator::{self, EXIT_WAIT};
use crate::java;
use crate::runner::CommandRunner;
use crate::sdk::SdkPaths;
use crate::shortcut::{
    account_shortcuts, create_shortcut, detail, powershell, remove_menu_shortcut, remove_shortcut,
};
use anyhow::bail;
use std::ffi::OsStr;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Désinstalleur posé à côté de `riotdroid.exe` : sa présence marque la copie
/// installée.
pub const UNINSTALLER: &str = "Desinstaller.exe";

/// Script qui ajoute (`RIOTDROID_ADD` = 1) ou retire le dossier `RIOTDROID_DIR`
/// du `Path` de l'utilisateur, sans développer les `%VARIABLES%`, puis prévient
/// Windows.
pub const PATH_SCRIPT: &str = r#"$ErrorActionPreference = 'Stop'
$k = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment')
$old = [string]$k.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
$parts = @($old.Split(';') | Where-Object { $_ -and $_.TrimEnd('\') -ne $env:RIOTDROID_DIR.TrimEnd('\') })
if ($env:RIOTDROID_ADD -eq '1') { $parts = @($env:RIOTDROID_DIR) + $parts }
$k.SetValue('Path', ($parts -join ';'), 'ExpandString')
[Environment]::SetEnvironmentVariable('RIOTDROID_SIGNAL', $null, 'User')"#;

/// Pause entre deux essais d'effacement.
const ERASE_PAUSE: Duration = Duration::from_millis(500);

/// Dossier de `exe` s'il a été posé par l'installateur.
pub fn installed_dir(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    dir.join(UNINSTALLER).is_file().then(|| dir.to_path_buf())
}

/// Résultat de `after_install`.
pub enum After {
    Done,
    /// Une autre copie de RiotDroid (`cargo install`) existe.
    OtherCopy(PathBuf),
}

fn set_command(r: &dyn CommandRunner, exe: &Path, add: bool) -> anyhow::Result<()> {
    let Some(dir) = exe.parent() else {
        bail!("Dossier de RiotDroid introuvable.");
    };
    let add = OsStr::new(if add { "1" } else { "0" });
    let o = powershell(
        r,
        PATH_SCRIPT,
        &[("RIOTDROID_DIR", dir.as_os_str()), ("RIOTDROID_ADD", add)],
    )?;
    if o.status != 0 {
        bail!(
            "Impossible de modifier la commande « riotdroid » (Path) : {}",
            detail(&o)
        );
    }
    Ok(())
}

/// Recrée le raccourci du menu et ceux des comptes déjà sur le bureau, pour
/// qu'ils visent `exe`, puis ajoute la commande `riotdroid`. Tout est tenté ;
/// les échecs sont réunis dans l'erreur.
pub fn after_install(
    r: &dyn CommandRunner,
    exe: &Path,
    reg: &Registry,
    home: Option<&Path>,
) -> anyhow::Result<After> {
    let mut failures = Vec::new();
    let mut note = |result: anyhow::Result<()>| {
        if let Err(e) = result {
            failures.push(format!("{e:#}"));
        }
    };
    note(create_shortcut(r, exe, None).map(drop));
    match account_shortcuts(r) {
        Ok(names) => {
            for account in names.iter().filter_map(|name| reg.find(name)) {
                note(create_shortcut(r, exe, Some(&account.name)).map(drop));
            }
        }
        Err(e) => note(Err(e)),
    }
    note(set_command(r, exe, true));
    if !failures.is_empty() {
        bail!("{}", failures.join("\n"));
    }
    let copy = home.map(|h| h.join(".cargo").join("bin").join("riotdroid.exe"));
    Ok(match copy {
        Some(copy) if copy.is_file() && copy != exe => After::OtherCopy(copy),
        _ => After::Done,
    })
}

/// Les deux dossiers de données de RiotDroid (`...\RiotDroid`).
pub struct DataDirs {
    pub local: PathBuf,
    pub roaming: PathBuf,
}

/// Prépare la désinstallation et rend les avertissements. `erase` : efface aussi
/// ces dossiers de données (Android et les comptes).
pub fn before_uninstall(
    r: &dyn CommandRunner,
    cfg: &Config,
    exe: &Path,
    reg: &Registry,
    erase: Option<&DataDirs>,
) -> Vec<String> {
    let camera = camera_install::install_dir();
    before_uninstall_with(r, cfg, exe, reg, erase, camera.as_deref())
}

/// Comme `before_uninstall`, avec le dossier de la webcam fourni.
pub fn before_uninstall_with(
    r: &dyn CommandRunner,
    cfg: &Config,
    exe: &Path,
    reg: &Registry,
    erase: Option<&DataDirs>,
    camera_dir: Option<&Path>,
) -> Vec<String> {
    let mut warnings = Vec::new();
    let mut warn = |what: &str, result: anyhow::Result<()>| {
        if let Err(e) = result {
            warnings.push(format!("{what} : {e:#}"));
        }
    };
    warn(
        "Arrêt de l'émulateur impossible",
        emulator::stop_if_installed(r, cfg),
    );
    if let Some(dir) = camera_dir {
        let installed = [camera_install::DLL_NAME, camera_install::HELPER_NAME]
            .iter()
            .any(|name| dir.join(name).exists());
        if installed {
            warn(
                "La caméra RiotDroid n'a pas été retirée",
                camera_install::request_uninstall(r, exe, dir),
            );
        }
    }
    warn("Raccourci du menu gardé", remove_menu_shortcut(r));
    // Les comptes du registre, puis les raccourcis restés sur le bureau (compte
    // supprimé, registre illisible).
    let mut names: Vec<String> = reg.accounts.iter().map(|a| a.name.clone()).collect();
    match account_shortcuts(r) {
        Ok(found) => {
            for name in found {
                if !names
                    .iter()
                    .any(|n| n.to_lowercase() == name.to_lowercase())
                {
                    names.push(name);
                }
            }
        }
        Err(e) => warn("Raccourcis des comptes non vérifiés", Err(e)),
    }
    for name in &names {
        warn("Raccourci d'un compte gardé", remove_shortcut(r, name));
    }
    warn("Commande « riotdroid » gardée", set_command(r, exe, false));
    if let Some(data) = erase {
        // Le serveur adb, lancé depuis le SDK, empêcherait de l'effacer. S'il
        // reste, l'effacement le signalera.
        // Un SDK extérieur n'est pas effacé : son serveur est laissé.
        let ours = [&data.local, &data.roaming]
            .iter()
            .any(|dir| cfg.sdk_dir.starts_with(dir));
        let adb = SdkPaths::new(&cfg.sdk_dir).adb;
        if ours && adb.is_file() {
            let _ = r.run(&adb, &[OsStr::new("kill-server")], &[]);
        }
        for dir in [&data.local, &data.roaming] {
            warn("Données non effacées", erase_folder(dir));
        }
        // Vérifié après l'effacement : tout ce qui reste est ailleurs.
        if cfg.sdk_dir.exists() && !cfg.sdk_dir.starts_with(&data.local) {
            warnings.push(external_sdk_warning(cfg));
        }
    }
    warnings
}

/// Le SDK hors de RiotDroid est gardé, avec l'appareil virtuel et ses comptes.
fn external_sdk_warning(cfg: &Config) -> String {
    let mut text = format!(
        "Le dossier Android « {} » est en dehors de RiotDroid : il a été gardé, et il contient \
         encore les données des comptes (connexions Riot).",
        cfg.sdk_dir.display()
    );
    let java = java::private_home(cfg);
    // La marque distingue le Java de RiotDroid d'un « java » de l'utilisateur.
    if java.join(java::MARKER).is_file() {
        text.push_str(&format!(
            " Le Java de RiotDroid, « {} », à côté, est gardé aussi.",
            java.display()
        ));
    }
    text.push_str(" Supprime-les toi-même si tu n'en as plus besoin.");
    text
}

/// Avertissement du retrait quand `config.toml` ne se lit pas.
pub fn unreadable_config_warning(error: &anyhow::Error, erase: bool) -> String {
    let mut text = format!("{error:#}");
    if erase {
        text.push_str(
            "\nUn emplacement personnalisé d'Android (sdk_dir) n'a pas pu être lu : \
             des données peuvent y rester.",
        );
    }
    text
}

/// Efface `dir` et son contenu ; absent = Ok.
fn erase_folder(dir: &Path) -> anyhow::Result<()> {
    erase_folder_with(
        dir,
        &|d| std::fs::remove_dir_all(d),
        &std::thread::sleep,
        &Instant::now,
    )
}

/// Comme `erase_folder`, avec l'effacement et l'horloge fournis. Réessaie aussi
/// longtemps que l'émulateur peut mettre à se fermer et à rendre ses fichiers.
pub fn erase_folder_with(
    dir: &Path,
    remove: &dyn Fn(&Path) -> std::io::Result<()>,
    sleep: &dyn Fn(Duration),
    now: &dyn Fn() -> Instant,
) -> anyhow::Result<()> {
    let deadline = now() + EXIT_WAIT;
    loop {
        match remove(dir) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) if now() >= deadline => bail!("{} : {e}", dir.display()),
            Err(_) => sleep(ERASE_PAUSE),
        }
    }
}
