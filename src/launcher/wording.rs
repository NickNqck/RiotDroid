//! Les messages de la fenêtre : une commande citée devient le nom du bouton
//! qui la lance. Les messages du terminal ne passent jamais ici.

/// Les commandes de la fenêtre : (suite après « riotdroid », nom du bouton,
/// vrai si le bouton est dans « Réglages »).
const COMMANDS: &[(&str, &str, bool)] = &[
    ("setup", "Réparer Android", true),
    ("doctor", "Vérifier l'ordinateur", true),
    ("camera installer", "Installer la caméra", true),
    ("camera desinstaller", "Retirer la caméra", true),
    ("stop", "Éteindre Android", true),
    ("maj", "Chercher une mise à jour", true),
    ("install <fichier>", "Installer Riot Mobile…", false),
];

/// Traduit un message pour la fenêtre. Un texte qui est une seule commande
/// devient le nom du bouton ; une commande citée dans une phrase devient
/// « nom du bouton », avec l'endroit où le trouver.
pub fn for_window(text: &str) -> String {
    let trimmed = text.trim();
    for &(command, label, _) in COMMANDS {
        if trimmed == format!("riotdroid {command}") {
            return label.to_string();
        }
    }
    let mut out = replace_supprimer(text);
    for &(command, label, settings) in COMMANDS {
        let quoted = if settings {
            format!("« {label} » dans Réglages")
        } else {
            format!("« {label} »")
        };
        for wrapped in [
            format!("`riotdroid {command}`"),
            format!("« riotdroid {command} »"),
        ] {
            out = out.replace(&wrapped, &quoted);
        }
    }
    out.replace(
        "`sdk_dir` dans config.toml",
        "« Dossier d'Android » dans Réglages, « Avancé »",
    )
    .replace("dans config.toml", "dans Réglages, « Avancé »")
}

/// `riotdroid compte supprimer "NOM"`, avec ses guillemets de code éventuels.
fn replace_supprimer(text: &str) -> String {
    const START: &str = "riotdroid compte supprimer \"";
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(START) {
        let name_from = at + START.len();
        let Some(name_len) = rest[name_from..].find('"') else {
            break;
        };
        let name = &rest[name_from..name_from + name_len];
        let mut begin = at;
        let mut end = name_from + name_len + 1;
        if rest[..at].ends_with('`') && rest[end..].starts_with('`') {
            begin -= 1;
            end += 1;
        }
        out.push_str(&rest[..begin]);
        out.push_str(&format!("« Supprimer » (menu « … » de « {name} »)"));
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}
