//! Raccourci « RiotDroid » sur le bureau Windows, créé par PowerShell (`WScript.Shell`).

use crate::runner::CommandRunner;
use anyhow::{anyhow, bail};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

pub const SHORTCUT_NAME: &str = "RiotDroid.lnk";

/// Script PowerShell : `$args[0]` est le chemin de l'exe, passé en argument séparé
/// (jamais collé dans le script). Écrit le chemin du `.lnk` sur stdout.
pub const SHORTCUT_SCRIPT: &str = r#"$ErrorActionPreference = 'Stop'
$desktop = [Environment]::GetFolderPath('Desktop')
$lnk = Join-Path $desktop 'RiotDroid.lnk'
$shell = New-Object -ComObject WScript.Shell
$s = $shell.CreateShortcut($lnk)
$s.TargetPath = $args[0]
$s.WorkingDirectory = Split-Path $args[0]
$s.IconLocation = "$($args[0]),0"
$s.Description = "RiotDroid — Riot Mobile sur le PC"
$s.Save()
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Write-Output $lnk"#;

/// Crée (ou remplace) `RiotDroid.lnk` sur le bureau réel et renvoie son chemin.
pub fn create_shortcut(r: &dyn CommandRunner, exe: &Path) -> anyhow::Result<PathBuf> {
    let args: [&OsStr; 6] = [
        OsStr::new("-NoProfile"),
        OsStr::new("-ExecutionPolicy"),
        OsStr::new("Bypass"),
        OsStr::new("-Command"),
        OsStr::new(SHORTCUT_SCRIPT),
        exe.as_os_str(),
    ];
    let o = r.run(Path::new("powershell"), &args, &[])?;
    if o.status != 0 {
        let detail = if o.stderr.trim().is_empty() {
            o.stdout.trim()
        } else {
            o.stderr.trim()
        };
        bail!("Impossible de créer le raccourci sur le bureau : {detail}");
    }
    let path = o.stdout.trim();
    if path.is_empty() {
        return Err(anyhow!(
            "Impossible de créer le raccourci sur le bureau : PowerShell n'a renvoyé aucun chemin"
        ));
    }
    Ok(PathBuf::from(path))
}
