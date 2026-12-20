//! Webcam de l'émulateur : détection de « OBS Virtual Camera ».

use crate::config::Config;
use crate::runner::CommandRunner;
use crate::sdk::SdkPaths;
use crate::setup::{env_refs, sdk_env};
use std::ffi::OsStr;

/// Webcams listées par `emulator -webcam-list` : (nom, périphérique), depuis les lignes
/// `Camera 'webcam0' is connected to device 'X' on channel 0 ...`. Autres lignes ignorées.
pub fn parse_webcam_list(stdout: &str) -> Vec<(String, String)> {
    stdout
        .lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix("Camera '")?;
            let (name, rest) = rest.split_once("' is connected to device '")?;
            let (device, _) = rest.split_once('\'')?;
            Some((name.to_string(), device.to_string()))
        })
        .collect()
}

/// Nom de la première webcam dont le périphérique contient « OBS Virtual Camera ».
pub fn find_obs_webcam(list: &[(String, String)]) -> Option<String> {
    list.iter()
        .find(|(_, device)| device.to_lowercase().contains("obs virtual camera"))
        .map(|(name, _)| name.clone())
}

/// Interroge l'émulateur et renvoie la webcam OBS s'il y en a une.
pub fn detect_obs_webcam(r: &dyn CommandRunner, cfg: &Config) -> anyhow::Result<Option<String>> {
    let paths = SdkPaths::new(&cfg.sdk_dir);
    let env_owned = sdk_env(cfg);
    let env = env_refs(&env_owned);
    let out = r.run(&paths.emulator, &[OsStr::new("-webcam-list")], &env)?;
    Ok(find_obs_webcam(&parse_webcam_list(&out.stdout)))
}
