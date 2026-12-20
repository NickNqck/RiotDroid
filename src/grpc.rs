//! Client gRPC de l'émulateur Android : flux de l'écran, toucher et clavier.

use anyhow::{anyhow, bail, Context};
use tokio_stream::{Stream, StreamExt};
use tonic::transport::Channel;

/// Code généré par `tonic-build` à partir de `proto/emulator_controller.proto`.
pub mod proto {
    #![allow(clippy::all)]
    tonic::include_proto!("android.emulation.control");
}

use proto::emulator_controller_client::EmulatorControllerClient;
use proto::image_format::ImgFormat;
use proto::keyboard_event::KeyEventType;
use proto::{ImageFormat, KeyboardEvent, Touch, TouchEvent};

/// Une image de l'écran Android, en RGBA 8 bits par canal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Construit un `Frame` en vérifiant que `bytes.len() == width * height * 4`.
pub fn frame_from_parts(width: u32, height: u32, bytes: Vec<u8>) -> anyhow::Result<Frame> {
    let expected = u128::from(width) * u128::from(height) * 4;
    if width == 0 || height == 0 || bytes.len() as u128 != expected {
        bail!(
            "image d'écran invalide : {width}x{height} attend {expected} octets, {} reçus",
            bytes.len()
        );
    }
    Ok(Frame {
        width,
        height,
        rgba: bytes,
    })
}

/// Taille maximale d'un message gRPC reçu : une image native RGBA dépasse la limite de 4 Mo de
/// tonic (1080×2400×4 ≈ 10 Mo) ; 64 Mo laissent de la marge jusqu'aux écrans 1440×3200.
pub const MAX_FRAME_BYTES: usize = 64 << 20;

const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// Connexion à l'API gRPC de l'émulateur.
#[derive(Clone)]
pub struct Emu {
    client: EmulatorControllerClient<Channel>,
}

impl Emu {
    /// Se connecte (sans TLS) à `http://127.0.0.1:<port>`.
    pub async fn connect(port: u16) -> anyhow::Result<Emu> {
        let connecting = EmulatorControllerClient::connect(format!("http://127.0.0.1:{port}"));
        let client = tokio::time::timeout(CONNECT_TIMEOUT, connecting)
            .await
            .map_err(|_| anyhow!("Pas de réponse de l'émulateur sur le port {port}"))?
            .with_context(|| format!("connexion gRPC à l'émulateur impossible sur le port {port}"))?
            .max_decoding_message_size(MAX_FRAME_BYTES);
        Ok(Emu { client })
    }

    /// Flux des images de l'écran en RGBA ; largeur au plus `max_width`, la hauteur suit les proportions.
    pub async fn frames(
        &mut self,
        max_width: u32,
    ) -> anyhow::Result<impl Stream<Item = anyhow::Result<Frame>> + use<>> {
        let format = ImageFormat {
            format: ImgFormat::Rgba8888 as i32,
            width: max_width,
            height: 0,
            ..Default::default()
        };
        let stream = self
            .client
            .stream_screenshot(format)
            .await
            .context("ouverture du flux de l'écran refusée par l'émulateur")?
            .into_inner();
        Ok(stream.map(|item| {
            let image = item.map_err(|e| anyhow!("flux de l'écran interrompu : {e}"))?;
            let (w, h) = image
                .format
                .as_ref()
                .map(|f| (f.width, f.height))
                .ok_or_else(|| anyhow!("image sans format reçue de l'émulateur"))?;
            frame_from_parts(w, h, image.image)
        }))
    }

    /// Envoie un toucher (identifiant 0) ; `pressed` false relâche le doigt.
    pub async fn touch(&mut self, x: i32, y: i32, pressed: bool) -> anyhow::Result<()> {
        let touch = Touch {
            x,
            y,
            identifier: 0,
            pressure: i32::from(pressed),
            ..Default::default()
        };
        self.client
            .send_touch(TouchEvent {
                touches: vec![touch],
                display: 0,
            })
            .await
            .context("envoi du toucher refusé par l'émulateur")?;
        Ok(())
    }

    /// Saisit du texte dans l'émulateur.
    pub async fn text(&mut self, s: &str) -> anyhow::Result<()> {
        self.send_key(KeyboardEvent {
            text: s.to_string(),
            ..Default::default()
        })
        .await
    }

    /// Appuie sur une touche nommée (noms W3C : "Enter", "Backspace", "GoBack"...).
    pub async fn key(&mut self, key: &str) -> anyhow::Result<()> {
        self.send_key(KeyboardEvent {
            event_type: KeyEventType::Keypress as i32,
            key: key.to_string(),
            ..Default::default()
        })
        .await
    }

    async fn send_key(&mut self, event: KeyboardEvent) -> anyhow::Result<()> {
        self.client
            .send_key(event)
            .await
            .context("envoi de la touche refusé par l'émulateur")?;
        Ok(())
    }
}

/// Convertit du RGBA (octets R,G,B,A) en pixels `0x00RRGGBB` pour softbuffer.
/// Ne convertit que `min(rgba.len() / 4, out.len())` pixels ; le reste de `out` est intact.
pub fn rgba_to_softbuffer(rgba: &[u8], out: &mut [u32]) {
    for (px, o) in rgba.chunks_exact(4).zip(out.iter_mut()) {
        *o = (u32::from(px[0]) << 16) | (u32::from(px[1]) << 8) | u32::from(px[2]);
    }
}

/// Retourne l'image verticalement (ordre des lignes inversé), en place.
pub fn flip_rows(frame: &mut Frame) {
    let stride = frame.width as usize * 4;
    if stride == 0 {
        return;
    }
    let rows = frame.rgba.len() / stride;
    for i in 0..rows / 2 {
        let (top, bottom) = frame.rgba.split_at_mut((rows - 1 - i) * stride);
        top[i * stride..(i + 1) * stride].swap_with_slice(&mut bottom[..stride]);
    }
}
