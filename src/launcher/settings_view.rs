//! L'écran « Réglages » et le rapport de « Vérifier l'ordinateur » : dessin
//! seulement. Chaque clic envoie un événement ; le modèle décide.

use super::model::{Event, Model, Request, Search};
use super::view::{card, error_frame, gated, quiet_button, title, GROUP, RED, SECONDARY};
use crate::avd::{core_choices, cores_for, memory_choices, AUTO_MEMORY};
use crate::camera_install::InstallState;
use crate::config_edit::{Change, Field};
use egui::{
    Button, CollapsingHeader, ComboBox, Id, Layout, RichText, ScrollArea, Slider, TextEdit, Ui,
};

/// Les choix d'affichage connus ; une autre valeur du fichier s'ajoute à la liste.
const GPUS: [(&str, &str); 2] = [
    ("host", "Carte graphique (rapide)"),
    (
        "swiftshader_indirect",
        "Sans carte graphique (secours, lent)",
    ),
];

/// La zone filmée, comme elle est écrite dans `config.toml`.
const ZONE_STEP: f64 = 50.0;

/// « Réglages » : un titre fixe, le corps qui défile, et « Retour ».
pub(super) fn settings(ui: &mut Ui, model: &Model, events: &mut Vec<Event>) {
    ui.horizontal(|ui| {
        ui.heading("Réglages");
        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Retour").clicked() {
                events.push(Event::Cancel);
            }
        });
    });
    ScrollArea::vertical()
        .id_salt("reglages")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Les cases d'une section forment un bloc ; `section` les sépare.
            ui.spacing_mut().item_spacing.y = 4.0;
            body(ui, model, events);
        });
}

fn body(ui: &mut Ui, model: &Model, events: &mut Vec<Event>) {
    display(ui, model, events);
    match &model.facts.config {
        Ok(cfg) => {
            for key in &cfg.unknown_keys {
                ui.colored_label(RED, crate::config::unknown_key_text(key));
            }
            camera(ui, model, cfg, events);
            android(ui, model, cfg, events);
            riotdroid(ui, model, cfg, events);
            advanced(ui, model, events);
            restart_now(ui, model, events);
        }
        Err(error) => broken_config(ui, model, error, events),
    }
}

fn section(ui: &mut Ui, name: &str) {
    ui.add_space(GROUP);
    ui.label(title(name, 16.0));
}

fn display(ui: &mut Ui, model: &Model, events: &mut Vec<Event>) {
    section(ui, "Affichage");
    let mut animations = model.settings.animations;
    if ui.checkbox(&mut animations, "Animations").changed() {
        events.push(Event::Animations(animations));
    }
    let mut preload = model.settings.preload;
    if ui
        .checkbox(&mut preload, "Préparer Android à l'avance")
        .changed()
    {
        events.push(Event::Preload(preload));
    }
}

fn camera(ui: &mut Ui, model: &Model, cfg: &crate::config::Config, events: &mut Vec<Event>) {
    section(ui, "Caméra");
    let mut on = cfg.camera;
    if ui.checkbox(&mut on, "Utiliser la caméra").changed() {
        events.push(Event::Change(Change::Camera(on)));
    }
    zone(ui, cfg.camera_zone, events);
    match model.facts.camera {
        Some(InstallState::Missing) => {
            ui.horizontal_wrapped(|ui| {
                ui.label("La caméra n'est pas installée");
                if gated(
                    ui,
                    model,
                    &Request::Camera,
                    Button::new("Installer la caméra"),
                )
                .clicked()
                {
                    events.push(Event::Camera);
                }
            });
        }
        Some(InstallState::Outdated) => {
            ui.horizontal_wrapped(|ui| {
                ui.label("La caméra a changé");
                if gated(
                    ui,
                    model,
                    &Request::Camera,
                    Button::new("Mettre à jour la caméra"),
                )
                .clicked()
                {
                    events.push(Event::Camera);
                }
            });
        }
        Some(InstallState::Ready) => {
            ui.horizontal_wrapped(|ui| {
                ui.label("La caméra est installée");
                let remove = Button::new("Retirer la caméra");
                if gated(ui, model, &Request::CameraRemove, remove).clicked() {
                    events.push(Event::CameraRemove);
                }
            });
        }
        None => {}
    }
}

/// Le curseur n'écrit qu'au relâchement (ou à chaque pas du clavier).
fn zone(ui: &mut Ui, saved: u32, events: &mut Vec<Event>) {
    let id = Id::unique("zone-filmee");
    let mut value = ui.data(|data| data.get_temp::<u32>(id)).unwrap_or(saved);
    ui.horizontal(|ui| {
        let label = ui.label("Zone filmée");
        let slider = Slider::new(&mut value, 200..=1000)
            .step_by(ZONE_STEP)
            .suffix(" px");
        let response = ui.add(slider).labelled_by(label.id);
        if response.dragged() {
            ui.data_mut(|data| data.insert_temp(id, value));
        } else if response.drag_stopped() || (response.changed() && !response.dragged()) {
            ui.data_mut(|data| data.remove::<u32>(id));
            if value != saved {
                events.push(Event::Change(Change::CameraZone(value)));
            }
        }
    });
}

fn android(ui: &mut Ui, model: &Model, cfg: &crate::config::Config, events: &mut Vec<Event>) {
    section(ui, "Android");
    ui.label(RichText::new("Moteur d'affichage").color(SECONDARY));
    let mut options: Vec<(String, String)> = GPUS
        .iter()
        .map(|(value, label)| (value.to_string(), label.to_string()))
        .collect();
    if !GPUS.iter().any(|(value, _)| *value == cfg.gpu) {
        options.push((cfg.gpu.clone(), format!("Valeur du fichier : {}", cfg.gpu)));
    }
    for (value, label) in options {
        if ui.radio(cfg.gpu == value, label).clicked() && cfg.gpu != value {
            events.push(Event::Change(Change::Gpu(value)));
        }
    }
    let cores = Resource {
        name: "Cœurs",
        saved: cfg.coeurs,
        automatic: cores_for(model.pc.cores) as u32,
        choices: core_choices(model.pc.cores),
        text: |n| n.to_string(),
        change: Change::Cores,
    };
    let memory = Resource {
        name: "Mémoire",
        saved: cfg.memoire,
        automatic: AUTO_MEMORY,
        choices: memory_choices(model.pc.ram_gb),
        text: |n| format!("{n} Go"),
        change: Change::Memory,
    };
    cores.show(ui, events);
    memory.show(ui, events);
    let hint = "Ce qu'Android prend, tes jeux ne l'ont plus";
    ui.label(RichText::new(hint).color(SECONDARY).small());
    let mut flip = cfg.flip_frames;
    if ui
        .checkbox(&mut flip, "Remettre l'image à l'endroit")
        .changed()
    {
        events.push(Event::Change(Change::FlipFrames(flip)));
    }
    let mut veille = cfg.veille;
    if ui
        .checkbox(&mut veille, "Mise en veille d'Android (expérimental)")
        .changed()
    {
        events.push(Event::Change(Change::Hibernate(veille)));
    }
    ui.horizontal_wrapped(|ui| {
        if gated(ui, model, &Request::Stop, Button::new("Éteindre Android")).clicked() {
            events.push(Event::Stop);
        }
        if gated(ui, model, &Request::Setup, Button::new("Réparer Android")).clicked() {
            events.push(Event::Setup);
        }
    });
}

/// Une part de l'ordinateur prêtée à Android : une liste, 0 pour l'automatique.
struct Resource {
    name: &'static str,
    saved: u32,
    /// Ce que donne l'automatique sur ce PC.
    automatic: u32,
    choices: Vec<u32>,
    text: fn(u32) -> String,
    change: fn(u32) -> Change,
}

impl Resource {
    fn label(&self, value: u32) -> String {
        match value {
            0 => format!("Automatique ({})", (self.text)(self.automatic)),
            n => (self.text)(n),
        }
    }

    fn show(self, ui: &mut Ui, events: &mut Vec<Event>) {
        let mut options = vec![0];
        options.extend(&self.choices);
        // Une valeur écrite à la main dans le fichier reste visible.
        if !options.contains(&self.saved) {
            options.push(self.saved);
        }
        ui.horizontal(|ui| {
            // Même largeur pour les deux noms : les listes sont l'une sous l'autre.
            let size = egui::vec2(64.0, ui.spacing().interact_size.y);
            let left = Layout::left_to_right(egui::Align::Center);
            let name = ui.allocate_ui_with_layout(size, left, |ui| {
                ui.set_min_width(size.x);
                ui.label(self.name)
            });
            let label = name.inner;
            let list = ComboBox::from_id_salt(self.name)
                .width(168.0)
                .selected_text(self.label(self.saved))
                .show_ui(ui, |ui| {
                    for value in options {
                        let chosen = value == self.saved;
                        if ui.selectable_label(chosen, self.label(value)).clicked() && !chosen {
                            events.push(Event::Change((self.change)(value)));
                        }
                    }
                });
            list.response.labelled_by(label.id);
        });
    }
}

fn riotdroid(ui: &mut Ui, model: &Model, cfg: &crate::config::Config, events: &mut Vec<Event>) {
    section(ui, "RiotDroid");
    if model.installed {
        let mut updates = cfg.maj;
        if ui
            .checkbox(&mut updates, "Chercher les mises à jour au démarrage")
            .changed()
        {
            events.push(Event::Change(Change::Updates(updates)));
        }
        ui.horizontal_wrapped(|ui| {
            let busy = model.search == Search::Running;
            if ui
                .add_enabled(!busy, Button::new("Chercher une mise à jour"))
                .clicked()
            {
                events.push(Event::SearchUpdate);
            }
            match &model.search {
                Search::Idle => {}
                Search::Running => {
                    ui.label(RichText::new("Recherche…").color(SECONDARY));
                }
                Search::UpToDate => {
                    ui.label(RichText::new("RiotDroid est à jour").color(SECONDARY));
                }
                Search::Failed(text) => {
                    ui.colored_label(RED, text);
                }
            }
        });
    }
    ui.horizontal_wrapped(|ui| {
        if gated(
            ui,
            model,
            &Request::Doctor,
            Button::new("Vérifier l'ordinateur"),
        )
        .clicked()
        {
            events.push(Event::Doctor);
        }
        let shortcut = Request::Shortcut(None);
        if gated(
            ui,
            model,
            &shortcut,
            Button::new("Recréer le raccourci du bureau"),
        )
        .clicked()
        {
            events.push(Event::Shortcut(None));
        }
    });
    if model.installed {
        let uninstall = Button::new("Désinstaller RiotDroid…");
        if gated(ui, model, &Request::Uninstall, uninstall).clicked() {
            events.push(Event::Uninstall);
        }
    }
}

/// Ce qui attend Android : la phrase des changements et « Redémarrer Android maintenant ».
fn restart_now(ui: &mut Ui, model: &Model, events: &mut Vec<Event>) {
    if let Some(note) = model.change_note() {
        ui.label(RichText::new(note).color(SECONDARY));
    }
    if model.can_restart_now() {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Redémarrer Android maintenant").clicked() {
                events.push(Event::RestartNow);
            }
        });
    }
}

fn advanced(ui: &mut Ui, model: &Model, events: &mut Vec<Event>) {
    ui.add_space(GROUP);
    CollapsingHeader::new("Avancé")
        .id_salt("avance")
        .default_open(false)
        .show(ui, |ui| {
            let blocked = model.advanced_blocked();
            if let Some(reason) = blocked {
                ui.colored_label(SECONDARY, reason);
            }
            ui.label(
                RichText::new(
                    "Changer le dossier ou l'appareil fait chercher Android de nouveau, \
                     donc les comptes, ailleurs.",
                )
                .color(SECONDARY),
            );
            let mut adv = model.advanced.clone();
            let mut edited = false;
            let rows = [
                (Field::SdkDir, "Dossier d'Android"),
                (
                    Field::BootTimeout,
                    "Attente maximale du démarrage (secondes)",
                ),
                (Field::ConsolePort, "Port de l'émulateur"),
                (Field::GrpcPort, "Port de l'image (gRPC)"),
                (Field::AvdName, "Nom de l'appareil Android"),
                (Field::Package, "Nom de l'application"),
            ];
            let mut valid = true;
            for (field, label) in rows {
                let name = ui.label(label);
                ui.add_enabled_ui(blocked.is_none(), |ui| {
                    let input = ui
                        .add(
                            TextEdit::singleline(adv.text_mut(field))
                                .margin(egui::Margin::symmetric(12, 6))
                                .desired_width(f32::INFINITY),
                        )
                        .labelled_by(name.id);
                    edited |= input.changed();
                });
                if field == Field::SdkDir {
                    ui.add_enabled_ui(blocked.is_none(), |ui| {
                        if ui.button("Choisir…").clicked() {
                            events.push(Event::PickFolder);
                        }
                    });
                }
                // L'erreur suit la saisie en cours, pas la dernière enregistrée,
                // et se dessine juste sous son champ.
                if let Some(error) = adv.error(field) {
                    valid = false;
                    ui.colored_label(RED, error);
                }
            }
            if edited {
                events.push(Event::AdvancedEdited(adv));
            }
            ui.horizontal_wrapped(|ui| {
                let save = Button::new("Enregistrer");
                if ui.add_enabled(valid && blocked.is_none(), save).clicked() {
                    events.push(Event::SaveAdvanced);
                }
            });
            reset(ui, model, events);
        });
}

/// « Remettre les réglages d'origine », avec sa confirmation.
fn reset(ui: &mut Ui, model: &Model, events: &mut Vec<Event>) {
    if model.resetting {
        ui.label("Ton fichier actuel sera gardé à côté, sous un autre nom.");
        ui.horizontal_wrapped(|ui| {
            let confirm = Button::new("Confirmer");
            if ui
                .add_enabled(model.advanced_blocked().is_none(), confirm)
                .clicked()
            {
                events.push(Event::ConfirmReset);
            }
            if ui.button("Annuler").clicked() {
                events.push(Event::CancelReset);
            }
        });
    } else if ui
        .add_enabled(
            model.advanced_blocked().is_none(),
            quiet_button("Remettre les réglages d'origine"),
        )
        .clicked()
    {
        events.push(Event::StartReset);
    }
}

/// `config.toml` ne se lit plus : seule la remise à zéro est proposée.
fn broken_config(ui: &mut Ui, model: &Model, error: &str, events: &mut Vec<Event>) {
    error_frame(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.colored_label(RED, format!("Configuration invalide : {error}"));
    });
    reset(ui, model, events);
}

/// Le rapport de « Vérifier l'ordinateur », à la place de la liste.
pub(super) fn report(ui: &mut Ui, text: &str, events: &mut Vec<Event>) {
    ui.horizontal(|ui| {
        ui.heading("Vérifier l'ordinateur");
        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Retour").clicked() {
                events.push(Event::Cancel);
            }
        });
    });
    ScrollArea::vertical()
        .id_salt("rapport")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            card(ui).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(text);
            });
        });
}
