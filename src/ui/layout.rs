use super::win32::{Point, Rect};
use crate::engine::{AmbientMode, WaveDirection, MIN_FADE, MAX_FADE};
use crate::ui_model::{Action, Choice, View};

#[path = "tableau_layout.rs"]
mod tableau_layout;
#[path = "plugin_layout.rs"]
mod plugin_layout;
pub use plugin_layout::setup_capacity;
#[path = "dropdown.rs"]
mod dropdown;
pub use dropdown::Dropdown;
pub use tableau_layout::Editor;
pub const TABLEAUX: usize = 6;
pub const LIBRARY: usize = 7;
pub const PADS: usize = 8;
const FIXED_COLOR: usize = 10;
const INTERFACE: usize = 9;

fn workspace(page: usize) -> bool {
    matches!(page, TABLEAUX | PADS | 3)
}

pub struct Navigation {
    pub origin: usize,
    plugin_parent: usize,
}

impl Default for Navigation {
    fn default() -> Self {
        Self { origin: TABLEAUX, plugin_parent: 5 }
    }
}

impl Navigation {
    pub fn enter(&mut self, from: usize, to: usize) {
        if workspace(from) && !workspace(to) {
            self.origin = from;
        }
        if to == 0 {
            self.plugin_parent = from;
        }
    }
}

fn back(s: &mut Scene, destination: &str, action: Click) {
    s.button(Rect::new(24, 53, 152, 32), &format!("‹  {destination}"), false, action);
}

pub type Rgb = [u8; 3];
pub const BG: Rgb = [0, 0, 0];
pub const PANEL: Rgb = [34, 41, 52];
const RAIL: Rgb = [13, 15, 18];
const SURFACE: Rgb = [51, 63, 77];
pub const INK: Rgb = [238, 242, 245];
const MUTED: Rgb = [171, 184, 193];
pub const ACCENT: Rgb = [147, 222, 200];
const GRID: Rgb = [40, 50, 57];

fn pages() -> [&'static str; 6] {
    [
        tr!("Hue Bridge", "Pont Hue"),
        tr!("Room layout", "Plan de salle"),
        "Sources",
        tr!("Show controls", "Table de commande"),
        tr!("Shortcuts", "Raccourcis"),
        tr!("Effect outputs", "Sorties effet"),
    ]
}
pub const SOURCES: [&str; 3] = ["rekordbox", "Spotify", "Microphone"];
fn drops() -> [&'static str; 4] {
    [tr!("White", "Blanc"), tr!("Black", "Noir"), "Monochrome", tr!("Custom color", "Couleur choisie")]
}

#[derive(Clone)]
pub enum Click {
    Page(usize),
    DeviceListPage(usize),
    FixedListPage(usize),
    ShortcutGroup(usize),
    Capture(crate::shortcuts::Command),
    Dropdown(u16),
    Tableau(usize),
    ScrollCues(isize),
    Plugin(crate::setup_page::Control),
    ScrollSetup(isize),
    EditPad(usize),
    Import,
    PickTableau,
    Pad(usize),
    Library,
    Options,
    ScreenRegion,
    Send(Action),
    Color { rotation_background: bool },
    Lamp(String),
    Slider(Slider),
    Drop(usize),
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Slider {
    Intensity,
    Ambient,
    Hue,
    Saturation,
    Brightness,
    AmbientSensitivity,
    AmbientMin,
    AmbientMax,
}

impl Slider {
    pub fn value(self, view: &View) -> f32 {
        match self {
            Self::Hue | Self::Saturation | Self::Brightness => {
                let s = view.fixed_colors.get(&view.fixed_selected).copied().unwrap_or_default();
                match self {
                    Self::Hue => f32::from(s.hue) / 359.,
                    Self::Saturation => f32::from(s.saturation) / 100.,
                    _ => f32::from(s.brightness) / 100.,
                }
            }
            Self::Intensity => view.intensity,
            Self::Ambient => view.ambient_fixed,
            Self::AmbientSensitivity => view.ambient_sound.sensitivity,
            Self::AmbientMin => view.ambient_sound.min,
            Self::AmbientMax => view.ambient_sound.max,
        }
    }

    pub fn action(self, value: f32, view: &View) -> Action {
        match self {
            Self::Hue | Self::Saturation | Self::Brightness => {
                let id = &view.fixed_selected;
                let mut setting = view.fixed_colors.get(id).copied().unwrap_or_default();
                match self {
                    Self::Hue => setting.hue = (value * 359.).round() as u16,
                    Self::Saturation => setting.saturation = (value * 100.).round() as u8,
                    _ => setting.brightness = (value * 100.).round() as u8,
                }
                Action::SetFixed(id.clone(), setting)
            }
            Self::Intensity => Action::Intensity(value),
            Self::Ambient => Action::AmbientFixed(value),
            Self::AmbientSensitivity => Action::AmbientSensitivity(value),
            Self::AmbientMin => Action::AmbientMin(value),
            Self::AmbientMax => Action::AmbientMax(value),
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq, Hash)]
pub enum Face {
    Body,
    Heading,
    Icon,
}

pub enum Shape {
    Fill(Rect, Rgb),
    Facet([Point; 4], Rgb),
    Round(Rect,i32,Rgb),
    Stroke(i32,i32,i32,i32,i32,Rgb),
    Ring(i32,i32,i32,Rgb),
    Dot(i32, i32, i32, Rgb),
    SpotOutline(Rect, Rect),
    Line(i32, i32, i32, i32, Rgb),
    Text(Rect, String, i32, i32, Rgb, u32, Face),
}
pub struct Input {
    pub id: u16,
    pub rect: Rect,
    pub options: Vec<Choice>,
    pub value: String,
}
#[derive(Default)]
pub struct Scene {
    pub shapes: Vec<Shape>,
    pub hits: Vec<(Rect, Click)>,
    pub inputs: Vec<Input>,
    pub map: Option<Rect>,
    pub ambient_range: Option<Rect>,
    pub manual_spot: bool,
    pub spot_help: Option<Rect>,
}
const ONE: u32 = 0x8000 | 0x20 | 0x4; // end ellipsis, single line, vertically centered
impl Scene {
    pub fn button_feedback(&mut self, r: Rect, pressed: bool) {
        let tint = if pressed { ACCENT } else { [119, 139, 150] };
        let width = if pressed { 3 } else { 1 };
        let (l, t, b, e) = (r.left + 1, r.top + 1, r.bottom - 2, r.right - 2);
        self.stroke(l, t, e, t, width, tint);
        self.stroke(e, t, e, b, width, tint);
        self.stroke(e, b, l, b, width, tint);
        self.stroke(l, b, l, t, width, tint);
    }
    fn field_frame(&mut self, r: Rect, border: Rgb, inset: i32) {
        self.round(r, 7, border);
        self.round(
            Rect::new(r.left + inset, r.top + inset, r.w() - 2 * inset, r.h() - 2 * inset),
            7 - inset,
            PANEL,
        );
    }

    pub fn text_field(&mut self, r: Rect, focused: bool, hovered: bool) {
        let border = if focused { ACCENT } else if hovered { [93, 111, 124] } else { SURFACE };
        self.field_frame(r, border, if focused { 2 } else { 1 });
    }

    fn round(&mut self, r: Rect, radius:i32, c:Rgb) { self.shapes.push(Shape::Round(r,radius,c)); }
    fn stroke(&mut self,x:i32,y:i32,a:i32,b:i32,width:i32,c:Rgb) {self.shapes.push(Shape::Stroke(x,y,a,b,width,c));}
    fn ring(&mut self,x:i32,y:i32,r:i32,c:Rgb) {self.shapes.push(Shape::Ring(x,y,r,c));}
    fn fill(&mut self, r: Rect, c: Rgb) {
        if c == PANEL && r.h() > 45 { self.round(r,14,c); } else { self.shapes.push(Shape::Fill(r, c)); }
    }
    fn dot(&mut self, x: i32, y: i32, r: i32, c: Rgb) {
        self.shapes.push(Shape::Dot(x, y, r, c))
    }
    fn line(&mut self, x: i32, y: i32, a: i32, b: i32, c: Rgb) {
        self.shapes.push(Shape::Line(x, y, a, b, c))
    }
    fn text(&mut self, r: Rect, s: impl Into<String>, size: i32, weight: i32, color: Rgb) {
        self.shapes
            .push(Shape::Text(r, s.into(), size, weight, color, ONE | 0x800,
                if size >= 18 && weight >= 600 { Face::Heading } else { Face::Body }))
    }
    fn wrap(&mut self, r: Rect, s: impl Into<String>) {
        self.shapes
            .push(Shape::Text(r, s.into(), 15, 400, MUTED, 0x10 | 0x800, Face::Body))
    }
    fn slider(&mut self, x: i32, y: i32, width: i32, value: f32, control: Option<Slider>) {
        let filled = (width as f32 * value) as i32;
        self.fill(Rect::new(x, y + 9, width, 5), SURFACE);
        self.fill(Rect::new(x, y + 9, filled, 5), ACCENT);
        if let Some(control) = control {
            self.dot(x + filled, y + 11, 6, INK);
            self.hits.push((Rect::new(x, y, width, 23), Click::Slider(control)));
        }
    }
    fn range_slider(&mut self, x: i32, y: i32, width: i32, min: f32, max: f32) {
        let track = Rect::new(x, y, width, 24);
        let left = (width as f32 * min).round() as i32;
        let right = (width as f32 * max).round() as i32;
        self.fill(Rect::new(x, y + 10, width, 5), SURFACE);
        self.fill(Rect::new(x + left, y + 10, right - left, 5), ACCENT);

        let (min_hit, max_hit, offset) = if right - left < 12 {
            (
                Rect::new(x - 6, y, width + 12, 12),
                Rect::new(x - 6, y + 12, width + 12, 12),
                5,
            )
        } else {
            let split = (left + right) / 2;
            (
                Rect::new(x - 6, y, split + 6, 24),
                Rect::new(x + split, y, width - split + 6, 24),
                0,
            )
        };
        self.dot(x + left, y + 12 - offset, 6, INK);
        self.dot(x + right, y + 12 + offset, 6, ACCENT);
        self.ambient_range = Some(track);
        self.hits.push((min_hit, Click::Slider(Slider::AmbientMin)));
        self.hits.push((max_hit, Click::Slider(Slider::AmbientMax)));
    }
    fn label(&mut self, x: i32, y: i32, w: i32, s: impl Into<String>) {
        let label = s.into();
        let heading = label.chars().any(char::is_alphabetic) && !label.chars().any(char::is_lowercase);
        self.shapes.push(Shape::Text(Rect::new(x,y,w,20),label,14,600,MUTED,ONE|0x800,
            if heading { Face::Heading } else { Face::Body }));
    }
    fn button_frame(&mut self, r: Rect, active: bool, action: Click) {
        self.round(Rect::new(r.left, r.top+2, r.w(), r.h()),8,[18,24,31]);
        self.round(r,8,if active { ACCENT } else { SURFACE });
        self.hits.push((r, action));
    }

    fn button(&mut self, r: Rect, name: &str, active: bool, action: Click) {
        self.button_frame(r, active, action);
        self.text(
            Rect::new(r.left + 10, r.top, r.w() - 18, r.h()),
            name,
            15,
            600,
            if active { BG } else { INK },
        );
    }
    fn centered_button(&mut self, r: Rect, name: &str, active: bool, action: Click) {
        self.button_frame(r, active, action);
        self.shapes.push(Shape::Text(r, name.into(), 15, 600,
            if active { BG } else { INK }, ONE | 0x800 | 1, Face::Body));
    }
    fn input(&mut self, id: u16, r: Rect, opts: Vec<Choice>, value: &str) {
        if !matches!(id, 100 | 150) {
            self.field_frame(r, SURFACE, 1);
            let name = opts.iter().find(|o|o.id == value).map_or("—",|o|o.name.as_str());
            self.text(Rect::new(r.left+11,r.top,r.w()-38,r.h()),name,15,400,INK);
            let (x,y) = (r.right-15,r.top+r.h()/2);
            self.stroke(x-4,y-2,x,y+2,2,ACCENT);
            self.stroke(x,y+2,x+4,y-2,2,ACCENT);
            if !opts.is_empty() { self.hits.push((r,Click::Dropdown(id))); }
        }
        self.inputs.push(Input {
            id,
            rect: r,
            options: opts,
            value: value.to_owned(),
        });
    }
}

fn stream_action(streaming: bool) -> Action {
    if streaming {
        Action::StopStream
    } else {
        Action::StartStream
    }
}

#[cfg(test)]
#[test]
fn plugin_and_settings_back_buttons_follow_their_callers() {
    let settings = crate::Settings { done: true, ..Default::default() };
    let view = crate::initial(&settings, &crate::Library::default());
    for origin in [TABLEAUX, PADS, 3] {
        let mut editor = Editor::default();
        editor.nav.enter(origin, 2);
        editor.nav.enter(2, 5);
        editor.nav.enter(5, 0);
        for (page, expected) in [(0, 5), (5, origin)] {
            let scene = build(&view, page, 890, 615, None, false, false, &editor);
            assert!(scene.hits.iter().any(|(r, click)| {
                r.has(32, 69) && matches!(click, Click::Page(p) if *p == expected)
            }));
            editor.nav.enter(page, expected);
        }
    }
}

#[cfg(test)]
#[test]
fn checklist_pages_toggle_each_device_by_id() {
    let output = crate::ui_model::EffectOutputPlugin {
        id: "rig".into(),
        devices: (0..15).map(|i| Choice { id: i.to_string(), name: "Spot".into() }).collect(),
        patched: vec!["8".into()],
        ..Default::default()
    };
    let mut ids = Vec::new();
    let mut page = 0;
    loop {
        let mut scene = Scene::default();
        device_checklist(&mut scene, &output, 24, 840, 497, page);
        let mut next = None;
        for (_, click) in scene.hits {
            match click {
                Click::Send(Action::PatchFixture(plugin, id, include)) => {
                    assert_eq!(plugin, output.id);
                    assert_eq!(include, id != "8");
                    ids.push(id);
                }
                Click::DeviceListPage(index) if index > page => next = Some(index),
                _ => {}
            }
        }
        let Some(index) = next else { break };
        page = index;
    }
    assert_eq!(ids, output.devices.iter().map(|d| d.id.clone()).collect::<Vec<_>>());
}

pub fn build(
    v: &View, page: usize, w: i32, h: i32, focus: Option<usize>,
    options: bool, spot_tip: bool, editor: &Editor,
) -> Scene {
    let mut s = Scene::default();
    s.fill(Rect::new(0, 0, w, h), BG);
    s.fill(Rect::new(0, 0, w, 50), RAIL);
    s.round(Rect::new(24, 8, 34, 34), 9, [25, 42, 43]);
    let center = (35, 25);
    for (vertices, tint) in [
        ([(39, 12), (39, 22), center, (33, 23)], [221, 255, 245]),
        ([(49, 23), (38, 27), center, (39, 22)], ACCENT),
        ([(31, 38), (31, 28), center, (38, 27)], [75, 184, 163]),
        ([(21, 27), (33, 23), center, (31, 28)], [124, 215, 201]),
    ] {
        s.shapes.push(Shape::Facet(vertices.map(|(x, y)| Point { x: x + 6, y }), tint));
    }
    s.text(Rect::new(66, 0, 131, 50), "LIGHTSHOW", 19, 700, INK);
    let show = page == 3;
    let desk = Rect::new(w / 2 - 96, 7, 93, 36);
    if v.setup_done {
        s.centered_button(desk, tr!("Setup", "Régie"), matches!(page, TABLEAUX | PADS),
            Click::Page(if page == PADS { PADS } else { TABLEAUX }));
    } else {
        s.text(desk, tr!("Setup", "Régie"), 15, 500, MUTED);
    }
    let switch = Rect::new(w / 2 + 3, 7, 93, 36);
    if v.setup_done {
        s.centered_button(switch, "Show", show, Click::Page(3));
    } else {
        s.text(switch, "Show", 15, 500, MUTED);
    }

    let independent = v.outputs.iter().any(|p| p.active && p.id != crate::effect_plugins::HUE);
    let status = if v.simulation {
        "Simulation"
    } else if independent {
        tr!("Effect outputs active", "Sorties effet actives")
    } else if v.streaming {
        tr!("Hue active · Stop", "Hue actif · Arrêter")
    } else if v.hue_ready() {
        tr!("Hue stopped · Start", "Hue arrêté · Démarrer")
    } else {
        tr!("Hue disconnected", "Hue déconnecté")
    };
    let status_rect = Rect::new(w - 254, 7, 174, 36);
    if v.setup_done {
        let settings = Rect::new(w - 72, 7, 48, 36);
        let active = !matches!(page, 3 | TABLEAUX | PADS);
        s.button_frame(settings, active, Click::Page(if active { page } else { 2 }));
        s.shapes.push(Shape::Text(settings, "\u{e713}".into(), 20, 400,
            if active { BG } else { INK }, 0x20 | 0x4 | 0x1, Face::Icon));
    }
    if !independent && !v.simulation && (v.streaming || v.hue_ready()) {
        s.centered_button(status_rect, status, v.streaming, Click::Send(stream_action(v.streaming)));
    } else {
        s.text(status_rect, status, 15, 500, MUTED);
    }

    let x = 24;
    let rw = w - 48;
    if show {
        live(&mut s, v, x, rw, h, options, spot_tip);
    } else if page == TABLEAUX {
        tableau_layout::desk(&mut s, v, w, h, editor);
    } else if page == FIXED_COLOR {
        back(&mut s, if editor.nav.origin == PADS { tr!("Pad editor", "Éditeur de pads") } else { "Show" }, Click::Page(editor.nav.origin));
        fixed_color_page(&mut s, v, w, h, editor.fixed_page);
    } else if page == PADS {
        back(&mut s, tr!("Cues", "Tableaux"), Click::Page(TABLEAUX));
        tableau_layout::pads(&mut s, v, w, editor);
    } else {
        if page == 0 {
            if let Some(control) = v.setup_content.as_ref().and_then(|p| p.back.as_ref()) {
                back(&mut s, &control.label, Click::Plugin(control.clone()));
            } else {
                let parent = editor.nav.plugin_parent;
                back(&mut s, pages()[parent], Click::Page(parent));
            }
        } else if v.setup_done {
            let origin = editor.nav.origin;
            let title = match origin {
                3 => "Show",
                PADS => tr!("Pad editor", "Éditeur de pads"),
                _ => tr!("Cues", "Tableaux"),
            };
            back(&mut s, title, Click::Page(origin));
            let start = x + 162;
            let tab = ((w - 24 - start) / 6).min(156);
            for (i, slot) in [2, 5, 1, 4, LIBRARY, INTERFACE].into_iter().enumerate() {
                let title = match slot {
                    INTERFACE => "Interface",
                    LIBRARY => tr!("Effect library", "Bibliothèque"),
                    _ => pages()[slot],
                };
                s.centered_button(Rect::new(start + i as i32 * tab, 53, tab - 5, 32),
                    title, page == slot, Click::Page(slot));
            }
        } else {
            let title = if page == 2 { tr!("1 / 2    Set up sources", "1 / 2    Configurer les sources") }
                else { tr!("2 / 2    Set up outputs", "2 / 2    Configurer les sorties") };
            let start = if page == 5 {
                back(&mut s, tr!("Previous", "Précédent"), Click::Page(2));
                x + 162
            } else { x };
            s.text(Rect::new(start, 52, w - start - 24, 38), title, 20, 600, INK);
        }
        match page {
            0 => plugin_layout::page(&mut s, v, w, h, editor),
            1 => {
                let top = if v.paired && !v.simulation { 200 } else { 151 };
                room_setup(&mut s, v, x, rw);
                plan(&mut s, v, Rect::new(x, top, rw, h - top - 79), true);
            }
            2 => sources(&mut s, v, x, rw, h),
            INTERFACE => {
                use crate::i18n::Language;
                s.label(x, 112, rw, tr!("Language", "Langue"));
                for (i, (language, name)) in [(Language::English, "English"), (Language::French, "Français")].into_iter().enumerate() {
                    s.button(Rect::new(x + i as i32 * 150, 142, 144, 36), name,
                        v.preferred_language == language, Click::Send(Action::SetLanguage(language)));
                }
                s.wrap(Rect::new(x, 194, rw, 48), tr!("The language applies the next time you open Lightshow.",
                    "La langue choisie sera utilisée à la prochaine ouverture de Lightshow."));
            }
            LIBRARY => {
                s.label(x,112,rw,tr!("Installed effects", "Effets disponibles"));
                s.input(156,Rect::new(x,142,rw,32),v.scenarios.iter().map(|e|Choice{id:e.id.clone(),name:e.display_name().into()}).collect(),&v.scenarios[v.effect].id);
                s.button(Rect::new(x,202,250,36),tr!("Import .lightshow…","Importer un effet .lightshow…"),false,Click::Import);
                s.wrap(Rect::new(x,265,rw,h-345),format!("{}\n{}",v.import_status,v.library_errors.join("\n")));
            }
            5 => outputs(&mut s, v, x, rw, h, editor.device_page),
            _ => keys(&mut s, v, x, rw, editor),
        }
    }
    if let Some((r, _)) = focus.and_then(|i| s.hits.get(i)) {
        let r = *r;
        s.line(r.left, r.top, r.right - 1, r.top, INK);
        s.line(r.left, r.bottom - 1, r.right - 1, r.bottom - 1, INK);
        s.line(r.left, r.top, r.left, r.bottom, INK);
        s.line(r.right - 1, r.top, r.right - 1, r.bottom, INK);
    }
    s
}
fn room_setup(s: &mut Scene, v: &View, x: i32, w: i32) {
    s.label(x, 88, 185, tr!("Wave direction", "Sens de la vague"));
    s.input(
        140,
        Rect::new(x, 111, 185, 32),
        WaveDirection::ALL.iter().enumerate().map(|(i, direction)| Choice {
            id: i.to_string(),
            name: direction.label().into(),
        }).collect(),
        &(v.wave_direction as usize).to_string(),
    );
    if v.simulation || !v.paired {
        return;
    }
    let button_x = x + w - 166;
    if !v.streaming {
        s.button(
            Rect::new(button_x, 109, 166, 34),
            tr!("Refresh room layout", "Actualiser le plan"),
            false,
            Click::Send(Action::RefreshPlan),
        );
    }
    s.label(x, 147, w, if v.streaming {
        tr!("Stop the Hue stream to refresh the layout.", "Arrêtez le flux Hue pour actualiser le plan.")
    } else {
        tr!("One active area per bridge.", "Une zone de loisirs active par pont.")
    });
    s.label(x, 170, w, &v.bridge_status);
}

fn outputs(s: &mut Scene, v: &View, x: i32, w: i32, h: i32, device_page: usize) {
    s.label(x, 103, w, tr!("Effect output plugin", "Plugin de sortie effet"));
    s.input(142, Rect::new(x, 130, w, 32),
        v.outputs.iter().map(|p| Choice { id: p.id.clone(), name: p.name.clone() }).collect(),
        &v.selected_output);
    let bottom = if v.setup_done { h - 20 } else { h - 118 };
    let list_w = if v.plugin_errors.is_empty() { w } else { w * 2 / 3 };
    if let Some(p) = v.outputs.iter().find(|p| p.id == v.selected_output) {
        s.button(Rect::new(x, 184, 164, 34), if p.active { tr!("Stop", "Arrêter") } else { tr!("Start", "Démarrer") }, p.active,
            Click::Send(Action::RunOutput(p.id.clone(), !p.active)));
        s.button(Rect::new(x + 180, 184, 180, 34), tr!("Refresh devices", "Actualiser les appareils"), false,
            Click::Send(Action::RefreshOutput(p.id.clone())));
        s.label(x, 233, w, &p.status);
        if p.setup_page.is_some() {
            let label = if p.id == crate::effect_plugins::HUE {
                tr!("Configure Hue zones", "Configurer les zones Hue").to_owned()
            } else {
                tr_format!("Configure {}…", "Configurer {}…", p.name)
            };
            s.button(Rect::new(x + 376, 184, w - 376, 34), &label, false, Click::Page(0));
        }
        device_checklist(s, p, x, list_w, bottom, device_page);
    }
    if !v.plugin_errors.is_empty() {
        s.wrap(Rect::new(x + list_w + 12, 273, w - list_w - 12, bottom - 273), v.plugin_errors.join("\n"));
    }
    if !v.setup_done && !v.outputs.iter().any(|p|p.active) {
        s.button(Rect::new(x+w-239,h-110,239,36),tr!("Use simulation", "Utiliser la simulation"),false,Click::Send(Action::Simulate));
    }
    if !v.setup_done && (v.outputs.iter().any(|p|p.active) || v.hue_ready()) {
        next(s,x+w+24,h,tr!("Finish","Terminer"),TABLEAUX);
    }
}

fn device_checklist(s: &mut Scene, output: &crate::ui_model::EffectOutputPlugin,
                    x: i32, w: i32, bottom: i32, page: usize) {
    s.label(x, 266, w, tr!("Devices included in the room layout", "Appareils inclus dans le plan de salle"));
    let top = 294;
    let row_height = 36;
    if output.devices.is_empty() {
        s.label(x, top, w, tr!("No devices in the inventory.", "Aucun appareil dans l’inventaire."));
        return;
    }
    let mut capacity = ((bottom - top) / row_height).max(1) as usize;
    if output.devices.len() > capacity {
        capacity = capacity.saturating_sub(1).max(1);
    }
    let last = (output.devices.len() - 1) / capacity;
    let page = page.min(last);
    let first = page * capacity;
    for (row, device) in output.devices.iter().skip(first).take(capacity).enumerate() {
        let y = top + row as i32 * row_height;
        let rect = Rect::new(x, y, w, row_height - 3);
        let checked = output.patched.contains(&device.id);
        s.round(rect, 6, PANEL);
        s.round(Rect::new(x + 10, y + 7, 19, 19), 4, if checked { ACCENT } else { MUTED });
        if checked {
            s.stroke(x + 14, y + 16, x + 18, y + 20, 2, BG);
            s.stroke(x + 18, y + 20, x + 25, y + 12, 2, BG);
        } else {
            s.round(Rect::new(x + 12, y + 9, 15, 15), 2, PANEL);
        }
        s.text(Rect::new(x + 40, y, w - 52, rect.h()), &device.name, 15, 500, INK);
        s.hits.push((rect, Click::Send(Action::PatchFixture(output.id.clone(), device.id.clone(), !checked))));
    }
    if last > 0 {
        let y = top + capacity as i32 * row_height;
        if page > 0 {
            s.centered_button(Rect::new(x, y, 52, 30), "↑", false, Click::DeviceListPage(page - 1));
        }
        if page < last {
            s.centered_button(Rect::new(x + 60, y, 52, 30), "↓", false, Click::DeviceListPage(page + 1));
        }
        s.label(x + 128, y + 5, w - 128, format!("{}–{} / {}", first + 1,
            (first + capacity).min(output.devices.len()), output.devices.len()));
    }
}

fn next(s: &mut Scene, w: i32, h: i32, title: &str, page: usize) {
    s.button(
        Rect::new(w - 232, h - 58, 208, 38),
        title,
        true,
        Click::Page(page),
    );
}
fn plan(s: &mut Scene, v: &View, r: Rect, editable: bool) {
    room_plan(s, v, r, editable, false);
}

fn room_plan(s: &mut Scene, v: &View, r: Rect, editable: bool, fixed: bool) {
    s.fill(r, PANEL);
    let area = Rect::new(r.left + 26, r.top + 22, r.w() - 52, r.h() - 63);
    s.map = Some(area);
    for i in 0..=12 {
        let x = area.left + area.w() * i / 12;
        s.line(x, area.top, x, area.bottom, GRID);
    }
    for i in 0..=6 {
        let y = area.top + area.h() * i / 6;
        s.line(area.left, y, area.right, y, GRID);
    }
    if s.manual_spot {
        if let Some((x, y, aspect)) = v.spot {
            let x = area.left + (x * area.w() as f32) as i32;
            let y = area.top + (y * area.h() as f32) as i32;
            let rx = (v.spot_radius * area.w() as f32 / aspect.max(1.0)).round() as i32;
            let ry = (v.spot_radius * area.h() as f32 / aspect.recip().max(1.0)).round() as i32;
            s.shapes.push(Shape::SpotOutline(
                Rect::new(x - rx, y - ry, 2 * rx + 1, 2 * ry + 1),
                area,
            ));
            s.line((x - 8).max(area.left), y, (x + 9).min(area.right), y, ACCENT);
            s.line(x, (y - 8).max(area.top), x, (y + 9).min(area.bottom), ACCENT);
        }
    }
    if v.lamps.is_empty() || (fixed && v.light_devices.is_empty()) {
        s.text(
            Rect::new(area.left + 9, area.top + 6, area.w() - 18, 30),
            tr!("Add a device in Effect outputs or start the simulation.", "Ajoutez un appareil dans Sorties effet ou lancez la simulation."),
            16,
            500,
            MUTED,
        );
    }
    for lamp in &v.lamps {
        if fixed && !v.light_devices.contains_key(&lamp.id) { continue; }
        let x = area.left + (area.w() as f32 * lamp.x.clamp(0., 1.)) as i32;
        let y = area.top + (area.h() as f32 * lamp.y.clamp(0., 1.)) as i32;
        let excluded = v.excluded.contains(&lamp.id) || lamp.id.split_once('/').is_some_and(|(output,_)|v.muted_outputs.contains(output));
        if excluded && !editable && !fixed { continue; }
        let setting = v.fixed_colors.get(&lamp.id).copied().unwrap_or_default();
        let rgb = if fixed && setting.enabled {
            v.preview_color(&lamp.id, setting.rgb())
        } else { lamp.rgb };
        s.dot(x, y, 13, if (editable && v.selected_lamp == lamp.id) || (fixed && v.fixed_selected == lamp.id) { ACCENT } else { [74, 85, 94] });
        s.dot(x, y, 10, if excluded { SURFACE } else { rgb });
        if excluded { s.line(x-7,y+7,x+7,y-7,MUTED); }
        let tw = (lamp.name.chars().count() as i32 * 8 + 14)
            .clamp(52, 180)
            .min(r.w());
        let lx = (x - tw / 2).clamp(r.left, r.right - tw);
        let tag = Rect::new(lx, y + 14, tw, 20);
        s.fill(tag, RAIL);
        s.shapes.push(Shape::Text(tag, lamp.name.clone(), 13, 500, INK, ONE | 0x800 | 1, Face::Body));
        if fixed {
            let select = Click::Send(Action::SelectFixed(lamp.id.clone()));
            s.hits.push((tag, select.clone()));
            s.hits.push((Rect::new(x - 15, y - 15, 30, 30), select));
        } else if editable {
            s.hits.push((tag, Click::Lamp(lamp.id.clone())));
            s.hits.push((
                Rect::new(x - 15, y - 15, 30, 30),
                Click::Lamp(lamp.id.clone()),
            ));
        }
    }
}
fn sources(s: &mut Scene, v: &View, x: i32, w: i32, h: i32) {
    for (i, a) in v.sources.iter().enumerate() {
        let y = 100 + i as i32 * 114;
        s.fill(Rect::new(x, y, w, 105), PANEL);
        s.text(Rect::new(x + 13, y + 8, 135, 28), SOURCES[i], 20, 600, INK);
        s.button(
            Rect::new(x + 13, y + 47, 119, 31),
            if a.enabled { tr!("Enabled", "Activé") } else { tr!("Disabled", "Désactivé") },
            a.enabled,
            Click::Send(Action::ConfigureSource(i, !a.enabled)),
        );
        let bx = x + 150;
        let bw = w - 165;
        s.label(
            bx,
            y + 5,
            bw,
            if i == 0 {
                tr!("Ableton Link preferred · Master output", "Ableton Link prioritaire · Sortie du master")
            } else if i == 1 {
                tr!("Spotify Windows output", "Sortie Windows de Spotify")
            } else {
                tr!("Windows input", "Entrée Windows")
            },
        );
        s.input(
            120 + i as u16,
            Rect::new(bx, y + 28, bw, 27),
            a.devices.clone(),
            &a.endpoint,
        );
        let meter = (bw / 5).clamp(54, 140);
        s.fill(Rect::new(bx, y + 70, meter, 8), GRID);
        s.fill(
            Rect::new(bx, y + 70, (meter as f32 * a.level.clamp(0., 1.)) as i32, 8),
            ACCENT,
        );
        s.text(
            Rect::new(bx + meter + 10, y + 61, bw - meter - 10, 37),
            &a.status,
            14,
            400,
            MUTED,
        );
    }
    let y = 453;
    s.label(x,y,240,tr!("Tempo source", "Source de tempo"));
    s.input(124,Rect::new(x,y+26,240,32),tableau_layout::source_choices(v,tr!("Manual tempo","Tempo manuel")),
        &v.active_source.map(|i| i.to_string()).unwrap_or_default());
    s.button(
        Rect::new(x + w - 202, y + 26, 202, 33),
        tr!("Refresh inputs", "Actualiser les entrées"),
        false,
        Click::Send(Action::RefreshSources),
    );
    s.wrap(Rect::new(x, y + 70, w, h - y - 134), &v.clock_status);
    if !v.setup_done { next(s,x+w+24,h,tr!("Next","Suivant"),5); }
}
fn keys(s: &mut Scene, v: &View, x: i32, w: i32, editor: &Editor) {
    let group = editor.shortcut_group;
    let groups = ["Pads", "Drops", tr!("Light", "Lumière"), "Sources", "Spot", tr!("Show cues", "Conduite")];
    for (i, label) in groups.into_iter().enumerate() {
        let (left, right) = grid_track(x, w, i as i32, 6, 6);
        s.centered_button(Rect::new(left, 103, right-left, 32), label, group == i, Click::ShortcutGroup(i));
    }
    let hint = if group <= 1 {
        tr!("Global shortcuts · Click a binding, then press the keys. Esc cancels.",
            "Raccourcis globaux · Cliquez sur une affectation puis tapez les touches. Échap annule.")
    } else {
        tr!("In Show · Click a binding, then press the keys. Esc cancels.",
            "Dans le Show · Cliquez sur une affectation puis tapez les touches. Échap annule.")
    };
    s.label(x, 148, w, hint);
    let items = crate::shortcuts::group(group);
    let rows = items.len().div_ceil(2);
    for (i, cmd) in items.into_iter().enumerate() {
        let (left, right) = grid_track(x, w, (i / rows) as i32, 2, 16);
        let y = 184 + (i % rows) as i32 * 55;
        let width = right-left;
        let binding = v.binding(cmd);
        let active = editor.capture == Some(cmd);
        let label = if active { editor.pending_chord.map(|c| c.label())
                .unwrap_or_else(|| tr!("Press keys…","Tapez les touches…").into()) }
            else { binding.map(|c| c.label()).unwrap_or_else(|| tr!("Assign…","Affecter…").into()) };
        s.text(Rect::new(left,y-5,width,20),cmd.label(),15,500,INK);
        s.button(Rect::new(left,y+15,width-42,29),&label,active,Click::Capture(cmd));
        if binding.is_some() {
            s.centered_button(Rect::new(right-33,y+15,33,29),"×",false,Click::Send(Action::SetShortcut(cmd,None)));
        }
    }
    let status = [&v.shortcut_status, &v.pad_status].into_iter()
        .filter(|msg| !msg.is_empty()).map(String::as_str).collect::<Vec<_>>().join(" · ");
    s.wrap(Rect::new(x, 192 + rows as i32 * 55, w, 60), status);
}
// Returns both edges so rounding never leaves a gap at the end of a row.
fn grid_track(start: i32, extent: i32, index: i32, count: i32, gap: i32) -> (i32, i32) {
    let span = extent + gap;
    (start + span * index / count, start + span * (index + 1) / count - gap)
}

fn live(s: &mut Scene, v: &View, x: i32, w: i32, h: i32, options: bool, spot_tip: bool) {
    let right_w = (w * 43 / 100).clamp(365, 640);
    let left_w = w - right_w - 20;
    let right = x + left_w + 20;
    let source_w = (left_w / 3).clamp(126, 180);
    let bpm_x = x + source_w + 16;
    let audio_x = bpm_x + 126;
    let mut sources = vec![Choice { id: "manual".into(), name: tr!("Manual tempo", "Tempo manuel").into() }];
    for (i, label) in SOURCES.into_iter().enumerate() {
        if v.sources[i].enabled {
            sources.push(Choice { id: i.to_string(), name: label.into() });
        }
    }
    s.input(124, Rect::new(x, 60, source_w, 32), sources,
        &v.active_source.map_or_else(|| "manual".into(), |i| i.to_string()));
    s.text(Rect::new(bpm_x, 60, 122, 32), format!("{:.1} BPM", v.bpm), 22, 700, INK);
    for i in 0..4 {
        s.fill(Rect::new(bpm_x + i * 23, 96, 18, 4),
            if (v.beat.floor() as i64).rem_euclid(4) == i as i64 { ACCENT } else { SURFACE });
    }
    if v.active_source.is_none() {
        for (i, (label, delta)) in [("−", -1.), ("+", 1.)].into_iter().enumerate() {
            s.centered_button(Rect::new(audio_x + i as i32 * 40, 60, 32, 32), label, false,
                Click::Send(Action::ManualBpm((v.manual_bpm + delta).clamp(30., 300.))));
        }
    }
    if let Some(i) = v.active_source {
        s.label(audio_x, 66, 95, tr!("Audio level", "Niveau audio"));
        s.slider(audio_x + 96, 65, (x + left_w - audio_x - 96).clamp(24, 144), v.sources[i].level, None);
    }
    let next_key = v.binding(crate::shortcuts::Command::NextCue).map(|c| c.label());
    let next = v.tableaux.get(v.current+1).map(|name|match &next_key {
        Some(key) => format!("{key} → {name}"),
        None => tr_format!("Next: {name}", "Suivant : {name}"),
    })
        .unwrap_or_else(||tr!("Last cue", "Dernier tableau").into());
    s.button(Rect::new(right,60,right_w,32),&tr_format!("Playing · {}  ▾", "En cours · {}  ▾", v.tableaux[v.current]),false,Click::PickTableau);
    s.label(right,94,right_w,next);
    let palette_y = h - 142;
    let effect = v.renderer();
    let screen = effect.uses_screen();
    let fixed = !screen && v.ambient_mode == AmbientMode::Fixed;
    let fixed_color = matches!(effect, crate::scenarios::Renderer::FixedColor);
    let options = options && !fixed_color;
    let has_options = fixed_color || effect.has_fade() || !fixed;

    let body_top = 154;
    let body_bottom = palette_y - 32;
    let toolbar_y = body_top - 36;
    if options && has_options {
        s.label(x, toolbar_y + 4, left_w - 110, "OPTIONS");
        s.centered_button(Rect::new(x + left_w - 104, toolbar_y, 104, 28),
            tr!("Close ×", "Fermer ×"), false, Click::Options);
    } else {
        s.label(x, toolbar_y + 4, left_w - 192, tr!("ROOM PREVIEW", "APERÇU DE LA SALLE"));
        let toggle = Rect::new(x + left_w - 186, toolbar_y, 150, 28);
        s.button(toggle, if v.spot_enabled { tr!("✓ Manual Spot", "✓ Spot manuel") } else { tr!("□ Manual Spot", "□ Spot manuel") },
            v.spot_enabled, Click::Send(Action::ToggleSpot));
        s.dot(toggle.right - 12, toolbar_y + 14, 4, v.spot_color);
        let help = Rect::new(x + left_w - 28, toolbar_y, 28, 28);
        s.round(help, 8, SURFACE);
        s.shapes.push(Shape::Text(help, "ⓘ".into(), 15, 600, INK, ONE | 1, Face::Body));
        s.spot_help = Some(help);
    }
    if options && has_options {
        effect_options(s, v, Rect::new(x, body_top, left_w, body_bottom - body_top));
    } else {
        s.manual_spot = v.spot_enabled;
        plan(s, v, Rect::new(x, body_top, left_w, body_bottom - body_top), false);
    }
    if spot_tip && s.spot_help.is_some() {
        let tip = Rect::new(x + 4, body_top, left_w - 8, 75);
        s.fill(tip, SURFACE);
        let isolate = v.binding(crate::shortcuts::Command::SpotIsolate).map(|c| {
            let key = c.label();
            tr_format!("Hold {key} to isolate. ", "Maintenez {key} pour isoler le spot. ")
        }).unwrap_or_default();
        s.wrap(Rect::new(tip.left + 10, tip.top + 7, tip.w() - 20, tip.h() - 10),
            tr_format!("Hover over the layout for the spot. {isolate}Scroll for color, Ctrl + scroll for radius.",
                "Survolez le plan pour placer le spot. {isolate}Molette pour la couleur, Ctrl + molette pour le rayon."));
    }

    let library_x = x + w - if has_options && !options { 228 } else { 128 };
    s.label(right, toolbar_y + 4, library_x - right - 8, tr!("NUMBER PAD", "PAVÉ NUMÉRIQUE"));
    s.centered_button(Rect::new(library_x, toolbar_y, 128, 28),
        tr!("Pick effect", "Choisir un effet"), false, Click::Library);
    if has_options && !options {
        s.centered_button(Rect::new(x + w - 92, toolbar_y, 92, 28),
            "Options", false, if fixed_color { Click::Page(FIXED_COLOR) } else { Click::Options });
    }
    let controls_bottom = body_bottom - if v.pad_status.is_empty() { 0 } else { 24 };
    let controls_top = controls_bottom - 104;
    let pad_height = controls_top - 12 - body_top;
    for (row, slots) in [[6, 7, 8], [3, 4, 5], [0, 1, 2]].into_iter().enumerate() {
        let (top, bottom) = grid_track(body_top, pad_height, row as i32, 3, 8);
        for (col, slot) in slots.into_iter().enumerate() {
            let (left, end) = grid_track(right, right_w, col as i32, 3, 8);
            let r = Rect::from_edges([left, top, end, bottom]);
            let assigned = v.pads[slot];
            let active = assigned == Some(v.effect);
            s.round(r,6, if active { [54, 69, 68] } else if assigned.is_some() { SURFACE } else { PANEL });
            if active {
                s.fill(Rect::new(r.left, r.bottom - 3, r.w(), 3), ACCENT);
            }
            let compact = r.w() < 154;
            let inline_number = compact && r.h() < 50;
            let content_y = top + ((r.h() - if compact { 52 } else { 38 }) / 2).max(2);
            let number_height = if compact { 13 } else { 16 };
            s.text(Rect::new(left + 10, content_y, 21, number_height), (slot + 1).to_string(),
                13, 700, if active { ACCENT } else { MUTED });
            if let Some(effect) = assigned {
                let label = if v.layers[slot].is_empty() { v.effect_label(effect).to_owned() }
                    else { format!("{}  +{}", v.effect_label(effect), v.layers[slot].len()) };
                let label_y = content_y + number_height;
                if compact {
                    let (label_x, label_y) = if inline_number { (left + 26, content_y) } else { (left + 10, label_y) };
                    let bounds = Rect::from_edges([label_x, label_y, end - 6, bottom - 4]);
                    s.shapes.push(Shape::Text(bounds, label, 13, 600, INK, 0x10 | 0x800 | 0x8000, Face::Body));
                } else {
                    s.text(Rect::new(left + 10, label_y, r.w() - 20, 22), label, 15, 600, INK);
                }
            }
            s.hits.push((r, Click::Pad(slot)));
        }
    }
    s.label(right, controls_top + 3, right_w, tr_format!("Color intensity   {:.0} %", "Intensité couleur   {:.0} %", 100. * v.intensity));
    s.slider(right + 6, controls_top + 27, right_w - 12, v.intensity, Some(Slider::Intensity));

    s.label(right, controls_top + 57, right_w - 138, tr_format!("Brightness   {:.0} %", "Luminosité   {:.0} %", 100. * v.ambient_level));
    if screen {
        s.label(right + right_w - 132, controls_top + 57, 132, tr!("Audio · Screen", "Son · Écran"));
    } else {
        for (i, (mode, label)) in [(AmbientMode::Fixed, tr!("Fixed", "Fixe")), (AmbientMode::Sound, tr!("Audio", "Son"))].into_iter().enumerate() {
            s.centered_button(Rect::new(x + w - 136 + i as i32 * 72, controls_top + 54, 64, 26),
                label, v.ambient_mode == mode, Click::Send(Action::AmbientMode(mode)));
        }
    }
    s.slider(right + 6, controls_top + 81, right_w - 12, v.ambient_level, fixed.then_some(Slider::Ambient));
    if !v.pad_status.is_empty() {
        s.label(right, controls_bottom + 4, right_w, &v.pad_status);
    }
    let y = palette_y;
    s.label(x, y - 23, w, "PALETTES");
    for (i, p) in v.palettes.iter().enumerate() {
        let (bx, end) = grid_track(x, w, i as i32, v.palettes.len() as i32, 8);
        let r = Rect::new(bx, y, end - bx, 43);
        s.round(r,6,if i == v.palette { [54, 69, 68] } else { PANEL });
        s.text(
            Rect::new(bx + 10, y + 1, r.w() - 20, 23),
            &p.name,
            14,
            550,
            INK,
        );
        for (j, c) in p.colors.iter().enumerate() {
            let (start, end) = grid_track(bx + 10, r.w() - 20, j as i32, p.colors.len() as i32, 0);
            s.fill(Rect::new(start, y + 28, end - start, 6), *c)
        }
        if i == v.palette {
            s.fill(Rect::new(bx, y + 40, r.w(), 3), ACCENT)
        }
        s.hits.push((r, Click::Send(Action::Palette(i))));
    }

    let dy = h - 63;
    s.label(x, dy - 25, w / 2, tr!("DROPS · HOLD", "DROPS · MAINTENIR"));
    for i in 0..4 {
        let (bx, end) = grid_track(x, w, i as i32, 4, 8);
        let dw = end - bx;
        let r = Rect::new(bx, dy, dw, 48);
        s.round(
            r,6,
            if v.held == Some(i) {
                [46, 85, 71]
            } else {
                SURFACE
            },
        );
        let c = match i {
            0 => [255, 255, 255],
            1 => [4, 6, 8],
            2 => v.reference,
            _ => v.chosen,
        };
        s.fill(Rect::new(bx + 10, r.top + 10, 7, r.h() - 20), c);
        s.text(
            Rect::new(bx + 26, r.top + 4, dw - 31, 19),
            v.drop_keys[i]
                .map(|c| c.label())
                .unwrap_or_else(|| tr!("Mouse", "Souris").into()),
            13,
            550,
            MUTED,
        );
        s.text(
            Rect::new(bx + 26, r.top + 19, dw - 31, 25),
            drops()[i],
            16,
            600,
            INK,
        );
        s.hits.push((r, Click::Drop(i)));
    }
    s.button(
        Rect::new(x + w - 148, dy - 24, 148, 22),
        tr!("Set custom color", "Préparer la couleur"),
        false,
        Click::Color { rotation_background: false },
    );
}


fn fixed_color_page(s: &mut Scene, v: &View, w: i32, h: i32, page: usize) {
    s.text(Rect::new(195, 52, w - 220, 36), tr!("Fixed color", "Couleur fixe"), 24, 600, INK);
    let x = w * 57 / 100;
    let width = w - x - 24;
    room_plan(s, v, Rect::new(24, 105, x - 40, h - 129), false, true);
    s.label(x, 106, width, tr!("Fixtures", "Appareils"));
    let lamps: Vec<_> = v.lamps.iter().filter(|l| v.light_devices.contains_key(&l.id)).collect();
    if lamps.is_empty() { return; }
    let capacity = ((h - 395) / 32).max(1) as usize;
    let last = (lamps.len() - 1) / capacity;
    let page = page.min(last);
    for (i, lamp) in lamps.iter().skip(page * capacity).take(capacity).enumerate() {
        let y = 135 + i as i32 * 32;
        let mut setting = v.fixed_colors.get(&lamp.id).copied().unwrap_or_default();
        let enabled = setting.enabled;
        setting.enabled = !enabled;
        s.centered_button(Rect::new(x, y, 30, 29), if enabled { "☑" } else { "☐" }, false,
            Click::Send(Action::SetFixed(lamp.id.clone(), setting)));
        let output = lamp.id.split_once('/').map_or("", |(id, _)| id);
        s.button(Rect::new(x + 34, y, width - 34, 29), &format!("{} · {}", lamp.name, output),
            lamp.id == v.fixed_selected, Click::Send(Action::SelectFixed(lamp.id.clone())));
    }
    let y = h - 245;
    if page > 0 { s.button(Rect::new(x, y, 48, 28), "↑", false, Click::FixedListPage(page - 1)); }
    if page < last { s.button(Rect::new(x + 54, y, 48, 28), "↓", false, Click::FixedListPage(page + 1)); }
    let Some(lamp) = lamps.iter().find(|l| l.id == v.fixed_selected) else { return };
    let setting = v.fixed_colors.get(&lamp.id).copied().unwrap_or_default();
    s.text(Rect::new(x, y + 36, width, 25), &lamp.name, 18, 600, INK);
    if !setting.enabled {
        s.label(x, y + 70, width, tr!("Keeps its color on activation", "Conserve sa couleur à l’activation"));
        return;
    }
    for (i, (slider, label)) in [
        (Slider::Hue, tr_format!("Hue   {}°", "Teinte   {}°", setting.hue)),
        (Slider::Saturation, format!("Saturation   {} %", setting.saturation)),
        (Slider::Brightness, tr_format!("Brightness   {} %", "Luminosité   {} %", setting.brightness)),
    ].into_iter().enumerate() {
        if slider != Slider::Brightness && !v.light_devices[&lamp.id] { continue; }
        let top = y + 67 + i as i32 * 52;
        s.label(x, top, width, label);
        s.slider(x + 6, top + 21, width - 12, slider.value(v), Some(slider));
    }
}

fn effect_options(s: &mut Scene, v: &View, panel: Rect) {
    s.fill(panel, PANEL);
    let x = panel.left + 16;
    let w = panel.w() - 32;
    let effect = v.renderer();
    let screen = effect.uses_screen();
    let options_y = panel.top + 37;
    s.label(x, panel.top + 8, w, v.effect_label(v.effect));
    if screen {
        s.button(Rect::new(x, options_y, 143, 32), tr!("Select region…", "Sélectionner la zone…"), false, Click::ScreenRegion);
        s.label(x, options_y + 72, w, &v.screen_status);
        let rx = x;
        s.button(Rect::new(rx, options_y + 37, 28, 32), "−", false,
            Click::Send(Action::ScreenRadius(v.screen_radius.saturating_sub(2))));
        s.text(Rect::new(rx + 34, options_y + 37, 92, 32), tr_format!("Radius {} %", "Rayon {} %", v.screen_radius), 14, 500, INK);
        s.button(Rect::new(rx + 129, options_y + 37, 28, 32), "+", false,
            Click::Send(Action::ScreenRadius(v.screen_radius + 2)));
    }

    if effect.has_fade() {
        let fade_x = x;
        if effect.has_fixed_background() {
            s.button(Rect::new(x, options_y + 43, 140, 32), tr!("Background color", "Couleur du fond"), false,
                Click::Color { rotation_background: true });
            s.dot(x + 126, options_y + 59, 5, v.rotation_background);
        }
        s.button(
            Rect::new(fade_x, options_y, 28, 32),
            "−",
            false,
            Click::Send(Action::Fade(v.fade.saturating_sub(10).max(MIN_FADE))),
        );
        s.text(
            Rect::new(fade_x + 34, options_y, 104, 32),
            tr_format!("Fade {} %", "Fondu {} %", v.fade),
            14,
            500,
            INK,
        );
        s.button(
            Rect::new(fade_x + 140, options_y, 28, 32),
            "+",
            false,
            Click::Send(Action::Fade((v.fade + 10).min(MAX_FADE))),
        );
    }

    if screen || v.ambient_mode == AmbientMode::Sound {
        let sound = v.ambient_sound;
        let y = panel.top + 140;
        s.label(x, y, w, tr_format!("Sensitivity   {:.0} %", "Sensibilité   {:.0} %", sound.sensitivity * 100.));
        s.slider(x, y + 22, w, sound.sensitivity, Some(Slider::AmbientSensitivity));
        s.label(x, y + 53, w, format!("Min. {:.0} % / Max. {:.0} %", sound.min * 100., sound.max * 100.));
        s.range_slider(x, y + 75, w, sound.min, sound.max);
        if !v.ambient_audio_available {
            s.label(x, y + 100, w, tr!("Audio signal unavailable", "Signal audio indisponible"));
        }
    }
}
