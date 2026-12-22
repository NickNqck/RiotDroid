//! Appels à Windows de la fenêtre des comptes : premier plan, boîte de message
//! et navigateur. Sans effet ailleurs, sauf `open_url` qui y échoue.

#[cfg(windows)]
mod sys {
    use std::ffi::c_void;

    #[link(name = "user32")]
    extern "system" {
        pub fn FindWindowW(class: *const u16, title: *const u16) -> *mut c_void;
        pub fn ShowWindow(window: *mut c_void, command: i32) -> i32;
        pub fn SetForegroundWindow(window: *mut c_void) -> i32;
        pub fn AllowSetForegroundWindow(process: u32) -> i32;
        pub fn MessageBoxW(
            owner: *mut c_void,
            text: *const u16,
            caption: *const u16,
            kind: u32,
        ) -> i32;
    }

    #[link(name = "shell32")]
    extern "system" {
        pub fn ShellExecuteW(
            owner: *mut c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show: i32,
        ) -> *mut c_void;
    }

    pub const SW_SHOWNORMAL: i32 = 1;
    pub const SW_RESTORE: i32 = 9;
    pub const ASFW_ANY: u32 = u32::MAX;
    pub const MB_ICONERROR: u32 = 0x0000_0010;
    pub const MB_SETFOREGROUND: u32 = 0x0001_0000;

    pub fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }
}

/// Ramène au premier plan la fenêtre qui porte ce titre, même réduite ; faux si
/// elle n'existe pas ou si Windows refuse.
#[cfg(windows)]
pub fn focus_window(title: &str) -> bool {
    let title = sys::wide(title);
    // SÛRETÉ : `title` est terminé par un zéro et vit pendant tout l'appel. Une
    // fenêtre fermée entre-temps fait seulement échouer les deux derniers.
    unsafe {
        let window = sys::FindWindowW(std::ptr::null(), title.as_ptr());
        if window.is_null() {
            return false;
        }
        sys::ShowWindow(window, sys::SW_RESTORE);
        sys::SetForegroundWindow(window) != 0
    }
}

#[cfg(not(windows))]
pub fn focus_window(_title: &str) -> bool {
    false
}

/// Laisse un autre programme passer au premier plan : Windows ne le permet qu'à
/// celui que l'utilisateur vient de toucher, donc à la fenêtre des comptes.
#[cfg(windows)]
pub fn allow_foreground() {
    // SÛRETÉ : aucun pointeur. Un refus laisse seulement la fenêtre derrière.
    unsafe {
        sys::AllowSetForegroundWindow(sys::ASFW_ANY);
    }
}

#[cfg(not(windows))]
pub fn allow_foreground() {}

/// Affiche une erreur dans une boîte de message et attend « OK ».
#[cfg(windows)]
pub fn error_box(text: &str) {
    let text = sys::wide(text);
    let caption = sys::wide("RiotDroid");
    // SÛRETÉ : les deux textes sont terminés par un zéro et vivent pendant tout
    // l'appel ; la boîte n'a pas de fenêtre propriétaire.
    unsafe {
        sys::MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            caption.as_ptr(),
            sys::MB_ICONERROR | sys::MB_SETFOREGROUND,
        );
    }
}

#[cfg(not(windows))]
pub fn error_box(_text: &str) {}

/// Ouvre `url` dans le navigateur par défaut.
#[cfg(windows)]
pub fn open_url(url: &str) -> anyhow::Result<()> {
    let operation = sys::wide("open");
    let file = sys::wide(url);
    // SÛRETÉ : les deux textes sont terminés par un zéro et vivent pendant tout
    // l'appel ; les autres pointeurs peuvent être nuls.
    let result = unsafe {
        sys::ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            sys::SW_SHOWNORMAL,
        )
    };
    // Pas un vrai pointeur : jusqu'à 32, c'est un code d'erreur.
    if result as usize <= 32 {
        anyhow::bail!(
            "Windows n'a pas pu ouvrir {url} (code {}).",
            result as usize
        );
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn open_url(url: &str) -> anyhow::Result<()> {
    anyhow::bail!("Impossible d'ouvrir {url} hors de Windows.")
}
