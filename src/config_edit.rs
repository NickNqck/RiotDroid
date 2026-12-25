//! Modifie `config.toml` clé par clé : les commentaires, l'ordre et les clés
//! inconnues sont gardés. Un fichier illisible n'est jamais modifié.

use crate::config::Config;
use crate::state::write_atomically;
use anyhow::{anyhow, Context};
use std::path::{Path, PathBuf};
use toml_edit::{DocumentMut, Item, Value};

/// Toutes les clés de `config.toml`, dans l'ordre de `Config`.
pub const KEYS: [&str; 14] = [
    "camera",
    "camera_zone",
    "maj",
    "veille",
    "gpu",
    "coeurs",
    "memoire",
    "flip_frames",
    "sdk_dir",
    "boot_timeout_secs",
    "console_port",
    "grpc_port",
    "avd_name",
    "package",
];

/// Un réglage à écrire dans `config.toml`.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Camera(bool),
    CameraZone(u32),
    Updates(bool),
    Hibernate(bool),
    Gpu(String),
    /// 0 : automatique.
    Cores(u32),
    /// En Go ; 0 : automatique.
    Memory(u32),
    FlipFrames(bool),
    SdkDir(PathBuf),
    BootTimeout(u64),
    ConsolePort(u16),
    GrpcPort(u16),
    AvdName(String),
    Package(String),
}

/// Quand un réglage prend effet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Applies {
    /// Tout de suite, dans la session ouverte.
    Now,
    /// Au prochain démarrage de Riot Mobile.
    NextOpening,
    /// Au prochain démarrage d'Android.
    AndroidRestart,
}

impl Change {
    /// La clé de `config.toml` que ce réglage écrit.
    pub fn key(&self) -> &'static str {
        match self {
            Change::Camera(_) => "camera",
            Change::CameraZone(_) => "camera_zone",
            Change::Updates(_) => "maj",
            Change::Hibernate(_) => "veille",
            Change::Gpu(_) => "gpu",
            Change::Cores(_) => "coeurs",
            Change::Memory(_) => "memoire",
            Change::FlipFrames(_) => "flip_frames",
            Change::SdkDir(_) => "sdk_dir",
            Change::BootTimeout(_) => "boot_timeout_secs",
            Change::ConsolePort(_) => "console_port",
            Change::GrpcPort(_) => "grpc_port",
            Change::AvdName(_) => "avd_name",
            Change::Package(_) => "package",
        }
    }

    /// Quand ce réglage prend effet.
    pub fn applies(&self) -> Applies {
        match self {
            Change::CameraZone(_) | Change::FlipFrames(_) | Change::Updates(_) => Applies::Now,
            Change::BootTimeout(_) | Change::Package(_) => Applies::NextOpening,
            Change::Camera(_)
            | Change::Hibernate(_)
            | Change::Gpu(_)
            | Change::Cores(_)
            | Change::Memory(_)
            | Change::SdkDir(_)
            | Change::ConsolePort(_)
            | Change::GrpcPort(_)
            | Change::AvdName(_) => Applies::AndroidRestart,
        }
    }

    fn value(&self) -> Value {
        match self {
            Change::Camera(v)
            | Change::Updates(v)
            | Change::FlipFrames(v)
            | Change::Hibernate(v) => Value::from(*v),
            Change::CameraZone(v) | Change::Cores(v) | Change::Memory(v) => {
                Value::from(i64::from(*v))
            }
            Change::Gpu(v) | Change::AvdName(v) | Change::Package(v) => Value::from(v.as_str()),
            Change::SdkDir(v) => Value::from(v.display().to_string()),
            Change::BootTimeout(v) => Value::from(*v as i64),
            Change::ConsolePort(v) | Change::GrpcPort(v) => Value::from(i64::from(*v)),
        }
    }
}

/// Écrit ces réglages dans `path`, en gardant le reste du fichier. Le fichier
/// n'est remplacé qu'après une relecture réussie.
pub fn save(path: &Path, changes: &[Change]) -> anyhow::Result<()> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e).with_context(|| format!("Impossible de lire {}", path.display())),
    };
    let mut doc: DocumentMut = text.parse().map_err(|e| {
        anyhow!(
            "config.toml illisible ({}) : {e}. Corrige ce fichier ou remets les réglages d'origine.",
            path.display()
        )
    })?;
    for change in changes {
        put(&mut doc, change.key(), change.value());
    }
    let new_text = doc.to_string();
    // Relu avant d'être écrit : une valeur hors de son type fait échouer ici.
    toml::from_str::<Config>(&new_text)
        .with_context(|| format!("Réglage refusé pour {}", path.display()))?;
    write_atomically(path, &new_text)
}

/// Remplace la valeur d'une clé en gardant son commentaire de fin de ligne.
fn put(doc: &mut DocumentMut, key: &str, value: Value) {
    match doc.get_mut(key).and_then(Item::as_value_mut) {
        Some(slot) => {
            let decor = slot.decor().clone();
            *slot = value;
            *slot.decor_mut() = decor;
        }
        None => {
            doc.insert(key, Item::Value(value));
        }
    }
}

/// Renomme `config.toml` en `config.toml.ancien` (en remplaçant un ancien) :
/// RiotDroid repart des valeurs d'origine. Sans fichier, rien à faire.
pub fn reset(path: &Path) -> anyhow::Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let old = path.with_extension("toml.ancien");
    match std::fs::remove_file(&old) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => {
            return Err(e).with_context(|| format!("Impossible de remplacer {}", old.display()))
        }
    }
    std::fs::rename(path, &old)
        .with_context(|| format!("Impossible de renommer {}", path.display()))
}

/// La saisie de « Avancé », en texte : rien n'est écrit avant « Enregistrer ».
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Advanced {
    pub sdk_dir: String,
    pub boot_timeout: String,
    pub console_port: String,
    pub grpc_port: String,
    pub avd_name: String,
    pub package: String,
}

/// Un champ de « Avancé ».
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Field {
    SdkDir,
    BootTimeout,
    ConsolePort,
    GrpcPort,
    AvdName,
    Package,
}

impl Advanced {
    pub fn from_config(cfg: &Config) -> Advanced {
        Advanced {
            sdk_dir: cfg.sdk_dir.display().to_string(),
            boot_timeout: cfg.boot_timeout_secs.to_string(),
            console_port: cfg.console_port.to_string(),
            grpc_port: cfg.grpc_port.to_string(),
            avd_name: cfg.avd_name.clone(),
            package: cfg.package.clone(),
        }
    }

    /// Le texte saisi dans un champ, pour que la fenêtre l'édite champ par champ.
    pub fn text_mut(&mut self, field: Field) -> &mut String {
        match field {
            Field::SdkDir => &mut self.sdk_dir,
            Field::BootTimeout => &mut self.boot_timeout,
            Field::ConsolePort => &mut self.console_port,
            Field::GrpcPort => &mut self.grpc_port,
            Field::AvdName => &mut self.avd_name,
            Field::Package => &mut self.package,
        }
    }

    fn text(&self, field: Field) -> &str {
        match field {
            Field::SdkDir => self.sdk_dir.trim(),
            Field::BootTimeout => self.boot_timeout.trim(),
            Field::ConsolePort => self.console_port.trim(),
            Field::GrpcPort => self.grpc_port.trim(),
            Field::AvdName => self.avd_name.trim(),
            Field::Package => self.package.trim(),
        }
    }

    /// Le message d'erreur du champ, ou `None` s'il est bon.
    pub fn error(&self, field: Field) -> Option<&'static str> {
        let text = self.text(field);
        match field {
            Field::SdkDir => {
                (!is_full_path(text)).then_some(r"Indique un dossier complet, comme C:\Android.")
            }
            Field::BootTimeout => text
                .parse::<u64>()
                .ok()
                .filter(|s| (30..=1800).contains(s))
                .is_none()
                .then_some("De 30 à 1800 secondes."),
            Field::ConsolePort => text
                .parse::<u16>()
                .ok()
                .filter(|p| (5554..=5682).contains(p) && p % 2 == 0)
                .is_none()
                .then_some("Un nombre pair de 5554 à 5682."),
            Field::GrpcPort => {
                let console = self.text(Field::ConsolePort).parse::<u32>().ok();
                let grpc = text
                    .parse::<u32>()
                    .ok()
                    .filter(|p| (1024..=65535).contains(p));
                let clash = console.is_some_and(|c| grpc.is_some_and(|p| p == c || p == c + 1));
                (grpc.is_none() || clash)
                    .then_some("De 1024 à 65535, différent du port de l'émulateur et du suivant.")
            }
            Field::AvdName => (text.is_empty()
                || !text
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')))
            .then_some("Lettres sans accent, chiffres, « . », « _ » et « - »."),
            Field::Package => (text.is_empty()
                || !text
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_')))
            .then_some("Lettres sans accent, chiffres, « . » et « _ »."),
        }
    }

    /// Les seuls réglages qui diffèrent de `cfg` ; `None` si un champ est faux.
    pub fn changes(&self, cfg: &Config) -> Option<Vec<Change>> {
        const FIELDS: [Field; 6] = [
            Field::SdkDir,
            Field::BootTimeout,
            Field::ConsolePort,
            Field::GrpcPort,
            Field::AvdName,
            Field::Package,
        ];
        if FIELDS.iter().any(|f| self.error(*f).is_some()) {
            return None;
        }
        let mut out = Vec::new();
        let sdk = PathBuf::from(self.text(Field::SdkDir));
        if sdk != cfg.sdk_dir {
            out.push(Change::SdkDir(sdk));
        }
        let boot: u64 = self.text(Field::BootTimeout).parse().ok()?;
        if boot != cfg.boot_timeout_secs {
            out.push(Change::BootTimeout(boot));
        }
        let console: u16 = self.text(Field::ConsolePort).parse().ok()?;
        if console != cfg.console_port {
            out.push(Change::ConsolePort(console));
        }
        let grpc: u16 = self.text(Field::GrpcPort).parse().ok()?;
        if grpc != cfg.grpc_port {
            out.push(Change::GrpcPort(grpc));
        }
        let avd = self.text(Field::AvdName);
        if avd != cfg.avd_name {
            out.push(Change::AvdName(avd.to_string()));
        }
        let package = self.text(Field::Package);
        if package != cfg.package {
            out.push(Change::Package(package.to_string()));
        }
        Some(out)
    }
}

/// Vrai pour `C:\…`, `C:/…`, `\\serveur…` ou `/…` : un chemin complet.
fn is_full_path(text: &str) -> bool {
    let b = text.as_bytes();
    let drive =
        b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/');
    drive || text.starts_with("\\\\") || text.starts_with('/')
}
