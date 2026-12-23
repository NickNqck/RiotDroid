//! Couleurs et police communes à la fenêtre des comptes et à l'écran de
//! chargement. Couleurs : 0x00RRGGBB.

/// Le fond des fenêtres.
pub const BACKGROUND: u32 = 0x0014_1415;
/// Une ligne ou un encadré posé sur le fond.
pub const CARD: u32 = 0x0019_191B;
/// Un bouton ou un champ posé sur un encadré.
pub const RAISED: u32 = 0x0023_2325;
pub const TEXT: u32 = 0x00ED_EDED;
pub const SECONDARY: u32 = 0x00A1_A1A6;
/// Le vert ne dit que deux choses : « ouvert » et « ça avance ».
pub const GREEN: u32 = 0x0000_C853;
pub const RED: u32 = 0x00E5_484D;

/// IBM Plex Sans (licence dans `assets/polices/OFL.txt`).
pub const REGULAR: &[u8] = include_bytes!("../assets/polices/IBMPlexSans-Regular.ttf");
pub const MEDIUM: &[u8] = include_bytes!("../assets/polices/IBMPlexSans-Medium.ttf");
