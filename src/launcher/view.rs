//! Dessine le modèle de la fenêtre des comptes et rend ce que l'utilisateur y
//! fait. Aucune décision ici : ce qui est actif vient du modèle.

use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::Arc;

use egui::{
    pos2, vec2, Align, Button, CentralPanel, Color32, Context, CornerRadius, Event as Input,
    FontData, FontDefinitions, FontFamily, FontId, Frame, Id, Key, Label, Layout, Margin, Painter,
    Panel, Popup, Pos2, Rect, Response, RichText, Role, ScrollArea, Sense, Shape, Stroke,
    StrokeKind, TextEdit, TextStyle, Theme, Ui, UiBuilder, Visuals, WidgetInfo,
};

use crate::camera_install::InstallState;
use crate::launcher::model::{Event, Model, Request, RowStatus, Screen};
use crate::launcher::settings_view;
use crate::theme;

pub const TITLE: &str = "RiotDroid — Comptes";
pub const SIZE: [f32; 2] = [420.0, 560.0];
pub const MIN_SIZE: [f32; 2] = [360.0, 420.0];

const BACKGROUND: Color32 = color(theme::BACKGROUND);
const CARD: Color32 = color(theme::CARD);
const RAISED: Color32 = color(theme::RAISED);
const TEXT: Color32 = color(theme::TEXT);
pub(super) const SECONDARY: Color32 = color(theme::SECONDARY);
pub(super) const GREEN: Color32 = color(theme::GREEN);
pub(super) const RED: Color32 = color(theme::RED);

const fn color(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// Le trait discret autour d'un encadré ou d'un bouton : le texte à 8 %.
fn hairline() -> Stroke {
    Stroke::new(1.0, TEXT.gamma_multiply(0.08))
}

/// Hauteur d'un bouton, d'un champ et d'une ligne de réglage.
const CONTROL: f32 = 32.0;
/// La même dans une fenêtre basse, où tout se resserre.
const SMALL_CONTROL: f32 = 24.0;
/// En dessous de cette hauteur, la fenêtre est basse.
const LOW: f32 = 480.0;
/// Entre deux blocs d'une même page, en plus de l'écart ordinaire.
pub(super) const GROUP: f32 = 16.0;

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
const MIN_LIST: f32 = 40.0;
/// Au-delà, le texte d'une erreur défile dans son encadré.
const MAX_ERROR: f32 = 56.0;
/// Pendant une saisie, l'encadré n'en garde qu'une ligne : la place va à l'écran
/// ouvert.
const MAX_ERROR_WHILE_EDITING: f32 = 20.0;

/// Le style de la fenêtre : toujours sombre.
pub fn style(ctx: &Context) {
    let mut visuals = Visuals::dark();
    visuals.panel_fill = BACKGROUND;
    visuals.window_fill = CARD;
    visuals.window_stroke = hairline();
    visuals.menu_corner_radius = CornerRadius::same(12);
    visuals.extreme_bg_color = BACKGROUND;
    // Sans cette ligne, un champ aurait la couleur du fond : invisible.
    visuals.text_edit_bg_color = Some(RAISED);
    visuals.weak_text_color = Some(SECONDARY);
    visuals.error_fg_color = RED;
    visuals.selection.stroke = Stroke::new(1.0, SECONDARY);
    visuals.selection.bg_fill = color(0x0044_4448);
    let widgets = &mut visuals.widgets;
    for (widget, fill, stroke) in [
        (&mut widgets.noninteractive, CARD, hairline()),
        (&mut widgets.inactive, RAISED, hairline()),
        (&mut widgets.hovered, color(0x002E_2E31), hairline()),
        // Aussi l'élément choisi au clavier : son contour doit se voir.
        (
            &mut widgets.active,
            color(0x0038_383B),
            Stroke::new(1.0, SECONDARY),
        ),
        (&mut widgets.open, color(0x002E_2E31), hairline()),
    ] {
        widget.fg_stroke.color = TEXT;
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = stroke;
        widget.corner_radius = CornerRadius::same(8);
        // Rien ne grossit sous la souris.
        widget.expansion = 0.0;
    }
    // Cases, boutons ronds et curseurs : vides, ils doivent se voir sur le fond.
    visuals.widgets.inactive.bg_fill = color(0x0044_4448);
    visuals.widgets.hovered.bg_fill = color(0x0055_555A);
    ctx.set_fonts(fonts());
    ctx.set_theme(Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.visuals = visuals.clone();
        // Un texte sélectionnable prendrait le double-clic de sa ligne.
        style.interaction.selectable_labels = false;
        style.spacing.button_padding = vec2(12.0, 4.0);
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.interact_size.y = CONTROL;
        style.spacing.menu_margin = Margin::same(4);
        style.text_styles.extend([
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, FontId::proportional(14.0)),
            (TextStyle::Small, FontId::proportional(13.0)),
            (TextStyle::Heading, FontId::new(20.0, medium())),
        ]);
    });
}

/// Le demi-gras des titres et des noms de compte.
fn medium() -> FontFamily {
    FontFamily::Name("demi-gras".into())
}

/// IBM Plex Sans, puis les polices d'egui pour les signes qui lui manquent.
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    for (name, data, family) in [
        ("Plex", theme::REGULAR, FontFamily::Proportional),
        ("Plex demi-gras", theme::MEDIUM, medium()),
    ] {
        let data = Arc::new(FontData::from_static(data));
        fonts.font_data.insert(name.to_string(), data);
        let mut names = vec![name.to_string()];
        names.extend(fallback.iter().cloned());
        fonts.families.insert(family, names);
    }
    fonts
}

pub(super) fn title(text: &str, size: f32) -> RichText {
    RichText::new(text).family(medium()).size(size)
}

/// Dessine la fenêtre et rend ce que l'utilisateur vient d'y faire.
pub fn show(ui: &mut Ui, model: &Model) -> Vec<Event> {
    let mut events = Vec::new();
    if ui.ctx().content_rect().height() < LOW {
        let spacing = ui.spacing_mut();
        spacing.interact_size.y = SMALL_CONTROL;
        spacing.button_padding.y = 2.0;
        spacing.item_spacing.y = 4.0;
    }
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
            .frame(panel_frame(ui, 16, 0))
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
        .frame(panel_frame(ui, 8, 12))
        .show_separator_line(false)
        .show(ui, |ui| {
            camera_line(ui, model, &mut events);
            if let Some(text) = model.android_text() {
                ui.label(RichText::new(text).color(SECONDARY));
            }
            footer(ui, model, &mut events);
        });
    CentralPanel::default()
        .frame(panel_frame(ui, 16, 8))
        .show(ui, |ui| match &model.screen {
            Screen::Settings => settings_view::settings(ui, model, &mut events),
            Screen::Report(text) => settings_view::report(ui, text, &mut events),
            _ => match &model.facts.accounts {
                _ if model.screen == Screen::Help => help(ui, model, &mut events),
                Err(error) => {
                    ScrollArea::vertical().show(ui, |ui| {
                        error_frame(ui).show(ui, |ui| {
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

/// Vrai si la fenêtre est basse.
fn tight(ui: &Ui) -> bool {
    ui.spacing().interact_size.y < CONTROL
}

fn panel_frame(ui: &Ui, top: i8, bottom: i8) -> Frame {
    let half = if tight(ui) { 2 } else { 1 };
    let (top, bottom) = (top / half, bottom / half);
    Frame::new().fill(BACKGROUND).inner_margin(Margin {
        left: 16,
        right: 16,
        top,
        bottom,
    })
}

pub(super) fn card(ui: &Ui) -> Frame {
    let margin = if tight(ui) { 7 } else { 15 };
    Frame::new()
        .fill(CARD)
        .stroke(hairline())
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(margin))
}

pub(super) fn error_frame(ui: &Ui) -> Frame {
    card(ui).stroke(Stroke::new(1.0, RED))
}

/// Ce qu'un bouton propose : l'action de l'écran, ou une perte de données.
#[derive(Clone, Copy)]
enum Look {
    Primary,
    Danger,
}

/// Un bouton plein. Grisé, il redevient un bouton ordinaire : son texte sombre
/// sur un fond pâli ne se lirait plus.
fn filled(text: &str, look: Look, enabled: bool) -> Button<'_> {
    if !enabled {
        return Button::new(text);
    }
    let fill = match look {
        Look::Primary => TEXT,
        Look::Danger => RED,
    };
    Button::new(RichText::new(text).color(BACKGROUND)).fill(fill)
}

/// Un bouton de texte seul, pour le bas de la fenêtre.
pub(super) fn quiet_button(text: &str) -> Button<'_> {
    Button::new(RichText::new(text).color(SECONDARY)).frame(false)
}

/// Comme `gated`, pour l'action principale de l'écran.
fn gated_primary(ui: &mut Ui, model: &Model, request: &Request, text: &str) -> Response {
    let enabled = model.blocked(request).is_none();
    gated(ui, model, request, filled(text, Look::Primary, enabled))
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
fn confirm(ui: &mut Ui, model: &Model, request: &Request, text: &str, look: Look) -> bool {
    let reason = model.blocked(request);
    let enabled = reason.is_none() && model.can_confirm();
    let response = ui.add_enabled(enabled, filled(text, look, enabled));
    match reason {
        Some(reason) => response.on_disabled_hover_text(reason),
        None => response,
    }
    .clicked()
}

/// Le nom qu'un lecteur d'écran (et les tests) donne à un bouton.
fn name_button(response: &Response, name: String) {
    let enabled = response.enabled();
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &name));
}

fn focus_id() -> Id {
    Id::unique("champ-ouvert")
}

/// Vrai la première fois qu'un écran est dessiné : son champ prend le focus.
fn just_opened(ui: &Ui, screen: String) -> bool {
    let opened = ui.data(|data| data.get_temp::<String>(focus_id())) != Some(screen.clone());
    if opened {
        ui.data_mut(|data| data.insert_temp(focus_id(), screen));
    }
    opened
}

/// Le champ d'un écran : rend sa réponse et vrai si Entrée vient d'y être tapée.
fn field(ui: &mut Ui, model: &Model, text: &mut String, label: Id) -> (Response, bool) {
    let response = ui
        .add(
            TextEdit::singleline(text)
                .id_salt("champ")
                .margin(Margin::symmetric(12, if tight(ui) { 2 } else { 6 }))
                .min_size(vec2(0.0, ui.spacing().interact_size.y))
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
    card(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(format!("RiotDroid {version} est disponible"));
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if gated_primary(ui, model, &Request::Update, "Mettre à jour").clicked() {
                    events.push(Event::Update);
                }
                if ui.button("Plus tard").clicked() {
                    events.push(Event::Later);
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
    error_frame(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        // Seul, « OK » passe à côté du texte pour gagner sa ligne.
        if !repair {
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
            if repair && gated_primary(ui, model, &Request::InstallApp, INSTALL).clicked() {
                events.push(Event::InstallApp);
            }
        });
    });
}

fn camera_line(ui: &mut Ui, model: &Model, events: &mut Vec<Event>) {
    let (text, action) = match model.facts.camera {
        Some(InstallState::Missing) => (
            "La caméra (scan du QR code) n'est pas installée",
            "Installer",
        ),
        Some(InstallState::Outdated) => ("La caméra a changé", "Mettre à jour"),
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
    // Des boutons de texte seul, alignés sur la marge de la fenêtre.
    ui.style_mut().override_text_style = Some(TextStyle::Small);
    ui.spacing_mut().button_padding.x = 0.0;
    ui.spacing_mut().item_spacing = vec2(12.0, 0.0);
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
                if ui.add(quiet_button("Réglages")).clicked() {
                    events.push(Event::ShowSettings);
                }
                if install {
                    if gated(ui, model, &Request::InstallApp, quiet_button(INSTALL)).clicked() {
                        events.push(Event::InstallApp);
                    }
                    if ui.add(quiet_button(WHERE)).clicked() {
                        events.push(Event::ShowHelp);
                    }
                }
            });
        });
    });
}

fn missing_app(ui: &mut Ui, model: &Model, events: &mut Vec<Event>) {
    card(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(title("Il manque Riot Mobile", 16.0));
        ui.label("Télécharge son fichier (.apk, .xapk ou .apkm), puis installe-le ici.");
        ui.horizontal_wrapped(|ui| {
            if gated_primary(ui, model, &Request::InstallApp, INSTALL).clicked() {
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
                if gated_primary(ui, model, &Request::InstallApp, INSTALL).clicked() {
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
    if gated_primary(ui, model, &Request::Setup, "Préparer Android").clicked() {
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
        ui.add_space(if tight(ui) { 4.0 } else { GROUP });
    }
    ui.label(RichText::new("Comptes").heading());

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
            ui.spacing_mut().item_spacing.y = 4.0;
            if registry.accounts.is_empty() {
                ui.label(RichText::new("Aucun compte pour l'instant").color(SECONDARY));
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
            let button = quiet_button("Ajouter un compte");
            // Aligné sur les noms de la liste.
            let clicked = ui
                .horizontal(|ui| {
                    ui.add_space(16.0);
                    gated(ui, model, &request, button).clicked()
                })
                .inner;
            if clicked {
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
    if status != RowStatus::Idle {
        return active_row(ui, model, name, status, events);
    }
    let height = if tight(ui) { 7 } else { 9 };
    let frame = card(ui).inner_margin(Margin {
        left: 15,
        right: 7,
        top: height,
        bottom: height,
    });
    frame.show(ui, |ui| {
        // Le fond de la ligne est déclaré avant ses boutons : ils passent devant.
        let builder = UiBuilder::new().id_salt(name).sense(Sense::click());
        let line = ui.scope_builder(builder, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    menu(ui, model, name, events);
                    open_button(ui, model, name, "Ouvrir", events);
                    ui.add_space(8.0);
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(Label::new(title(name, 14.0)).truncate());
                    });
                });
            });
        });
        if line.response.double_clicked() {
            events.push(Event::Open(name.to_string()));
        }
    });
}

fn open_button(ui: &mut Ui, model: &Model, name: &str, text: &str, events: &mut Vec<Event>) {
    let request = Request::Open(name.to_string());
    let button = if text == "Afficher" {
        gated_primary(ui, model, &request, text)
    } else {
        gated(ui, model, &request, Button::new(text))
    };
    name_button(&button, format!("{text} {name}"));
    if button.clicked() {
        events.push(Event::Open(name.to_string()));
    }
}

/// Le téléphone dessiné du compte ouvert, avec son cadre.
const PICTURE: egui::Vec2 = vec2(48.0, 80.0);

/// Le compte ouvert, ou en train de l'être : une grande carte à sa place dans la
/// liste.
fn active_row(ui: &mut Ui, model: &Model, name: &str, status: RowStatus, events: &mut Vec<Event>) {
    let open = status == RowStatus::Open;
    let (text, color) = match status {
        RowStatus::Open => ("Ouvert", GREEN),
        RowStatus::Starting => ("Démarrage…", SECONDARY),
        RowStatus::Opening => ("Ouverture…", SECONDARY),
        RowStatus::Closing => ("Fermeture…", SECONDARY),
        RowStatus::Idle => return,
    };
    card(ui).inner_margin(Margin::same(15)).show(ui, |ui| {
        let size = vec2(ui.available_width(), PICTURE.y);
        let (place, line) = ui.allocate_exact_size(size, Sense::click());
        let picture = Rect::from_min_size(place.min, PICTURE);
        phone(ui.painter(), picture, color);

        let action = if open { "Afficher" } else { "Ouvrir" };
        let right = Layout::right_to_left(Align::Center);
        let button = ui
            .scope_builder(UiBuilder::new().max_rect(place).layout(right), |ui| {
                open_button(ui, model, name, action, events);
                ui.min_rect().left()
            })
            .inner;

        // Deux lignes de 20, centrées sur le téléphone.
        let words = Rect::from_min_max(
            pos2(picture.right() + 16.0, place.center().y - 22.0),
            pos2(button - 12.0, place.center().y + 22.0),
        );
        ui.scope_builder(UiBuilder::new().max_rect(words), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add(Label::new(title(name, 16.0)).truncate());
            ui.label(RichText::new(text).color(color).small());
        });
        if line.double_clicked() {
            events.push(Event::Open(name.to_string()));
        }
    });
}

/// Un téléphone dans les quatre coins du cadre de scan : le même dessin que
/// l'écran de chargement.
fn phone(painter: &Painter, place: Rect, corners: Color32) {
    let body = Rect::from_center_size(place.center(), vec2(30.0, 60.0));
    let outline = Stroke::new(1.0, SECONDARY);
    painter.rect(body, 5.0, RAISED, outline, StrokeKind::Inside);
    let ear = Rect::from_center_size(pos2(body.center().x, body.top() + 5.0), vec2(8.0, 2.0));
    painter.rect_filled(ear, 1.0, SECONDARY);

    let frame = place.shrink(1.0);
    let (radius, arm) = (4.0, 12.0);
    for (corner, side) in [
        (frame.left_top(), vec2(1.0, 1.0)),
        (frame.right_top(), vec2(-1.0, 1.0)),
        (frame.right_bottom(), vec2(-1.0, -1.0)),
        (frame.left_bottom(), vec2(1.0, -1.0)),
    ] {
        let at = |x: f32, y: f32| -> Pos2 { corner + side * vec2(x, y) };
        let mut points = vec![at(0.0, arm)];
        points.extend((0..=6).map(|step| {
            let angle = PI + FRAC_PI_2 * step as f32 / 6.0;
            at(radius + radius * angle.cos(), radius + radius * angle.sin())
        }));
        points.push(at(arm, 0.0));
        painter.add(Shape::line(points, Stroke::new(2.0, corners)));
    }
}

fn menu(ui: &mut Ui, model: &Model, name: &str, events: &mut Vec<Event>) {
    let button = ui.add(
        Button::new("")
            .frame_when_inactive(false)
            .min_size(vec2(CONTROL, 0.0)),
    );
    let dots = if button.hovered() { TEXT } else { SECONDARY };
    for shift in [-5.0, 0.0, 5.0] {
        let dot = button.rect.center() + vec2(shift, 0.0);
        ui.painter().circle_filled(dot, 1.5, dots);
    }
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
    let shown = card(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if !tight(ui) {
            ui.spacing_mut().item_spacing.y = 8.0;
        }
        ui.label(format!(
            "Supprimer « {name} » et toutes ses données ? C'est définitif."
        ));
        let label = ui.label("Retape son nom pour confirmer");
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
            if confirm(ui, model, &request, "Supprimer", Look::Danger) || enter {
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
    let shown = card(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if !tight(ui) {
            ui.spacing_mut().item_spacing.y = 8.0;
        }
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
            if confirm(ui, model, &request, "Renommer", Look::Primary) || enter {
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
    if !tight(ui) {
        ui.add_space(8.0);
    }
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
        if confirm(ui, model, &request, "Créer et ouvrir", Look::Primary) || enter {
            events.push(Event::ConfirmAdd);
        }
        if ui.button("Annuler").clicked() {
            events.push(Event::Cancel);
        }
    });
}
