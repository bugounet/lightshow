//! Interface between the Win32 desk and the background services.
use crate::engine::{AmbientMode, AmbientSound, WaveDirection};

use crate::scenarios::{Renderer, Scenario};
use std::sync::Arc;

#[derive(Clone, Debug, Default)]
pub struct Choice {
    pub id: String,
    pub name: String,
}
#[derive(Clone, Debug, Default)]
pub struct EffectOutputPlugin {
    pub id: String,
    pub name: String,
    pub active: bool,
    pub setup_page: Option<serde_json::Value>,
    pub devices: Vec<Choice>,
    pub selected_device: String,
    pub patched: Vec<String>,
    pub status: String,
}
#[derive(Clone, Debug, Default)]
pub struct Lamp {
    pub id: String,
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub rgb: [u8; 3],
}
#[derive(Clone, Debug, Default)]
pub struct Palette {
    pub name: String,
    pub colors: Vec<[u8; 3]>,
}
#[derive(Clone, Debug, Default)]
pub struct Source {
    pub enabled: bool,
    pub endpoint: String,
    pub devices: Vec<Choice>,
    pub level: f32,
    pub status: String,
}
#[derive(Clone, Debug)]
pub struct View {
    pub preferred_language: crate::i18n::Language,
    pub tableaux: Vec<String>,
    pub current: usize,
    pub audio: Option<usize>,
    pub layers: [Vec<crate::preferences::Layer>; 9],
    pub pad_targets: [String; 9],
    pub fixed_colors: Arc<std::collections::BTreeMap<String, crate::engine::FixedColor>>,
    /// True for RGB fixtures, false for dimmer-only fixtures.
    pub light_devices: std::collections::BTreeMap<String, bool>,
    pub fixed_selected: String,
    pub selected_lamp: String,
    pub fixture_types: std::collections::BTreeMap<String,String>,
    pub excluded: std::collections::BTreeSet<String>,
    pub muted_outputs: std::collections::BTreeSet<String>,
    pub import_status: String,
    pub setup_content: Option<crate::setup_page::SetupPage>,
    pub setup_pending: bool,
    pub outputs: Vec<EffectOutputPlugin>,
    pub selected_output: String,
    pub plugin_errors: Vec<String>,
    pub setup_done: bool,
    pub simulation: bool,
    pub paired: bool,
    pub streaming: bool,
    pub bridge_status: String,
    pub lamps: Vec<Lamp>,
    pub wave_direction: WaveDirection,
    pub sources: [Source; 3], // rekordbox, Spotify, microphone
    pub active_source: Option<usize>,
    pub clock_status: String,
    pub beat: f64,
    pub bpm: f64,
    pub manual_bpm: f64,
    pub effect: usize,
    pub pads: [Option<usize>; 9],
    pub scenarios: Arc<[Arc<Scenario>]>,
    pub library_errors: Vec<String>,
    pub spot_enabled: bool,
    pub spot_color: [u8; 3],
    pub pad_status: String,
    pub screen_status: String,
    pub screen_radius: u8,
    pub spot: Option<(f32, f32, f32)>,
    pub spot_radius: f32,
    pub fade: u8,
    pub fades: std::collections::BTreeMap<String,u8>,
    pub rotation_background: [u8; 3],
    pub palettes: Vec<Palette>,
    pub palette: usize,
    pub intensity: f32, // 0..1
    pub ambient_mode: AmbientMode,
    pub ambient_fixed: f32,
    pub ambient_sound: AmbientSound,
    pub ambient_level: f32,
    pub ambient_audio_available: bool,
    pub chosen: [u8; 3],
    pub reference: [u8; 3],
    pub shortcuts: crate::shortcuts::Bindings,
    pub drop_keys: [Option<crate::shortcuts::Chord>; 4],
    pub held: Option<usize>,
    pub shortcut_status: String,
}
impl View {
    pub fn preview_color(&self, id: &str, rgb: [u8; 3]) -> [u8; 3] {
        if self.light_devices.get(id) == Some(&false) {
            [*rgb.iter().max().unwrap(); 3]
        } else {
            rgb
        }
    }

    pub fn binding(&self, cmd: crate::shortcuts::Command) -> Option<crate::shortcuts::Chord> {
        self.shortcuts.iter().find(|(c,_)| *c == cmd).and_then(|(_,chord)| *chord)
    }
    pub fn hue_ready(&self) -> bool {
        self.paired && self.outputs.iter().any(|p| p.id == crate::effect_plugins::HUE && !p.devices.is_empty())
    }
    pub fn renderer(&self) -> &Renderer {
        &self.scenarios[self.effect].renderer
    }

    pub fn effect_label(&self, index: usize) -> &str {
        self.scenarios[index].display_name()
    }
}
#[derive(Clone, Debug)]
pub enum Action {
    SetLanguage(crate::i18n::Language),
    OpenPluginSetup,
    ClosePluginSetup,
    PluginCommand(serde_json::Value, bool),
    NewTableau(bool),
    RenameTableau(String),
    SelectTableau(usize),
    NextTableau,
    MoveTableau(usize, usize),
    AudioSource(Option<usize>),
    IncludeFixture(String, bool),
    IncludeOutput(String, bool),
    FixtureType(String, String),
    TestFixture(String),
    SelectFixed(String),
    SetFixed(String, crate::engine::FixedColor),
    ImportEffect(std::path::PathBuf),
    PlayPad(usize),
    SetLayer(usize, usize, Option<usize>),
    LayerTarget(usize, usize, String),
    SelectOutput(String),
    RunOutput(String, bool),
    RefreshOutput(String),
    SelectFixture(String, String),
    PatchFixture(String, String, bool),
    StartStream,
    StopStream,
    Simulate,
    MoveLamp(String, f32, f32),
    WaveDirection(WaveDirection),
    RefreshPlan,
    ConfigureSource(usize, bool),
    SelectEndpoint(usize, String),
    RefreshSources,
    ActiveSource(Option<usize>),
    ManualBpm(f64),
    Effect(usize),
    ScreenRegion(crate::ui::win32::Rect),
    ScreenRadius(u8),
    PointSpot(Option<(f32, f32, f32)>, bool),
    SpotWheel(i32, bool),
    ToggleSpot,
    SwapPads(usize, usize),
    AssignPad(usize, Option<usize>),
    Fade(u8),
    EffectFade(String,u8),
    RotationBackground([u8; 3]),
    Palette(usize),
    Intensity(f32),
    AmbientMode(AmbientMode),
    AmbientFixed(f32),
    AmbientSensitivity(f32),
    AmbientMin(f32),
    AmbientMax(f32),
    Chosen([u8; 3]),
    Drop(usize, bool), // mouse press / release
    SetShortcut(crate::shortcuts::Command, Option<crate::shortcuts::Chord>),
    CaptureKeys(bool),
    TriggerShortcut(crate::shortcuts::Command),
    FinishSetup,
}
pub trait Controller {
    fn snapshot(&self) -> View;
    fn action(&mut self, action: Action);
}
