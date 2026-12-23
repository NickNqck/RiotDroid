//! Ce que `setup` met en place avant le diagnostic (Java, Plateforme
//! d'hyperviseur Windows) et le choix du fichier de Riot Mobile.

use crate::camera_install::{system32, system_program};
use crate::config::Config;
use crate::doctor::{accel_usable, ps_bool, PS_FIRMWARE, PS_HYPERVISOR};
use crate::runner::{CommandRunner, Output};
use crate::sdk::SdkPaths;
use anyhow::bail;
use std::ffi::OsStr;
use std::path::PathBuf;

/// Suite à donner après la mise en place.
#[derive(Debug, PartialEq)]
pub enum Ready {
    Continue,
    Reboot,
}

/// Affiché quand Windows doit redémarrer (RiotDroid ne le fait jamais lui-même).
pub const REBOOT: &str = "Redémarre Windows, puis ouvre RiotDroid : l'installation reprendra.";

const QUESTION: &str = "La « Plateforme d'hyperviseur Windows » est nécessaire et désactivée. L'activer ? Windows demandera les droits administrateur. (o/N)";
const REFUSED: &str = "Activation refusée : relance RiotDroid et accepte la demande de Windows.";

const DISM_ENV: &str = "RIOTDROID_DISM";
/// Code de Windows « opération annulée » : la demande de droits a été refusée.
const CANCELLED: i32 = 1223;
/// Code de `dism` : réussi, redémarrage nécessaire.
const REBOOT_REQUIRED: i32 = 3010;

const ENABLE_SCRIPT: &str = "$ErrorActionPreference='Stop'; try { $p = Start-Process -FilePath $env:RIOTDROID_DISM -ArgumentList '/online','/enable-feature','/featurename:HypervisorPlatform','/all','/norestart' -Verb RunAs -Wait -PassThru } catch { exit 1223 }; if ($null -eq $p) { exit 1223 }; exit $p.ExitCode";

const PICK_SCRIPT: &str = r#"$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
$owner = New-Object System.Windows.Forms.Form
$owner.TopMost = $true
$dialog = New-Object System.Windows.Forms.OpenFileDialog
$dialog.Title = 'Choisis le fichier Riot Mobile'
$dialog.Filter = 'Riot Mobile (*.apk;*.xapk;*.apkm)|*.apk;*.xapk;*.apkm'
if ($dialog.ShowDialog($owner) -eq [System.Windows.Forms.DialogResult]::OK) {
    [Console]::OutputEncoding = [System.Text.Encoding]::UTF8
    Write-Output $dialog.FileName
}"#;

const FOLDER_SCRIPT: &str = r#"$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
$owner = New-Object System.Windows.Forms.Form
$owner.TopMost = $true
$dialog = New-Object System.Windows.Forms.FolderBrowserDialog
$dialog.Description = 'Choisis le dossier d''Android'
if ($dialog.ShowDialog($owner) -eq [System.Windows.Forms.DialogResult]::OK) {
    [Console]::OutputEncoding = [System.Text.Encoding]::UTF8
    Write-Output $dialog.SelectedPath
}"#;

/// Fenêtre Windows de choix du dossier d'Android ; annulée : `None`.
pub fn pick_folder(r: &dyn CommandRunner) -> anyhow::Result<Option<PathBuf>> {
    let out = powershell(r, FOLDER_SCRIPT, &[])?;
    if out.status != 0 {
        bail!(
            "La fenêtre de choix du dossier n'a pas pu s'ouvrir : {}",
            out.stderr.trim()
        );
    }
    let path = out.stdout.trim();
    Ok((!path.is_empty()).then(|| PathBuf::from(path)))
}

fn powershell(
    r: &dyn CommandRunner,
    script: &str,
    env: &[(&str, &OsStr)],
) -> anyhow::Result<Output> {
    let program = system_program(system32(), &["WindowsPowerShell", "v1.0"], "powershell");
    let args = [
        OsStr::new("-NoProfile"),
        OsStr::new("-STA"),
        OsStr::new("-Command"),
        OsStr::new(script),
    ];
    r.run(&program, &args, env)
}

/// Active la « Plateforme d'hyperviseur Windows » avec `dism`, en administrateur.
pub fn enable_hypervisor(r: &dyn CommandRunner) -> anyhow::Result<Ready> {
    let dism = system_program(system32(), &[], "dism");
    let out = powershell(r, ENABLE_SCRIPT, &[(DISM_ENV, dism.as_os_str())])?;
    match out.status {
        0 => Ok(Ready::Continue),
        REBOOT_REQUIRED => Ok(Ready::Reboot),
        CANCELLED => bail!("{REFUSED}"),
        code => {
            bail!("L'activation de la Plateforme d'hyperviseur Windows a échoué (code {code}).")
        }
    }
}

/// Propose d'activer l'hyperviseur, seulement si la virtualisation est activée
/// dans le BIOS (un hyperviseur déjà actif le prouve aussi). Un refus continue :
/// le diagnostic explique ensuite.
pub fn offer_hypervisor(
    r: &dyn CommandRunner,
    confirm: &dyn Fn(&str) -> bool,
) -> anyhow::Result<Ready> {
    let bios = ps_bool(r, PS_FIRMWARE) == Some(true) || ps_bool(r, PS_HYPERVISOR) == Some(true);
    if bios && confirm(QUESTION) {
        enable_hypervisor(r)
    } else {
        Ok(Ready::Continue)
    }
}

/// Java (téléchargé s'il n'y en a pas d'utilisable), puis hyperviseur.
pub fn prepare(
    r: &dyn CommandRunner,
    cfg: &Config,
    java_found: bool,
    confirm: &dyn Fn(&str) -> bool,
    fetch_java: &dyn Fn(&Config) -> anyhow::Result<()>,
) -> anyhow::Result<Ready> {
    if !java_found {
        fetch_java(cfg)?;
    }
    // Émulateur installé : il juge lui-même, comme dans le diagnostic.
    let inactive = if SdkPaths::new(&cfg.sdk_dir).emulator.is_file() {
        !accel_usable(r, cfg)
    } else {
        ps_bool(r, PS_HYPERVISOR) == Some(false)
    };
    if inactive {
        offer_hypervisor(r, confirm)
    } else {
        Ok(Ready::Continue)
    }
}

/// Fenêtre Windows de choix du fichier de Riot Mobile ; annulée : `None`.
pub fn pick_app(r: &dyn CommandRunner) -> anyhow::Result<Option<PathBuf>> {
    let out = powershell(r, PICK_SCRIPT, &[])?;
    if out.status != 0 {
        bail!(
            "La fenêtre de choix du fichier n'a pas pu s'ouvrir : {}",
            out.stderr.trim()
        );
    }
    let path = out.stdout.trim();
    Ok((!path.is_empty()).then(|| PathBuf::from(path)))
}
