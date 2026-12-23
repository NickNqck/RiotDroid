//! Dessine le modèle de la fenêtre des comptes et rend ce que l'utilisateur y
//! fait. Aucune décision ici : ce qui est actif vient du modèle.

use egui::{
    Align, Button, CentralPanel, Color32, Context, CornerRadius, Event as Input, FontDefinitions,
    FontFamily, Frame, Id, Key, Label, Layout, Margin, Panel, Popup, Response, RichText, Role,
    ScrollArea, Sense, Stroke, TextEdit, Theme, Ui, UiBuilder, Visuals, WidgetInfo,
};

use crate::camera_install::InstallState;
use crate::launcher::model::{Event, Model, Request, RowStatus, Screen};
use crate::launcher::settings_view;

pub const TITLE: &str = "RiotDroid — Comptes";
pub const SIZE: [f32; 2] = [420.0, 560.0];
pub const MIN_SIZE: [f32; 2] = [360.0, 420.0];

pub(super) const BACKGROUND: Color32 = Color32::from_rgb(0x15, 0x18, 0x1C);
const CARD: Color32 = Color32::from_rgb(0x1E, 0x23, 0x28);
const TEXT: Color32 = Color32::from_rgb(0xE8, 0xEA, 0xED);
pub(super) const SECONDARY: Color32 = Color32::from_rgb(0x9A, 0xA3, 0xAD);
pub(super) const GREEN: Color32 = Color32::from_rgb(0x00, 0xC8, 0x53);
pub(super) const RED: Color32 = Color32::from_rgb(0xE5, 0x48, 0x4D);

const INSTALL: &str = "Installer Riot Mobile…";
const WHERE: &str = "Où le trouver ?";
const HELP_STEPS: [&str; 4] = [
    "Riot Mobile n'est pas fourni avec RiotDroid. On le trouve par exemple sur APKMirror.",
    "1. Ouvre la page et choisis la version la plus récente.",
    "2. Télécharge le fichier « APK » ou « BUNDLE ».",
    "3. Reviens ici et clique sur « Installer Riot Mobile… ».",
];
const HELP_WARNING: &str =
    "Riot Mobile appartient à Riot Games et APKMirror est un site indépendant. RiotDroid n'est \
     lié ni à l'un ni à l'autre, ne vérifie pas ce fichier et n'est pas responsable de ce qu'il \
     contient ni de ses conséquences.";
/// Hauteur laissée à la liste quand le reste prend presque toute la fenêtre.
const MIN_LIST: f32 = 48.0;
/// Au-delà, le texte d'une erreur défile dans son encadré.
const MAX_ERROR: f32 = 48.0;
/// Pendant une saisie, l'encadré n'en garde qu'une ligne : la place va à l'écran
/// ouvert.
const MAX_ERROR_WHILE_EDITING: f32 = 18.0;

/// Le style de la fenêtre : toujours sombre.
pub fn style(ctx: &Context) {
    let mut visuals = Visuals::dark();
    visuals.panel_fill = BACKGROUND;
    visuals.window_fill = CARD;
    visuals.extreme_bg_color = BACKGROUND;
    visuals.weak_text_color = Some(SECONDARY);
    visuals.error_fg_color = RED;
    visuals.selection.stroke.color = GREEN;
    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.fg_stroke.color = TEXT;
    }
    // « → » manque à la police des textes, pas à l'autre police d'egui.
    let mut fonts = FontDefinitions::default();
    if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
        family.push("Hack".to_string());
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.visuals = visuals.clone();
        // Un texte sélectionnable prendrait le double-clic de sa ligne.
        style.interaction.selectable_labels = false;
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    });
}

/// Dessine la fenêtre et rend ce que l'utilisateur vient d'y faire.
pub fn show(ui: &mut Ui, model: &Model) -> Vec<Event> {
    let mut events = Vec::new();
    if matches!(model.screen, Screen::List | Screen::Help) {
        ui.data_mut(|data| data.remove::<String>(focus_id()));
    }
    if model.screen != Screen::List && !Popup::is_any_open(ui.ctx()) && ui.input(escape_pressed) {
        events.push(Event::Cancel);
    }

    let banner = model.update.as_ref().filter(|update| !update.quiet);
    let busy = model.busy_text();
    if banner.is_some() || busy.is_some() || model.notice.is_some() {
        Panel::top("haut")
            .frame(panel_frame())
            .show_separator_line(false)
            .show(ui, |ui| {
                if let Some(update) = banner {
                    update_banner(ui, model, &update.version.to_string(), &mut events);
                }
                if let Some(text) = busy {
                    ui.label(text);
                }
                notice_box(ui, model, &mut events);
            });
    }
    Panel::bottom("bas")
        .frame(panel_frame())
        .show_separator_line(false)
        .show(ui, |ui| {
            camera_line(ui, model, &mut events);
            if let Some(text) = model.android_text() {
                ui.label(RichText::new(text).color(SECONDARY));
            }
            footer(ui, model, &mut events);
        });
    CentralPanel::default()
        .frame(panel_frame())
        .show(ui, |ui| match &model.screen {
            Screen::Settings => settings_view::settings(ui, model, &mut events),
            Screen::Report(text) => settings_view::report(ui, text, &mut events),
            _ => match &model.facts.accounts {
                _ if model.screen == Screen::Help => help(ui, model, &mut events),
                Err(error) => {
                    ScrollArea::vertical().show(ui, |ui| {
                        error_frame().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.colored_label(RED, error);
                        });
                    });
                }
                Ok(_) if model.facts.needs_setup => setup(ui, model, &mut events),
                Ok(_) => accounts(ui, model, &mut events),
            },
        });
    events
}

fn escape_pressed(input: &egui::InputState) -> bool {
    input.events.iter().any(|event| {
        matches!(
            event,
            Input::Key {
                key: Key::Escape,
                pressed: true,
                ..
            }
        )
    })
}

fn panel_frame() -> Frame {
    Frame::new()
        .fill(BACKGROUND)
        .inner_margin(Margin::symmetric(12, 6))
}

pub(super) fn card() -> Frame {
    Frame::new()
        .fill(CARD)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(10))
}

pub(super) fn error_frame() -> Frame {
    card().stroke(Stroke::new(1.0, RED))
}

pub(super) fn primary(text: &str) -> Button<'_> {
    Button::new(RichText::new(text).color(BACKGROUND)).fill(GREEN)
}

/// Un bouton de texte seul, pour le bas de la fenêtre.
pub(super) fn quiet_button(text: &str) -> Button<'_> {
    Button::new(RichText::new(text).color(SECONDARY)).frame(false)
}

/// Un bouton actif seulement si le modèle permet la demande ; sinon
/// l'infobulle dit pourquoi.
pub(super) fn gated(ui: &mut Ui, model: &Model, request: &Request, button: Button<'_>) -> Response {
    let reason = model.blocked(request);
    let response = ui.add_enabled(reason.is_none(), button);
    match reason {
        Some(reason) => response.on_disabled_hover_text(reason),
        None => response,
    }
}

/// Le bouton qui confirme la saisie de l'écran ouvert.
pub(super) fn confirm(ui: &mut Ui, model: &Model, request: &Request, button: Button<'_>) -> bool {
    let reason = model.blocked(request);
    let response = ui.add_enabled(reason.is_none() && model.can_confirm(), button);
    match reason {
        Some(reason) => response.on_disabled_hover_text(reason),
        None => response,
    }
    .clicked()
}

/// Le nom qu'un lecteur d'écran (et les tests) donne à un bouton.
pub(super) fn name_button(response: &Response, name: String) {
    let enabled = response.enabled();
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &name));
}

fn focus_id() -> Id {
    Id::unique("champ-ouvert")
}

/// Vrai la première fois qu'un écran est dessiné : son champ prend le focus.
pub(super) fn just_opened(ui: &Ui, screen: String) -> bool {
    let opened = ui.data(|data| data.get_temp::<String>(focus_id())) != Some(screen.clone());
    if opened {
        ui.data_mut(|data| data.insert_temp(focus_id(), screen));
    }
    opened
}

/// Le champ d'un écran : rend sa réponse et vrai si Entrée vient d'y être tapée.
pub(super) fn field(ui: &mut Ui, model: &Model, text: &mut String, label: Id) -> (Response, bool) {
    let response = ui
        .add(
            TextEdit::singleline(text)
                .id_salt("champ")
                .desired_width(f32::INFINITY),
        )
        .labelled_by(label);
    let enter = response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
    // Une saisie refusée se corrige sans recliquer dans le champ.
    if enter && !model.can_confirm() {
        response.request_focus();
    }
    (response, enter)
}

fn update_banner(ui: &mut Ui, model: &Model, version: &str, events: &mut Vec<Event>) {
    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(format!("RiotDroid {version} est disponible."));
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Plus tard").clicked() {
                    events.push(Event::Later);
                }
                if gated(ui, model, &Request::Update, primary("Mettre à jour")).clicked() {
                    events.push(Event::Update);
                }
            });
        });
    });
}

fn notice_box(ui: &mut Ui, model: &Model, events: &mut Vec<Event>) {
    let Some(notice) = &model.notice else {
        return;
    };
    let editing = !matches!(model.screen, Screen::List | Screen::Help);
    // La seule réparation qu'un encadré propose, si le bouton n'est pas déjà là.
    let repair = notice.action == Some(Request::InstallApp)
        && !missing_app_shown(model)
        && model.screen != Screen::Help;
    let height = if editing {
        MAX_ERROR_WHILE_EDITING
    } else {
        MAX_ERROR
    };
    let text = |ui: &mut Ui| {
        ScrollArea::vertical()
            .id_salt("erreur")
            .max_height(height)
            .min_scrolled_height(height)
            .auto_shrink([false, true])
            .show(ui, |ui| ui.colored_label(RED, &notice.text));
    };
    error_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        // Pendant une saisie, « OK » passe à côté du texte pour gagner sa ligne.
        if editing && !repair {
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("OK").clicked() {
                        events.push(Event::DismissNotice);
                    }
                    ui.with_layout(Layout::top_down(Align::Min), text);
                });
            });
            return;
        }
        text(ui);
        ui.horizontal(|ui| {
            if ui.button("OK").clicked() {
                events.push(Event::DismissNotice);
            }
            if repair && gated(ui, model, &Request::InstallApp, primary(INSTALL)).clicked() {
                events.push(Event::InstallApp);
            }
        });
    });
}

fn camera_line(ui: &mut Ui, model: &Model, events: &mut Vec<Event>) {
    let (text, action) = match model.facts.camera {
        Some(InstallState::Missing) => (
            "La caméra (scan du QR code) n'est pas installée.",
            "Installer",
        ),
        Some(InstallState::Outdated) => ("La caméra a changé.", "Mettre à jour"),
        Some(InstallState::Ready) | None => return,
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(text).color(SECONDARY));
        if gated(ui, model, &Request::Camera, Button::new(action)).clicked() {
            events.push(Event::Camera);
        }
    });
}

/// Vrai si l'encadré « Il manque Riot Mobile » est à l'écran.
fn missing_app_shown(model: &Model) -> bool {
    model.screen != Screen::Help && model.facts.accounts.is_ok() && model.app_missing()
}

fn footer(ui: &mut Ui, model: &Model, events: &mut Vec<Event>) {
    let current = env!("CARGO_PKG_VERSION");
    // L'encadré et l'aide ont déjà leur bouton d'installation.
    let install = model.screen != Screen::Help && !missing_app_shown(model);
    // Le fond du bouton d'installation ne doit pas prendre de place à la liste.
    ui.spacing_mut().button_padding.y = 2.5;
    // Resserré : les trois boutons et la version tiennent sur une ligne dans la
    // plus petite fenêtre, sans rien prendre à la liste.
    ui.spacing_mut().button_padding.x = 3.0;
    ui.spacing_mut().item_spacing.x = 6.0;
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            match model.update.as_ref().filter(|update| update.quiet) {
                Some(update) => {
                    let line = format!("{current} → {}", update.version);
                    if gated(ui, model, &Request::Update, quiet_button(&line)).clicked() {
                        events.push(Event::Update);
                    }
                }
                None => {
                    ui.label(RichText::new(current).color(SECONDARY));
                }
            }
            // Dans la place restante : « Où le trouver ? » passe dessous si la
            // fenêtre est étroite.
            let left = Layout::left_to_right(Align::Center).with_main_wrap(true);
            ui.with_layout(left, |ui| {
                if install {
                    if gated(ui, model, &Request::InstallApp, Button::new(INSTALL)).clicked() {
                        events.push(Event::InstallApp);
                    }
                    if ui.add(quiet_button(WHERE)).clicked() {
                        events.push(Event::ShowHelp);
                    }
                }
                if ui.add(quiet_button("Réglages")).clicked() {
                    events.push(Event::ShowSettings);
                }
            });
        });
    });
}

fn missing_app(ui: &mut Ui, model: &Model, events: &mut Vec<Event>) {
    card().stroke(Stroke::new(1.0, GREEN)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new("Il manque Riot Mobile").strong());
        ui.label("Télécharge son fichier (.apk, .xapk ou .apkm), puis installe-le ici.");
        ui.horizontal_wrapped(|ui| {
            if gated(ui, model, &Request::InstallApp, primary(INSTALL)).clicked() {
                events.push(Event::InstallApp);
            }
            if ui.button(WHERE).clicked() {
                events.push(Event::ShowHelp);
            }
        });
    });
}

/// Comment trouver le fichier de Riot Mobile, à la place de la liste.
fn help(ui: &mut Ui, model: &Model, events: &mut Vec<Event>) {
    ScrollArea::vertical()
        .id_salt("aide")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for step in HELP_STEPS {
                ui.label(step);
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("Ouvrir APKMirror").clicked() {
                    events.push(Event::OpenSite);
                }
                if gated(ui, model, &Request::InstallApp, primary(INSTALL)).clicked() {
                    events.push(Event::InstallApp);
                }
                if ui.button("Retour").clicked() {
                    events.push(Event::Cancel);
                }
            });
            ui.label(RichText::new(HELP_WARNING).color(SECONDARY));
        });
}

fn setup(ui: &mut Ui, model: &Model, events: &mut Vec<Event>) {
    ui.label(
        "Android n'est pas encore installé. RiotDroid va télécharger environ 10 Go. \
         Une fenêtre noire s'ouvrira : lis les licences de Google et réponds-y toi-même.",
    );
    if gated(ui, model, &Request::Setup, primary("Préparer Android")).clicked() {
        events.push(Event::Setup);
    }
}

/// La liste, qui défile seule, puis l'ajout d'un compte juste dessous. Si la
/// fenêtre est trop petite pour l'écran ouvert, tout ce bloc défile en plus, et
/// se place de lui-même sur cet écran.
fn accounts(ui: &mut Ui, model: &Model, events: &mut Vec<Event>) {
    ScrollArea::vertical()
        .id_salt("page")
        .auto_shrink([false, false])
        .show(ui, |ui| list_and_below(ui, model, events));
}

fn list_and_below(ui: &mut Ui, model: &Model, events: &mut Vec<Event>) {
    let Ok(registry) = &model.facts.accounts else {
        return;
    };
    let page = ui.clip_rect().height();
    if missing_app_shown(model) {
        missing_app(ui, model, events);
    }
    ui.label(RichText::new("Tes comptes").heading());

    // Les hauteurs de ce qui suit la liste et de la confirmation sont celles
    // qu'ils ont prises à l'image d'avant.
    let below_id = Id::unique("sous-la-liste");
    let below = ui.data(|data| data.get_temp::<f32>(below_id));
    let reserved = below.unwrap_or(ui.spacing().interact_size.y) + ui.spacing().item_spacing.y;
    let removing = matches!(model.screen, Screen::Removing { .. });
    // La confirmation d'une suppression doit tenir entière dans la liste.
    let min_list = match ui.data(|data| data.get_temp::<f32>(card_id())) {
        Some(card) if removing => card.max(MIN_LIST),
        _ => MIN_LIST,
    };
    let height = (ui.available_height() - reserved).max(min_list);
    let list = ScrollArea::vertical()
        .id_salt("comptes")
        .max_height(height)
        .min_scrolled_height(min_list)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if registry.accounts.is_empty() {
                ui.label("Aucun compte pour l'instant.");
            }
            for account in &registry.accounts {
                match &model.screen {
                    Screen::Removing {
                        account: removed,
                        typed,
                    } if *removed == account.name => {
                        removal(ui, model, &account.name, typed, events)
                    }
                    Screen::Renaming {
                        account: renamed,
                        new,
                    } if *renamed == account.name => {
                        renaming(ui, model, &account.name, new, events)
                    }
                    _ => row(ui, model, &account.name, events),
                }
            }
        });

    let drawn = ui.scope(|ui| match &model.screen {
        Screen::Adding(name) => adding(ui, model, name, events),
        _ => {
            let request = Request::Create(String::new());
            let button = Button::new("+ Ajouter un compte");
            if gated(ui, model, &request, button).clicked() {
                events.push(Event::StartAdding);
            }
        }
    });
    let drawn = drawn.response.rect;
    if below != Some(drawn.height()) {
        ui.data_mut(|data| data.insert_temp(below_id, drawn.height()));
        ui.ctx().request_repaint();
    }

    // On ne replace la page que si sa mise en place change : ensuite elle reste
    // là où l'utilisateur l'a mise.
    let target = match model.screen {
        Screen::List | Screen::Help | Screen::Settings | Screen::Report(_) => None,
        Screen::Adding(_) => Some(drawn),
        Screen::Removing { .. } | Screen::Renaming { .. } => Some(list.inner_rect),
    };
    if let Some(target) = target {
        if changed(ui, "page", (target.height(), page)) {
            ui.scroll_to_rect(target, None);
            ui.ctx().request_repaint();
        }
    } else {
        ui.data_mut(|data| data.remove::<(f32, f32)>(Id::unique("page")));
    }
}

fn card_id() -> Id {
    Id::unique("confirmation")
}

/// Vrai si ces mesures diffèrent de celles de l'image d'avant.
fn changed(ui: &Ui, key: &str, measures: (f32, f32)) -> bool {
    let id = Id::unique(key);
    let changed = ui.data(|data| data.get_temp::<(f32, f32)>(id)) != Some(measures);
    if changed {
        ui.data_mut(|data| data.insert_temp(id, measures));
    }
    changed
}

fn row(ui: &mut Ui, model: &Model, name: &str, events: &mut Vec<Event>) {
    let status = model.row(name);
    card().show(ui, |ui| {
        // Le fond de la ligne est déclaré avant ses boutons : ils passent devant.
        let builder = UiBuilder::new().id_salt(name).sense(Sense::click());
        let line = ui.scope_builder(builder, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if status == RowStatus::Idle {
                        menu(ui, model, name, events);
                    }
                    let text = if status == RowStatus::Open {
                        "Afficher"
                    } else {
                        "Ouvrir"
                    };
                    let request = Request::Open(name.to_string());
                    let button = gated(ui, model, &request, primary(text));
                    name_button(&button, format!("{text} {name}"));
                    if button.clicked() {
                        events.push(Event::Open(name.to_string()));
                    }
                    status_text(ui, status);
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(Label::new(name).truncate());
                    });
                });
            });
        });
        if line.response.double_clicked() {
            events.push(Event::Open(name.to_string()));
        }
    });
}

/// De droite à gauche : le texte, puis le point du compte ouvert.
fn status_text(ui: &mut Ui, status: RowStatus) {
    let (text, color) = match status {
        RowStatus::Idle => return,
        RowStatus::Starting => ("Démarrage…", SECONDARY),
        RowStatus::Opening => ("Ouverture…", SECONDARY),
        RowStatus::Open => ("Ouvert", GREEN),
        RowStatus::Closing => ("Fermeture…", SECONDARY),
    };
    ui.label(RichText::new(text).color(color));
    if status == RowStatus::Open {
        let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), Sense::hover());
        ui.painter().circle_filled(dot.center(), 4.0, GREEN);
    }
}

fn menu(ui: &mut Ui, model: &Model, name: &str, events: &mut Vec<Event>) {
    let button = ui.button("…");
    name_button(&button, format!("Menu de {name}"));
    Popup::menu(&button).show(|ui| {
        let rename = Request::Rename {
            account: name.to_string(),
            new: name.to_string(),
        };
        if gated(ui, model, &rename, Button::new("Renommer")).clicked() {
            events.push(Event::StartRenaming(name.to_string()));
        }
        let shortcut = Request::Shortcut(Some(name.to_string()));
        if gated(ui, model, &shortcut, Button::new("Créer un raccourci")).clicked() {
            events.push(Event::Shortcut(Some(name.to_string())));
        }
        ui.separator();
        let request = Request::Remove(name.to_string());
        let remove = Button::new(RichText::new("Supprimer").color(RED));
        if gated(ui, model, &request, remove).clicked() {
            events.push(Event::StartRemoving(name.to_string()));
        }
    });
}

/// La confirmation qui remplace la ligne du compte à supprimer.
fn removal(ui: &mut Ui, model: &Model, name: &str, typed: &str, events: &mut Vec<Event>) {
    let opened = just_opened(ui, format!("suppression {name}"));
    let shown = card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(format!(
            "Supprimer « {name} » et toutes ses données ? C'est définitif."
        ));
        let label = ui.label("Retape son nom pour confirmer.");
        let mut text = typed.to_string();
        let (input, enter) = field(ui, model, &mut text, label.id);
        if opened {
            input.request_focus();
        }
        if text != typed {
            events.push(Event::TypedEdited(text));
        }
        ui.horizontal(|ui| {
            let request = Request::Remove(name.to_string());
            let remove = Button::new(RichText::new("Supprimer").color(BACKGROUND)).fill(RED);
            if confirm(ui, model, &request, remove) || enter {
                events.push(Event::ConfirmRemove);
            }
            if ui.button("Annuler").clicked() {
                events.push(Event::Cancel);
            }
        });
    });
    let height = shown.response.rect.height();
    ui.data_mut(|data| data.insert_temp(card_id(), height));
    // La liste se règle sur la confirmation, puis se place dessus.
    if changed(ui, "liste", (height, ui.clip_rect().height())) || opened {
        shown.response.scroll_to_me(None);
        ui.ctx().request_repaint();
    }
}

/// Le formulaire de renommage, à la place de la ligne du compte.
fn renaming(ui: &mut Ui, model: &Model, account: &str, new: &str, events: &mut Vec<Event>) {
    let opened = just_opened(ui, format!("renommage {account}"));
    let shown = card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        let label = ui.label(format!("Renommer « {account} »"));
        let mut text = new.to_string();
        let (input, enter) = field(ui, model, &mut text, label.id);
        if opened {
            input.request_focus();
        }
        if text != new {
            events.push(Event::RenameEdited(text));
        }
        if let Some(error) = model.name_error() {
            ui.colored_label(RED, error);
        }
        ui.horizontal(|ui| {
            let request = Request::Rename {
                account: account.to_string(),
                new: new.to_string(),
            };
            if confirm(ui, model, &request, primary("Renommer")) || enter {
                events.push(Event::ConfirmRename);
            }
            if ui.button("Annuler").clicked() {
                events.push(Event::Cancel);
            }
        });
    });
    if opened {
        shown.response.scroll_to_me(None);
        ui.ctx().request_repaint();
    }
}

fn adding(ui: &mut Ui, model: &Model, name: &str, events: &mut Vec<Event>) {
    let label = ui.label("Nom du compte");
    let mut text = name.to_string();
    let (input, enter) = field(ui, model, &mut text, label.id);
    if just_opened(ui, "ajout".to_string()) {
        input.request_focus();
    }
    if text != name {
        events.push(Event::NameEdited(text));
    }
    if let Some(error) = model.name_error() {
        ui.colored_label(RED, error);
    }
    ui.horizontal(|ui| {
        let request = Request::Create(name.to_string());
        if confirm(ui, model, &request, primary("Créer et ouvrir")) || enter {
            events.push(Event::ConfirmAdd);
        }
        if ui.button("Annuler").clicked() {
            events.push(Event::Cancel);
        }
    });
}
