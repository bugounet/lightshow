#![windows_subsystem = "windows"]
#[macro_use]
mod i18n;
#[cfg(test)]
mod desk_tests;
mod engine;
mod hue;
mod keys;
mod shortcuts;
use shortcuts::Command as Shortcut;
mod effect_plugins;
mod effect_output;
mod output;
mod powershell;
mod preferences;
mod scenarios;
mod screen;
mod scene_outputs;
mod tableaux;
mod setup_page;
mod sources;
mod ui;
mod ui_model;

use engine::{mix, AmbientMode, DropKind, Engine, Lamp, Rgb, PALETTES};
use output::{Output, Request};
use effect_output::{Fixture, FixtureState};
use effect_plugins::{HueCommand, HUE, SIMULATION};
use preferences::Settings;
use scenarios::{Library, Renderer};
use std::collections::BTreeMap;
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use ui_model::{Action, Choice, Controller, Palette, View};

const DROPS: [DropKind; 4] = [
    DropKind::White,
    DropKind::Black,
    DropKind::Mono,
    DropKind::Chosen,
];
const SOURCES: [&str; 3] = ["rekordbox", "spotify", "micro"];

fn resolved_pads(p: &Settings, library: &Library) -> [Option<usize>; 9] {
    p.pads.each_ref().map(|id| id.as_deref().and_then(|id| library.index(id)))
}

fn initial(p: &Settings, library: &Library) -> View {
    let effect = library.index(&p.scenario).or_else(|| library.index(&p.fallback)).unwrap_or(0);
    let scenario = &library.scenarios[effect];
    let screen = scenario.renderer.uses_screen();
    View {
        preferred_language: p.language.unwrap_or_else(i18n::language),
        current: p.current, tableaux: p.tableaux.iter().map(|cue| cue.name.clone()).collect(),
        audio: p.audio, layers: p.layers.clone(), pad_targets: p.pad_targets.clone(),
        excluded: p.excluded.clone(), muted_outputs: p.muted_outputs.clone(),
        fixed_colors: Arc::new(p.fixed_colors.clone()), light_devices: Default::default(), fixed_selected: String::new(),
        fixture_types: p.fixture_types.clone(), selected_lamp: String::new(), import_status: String::new(),
        setup_done: p.done,
        simulation: false,
        outputs: Vec::new(), setup_content: None, setup_pending: false,
        selected_output: HUE.into(),
        plugin_errors: Vec::new(),
        paired: false,
        streaming: false,
        bridge_status: tr!("Discover your bridge or start the simulation.", "Découvrez le pont ou ouvrez la simulation.").into(),
        lamps: vec![],
        wave_direction: p.wave_direction,
        sources: std::array::from_fn(|i| ui_model::Source {
            enabled: p.enabled[i],
            endpoint: p.endpoints[i].clone(),
            ..Default::default()
        }),
        active_source: p.active,
        clock_status: tr!("Manual clock", "Horloge manuelle").into(),
        beat: 0.,
        bpm: p.bpm,
        manual_bpm: p.bpm,
        effect,
        pads: resolved_pads(p, library),
        scenarios: library.scenarios.clone().into(),
        library_errors: library.errors.clone(),
        pad_status: String::new(),
        spot_enabled: false,
        spot_color: [255; 3],
        screen_status: tr!("Drag around the video · Esc to cancel", "Glissez autour de la vidéo · Échap pour annuler").into(),
        screen_radius: p.screen_radius.clamp(2,50),
        fade: p.fade(&scenario.id), fades: p.fades.clone(),
        spot: None,
        spot_radius: Engine::DEFAULT_SPOT_RADIUS,
        rotation_background: p.rotation_background,
        palettes: PALETTES
            .iter()
            .map(|((english, french), colors)| Palette {
                name: i18n::language().select(*english, *french).into(),
                colors: colors.to_vec(),
            })
            .collect(),
        palette: p.palette.min(PALETTES.len() - 1),
        intensity: p.intensity,
        ambient_mode: p.ambient_mode,
        ambient_fixed: p.ambient_fixed,
        ambient_sound: p.ambient_sound,
        ambient_level: if screen {
            p.ambient_sound.min
        } else {
            p.ambient_fixed
        },
        ambient_audio_available: false,
        chosen: p.chosen,
        reference: [255; 3],
        shortcuts: (0..6).flat_map(shortcuts::group).map(|cmd| (cmd, cmd.binding(&p.shortcut_overrides, p.keys))).collect(),
        drop_keys: [None; 4],
        held: None,
        shortcut_status: String::new(),
    }
}

fn patch(p: &Settings, devices: Vec<(String, String)>) -> Vec<Lamp> {
    let count = devices.len().max(1) as f32;
    devices
        .into_iter()
        .enumerate()
        .map(|(i, (id, name))| {
            let angle = std::f32::consts::TAU * (i as f32 / count - 0.125);
            let (x, y) = p
                .positions
                .get(&id)
                .copied()
                .unwrap_or((0.5 + 0.34 * angle.cos(), 0.5 + 0.33 * angle.sin()));
            Lamp { id, name, x, y }
        })
        .collect()
}
struct Fade {
    from: BTreeMap<String, Rgb>,
    start: f64,
    duration: f64,
}

struct Desk {
    view: View,
    prefs: Settings,
    lamps: Vec<Lamp>,
    fixtures: BTreeMap<String, Vec<Fixture>>,
    capabilities: BTreeMap<String, effect_output::Capabilities>,
    wants_simulation: bool,
    engine: Engine,
    library: Library,
    screen_region: Option<ui::win32::Rect>,
    screen_capture: Option<screen::Capture>,
    fade: Option<Fade>,
    spot_underlay: Option<BTreeMap<String, Rgb>>,
    last_output_colors: BTreeMap<String, Rgb>,
    output: Output,
    inputs: sources::Sources,
    audio_input: sources::Sources,
    screen_uses_system_audio: bool,
    identify_lamp: Option<String>,
    setup_session: Option<setup_page::Session>,
    setup_ticket: u64,
    keys: keys::Keys,
    capturing_keys: bool,
    held: [[bool; 4]; 2],
    device_rx: Option<mpsc::Receiver<Result<Vec<sources::Device>, String>>>,
    now: f64,
    last: f64,
    smoothed_audio: Option<f32>,
    identify_until: f64,
    dirty: bool,
    saved: f64,
}
impl Desk {
    #[cfg(test)]
    fn new(p: Settings, notice: Option<String>) -> Self {
        Self::with_library(p, notice, Library::default())
    }

    #[cfg(test)]
    fn with_library(p: Settings, notice: Option<String>, library: Library) -> Self {
        Self::with_outputs(p, notice, library, Output::new(None))
    }

    fn with_outputs(p: Settings, notice: Option<String>, library: Library, output: Output) -> Self {
        let mut v = initial(&p, &library);
        if let Some(s) = notice {
            v.bridge_status = s
        }
        v.outputs = output.manifests.iter().map(|m| ui_model::EffectOutputPlugin {
            id: m.id.clone(), name: m.name.clone(), setup_page: m.setup_page.clone(), ..Default::default()
        }).collect();
        v.plugin_errors = output.errors.clone();
        let wants_simulation = p.sim;
        let mut engine = Engine::new(library.scenarios[v.effect].clone());
        engine.fixed_colors = v.fixed_colors.clone();
        engine.fade = v.fade;
        engine.wave_direction = v.wave_direction;
        engine.rotation_background = v.rotation_background;
        engine.palette = v.palette;
        engine.chosen = p.chosen;
        engine.intensity = p.intensity;
        let screen_region = p.screen_region.map(ui::win32::Rect::from_edges);
        let mut d = Self {
            prefs: p,
            view: v,
            lamps: vec![],
            fixtures: Default::default(),
            capabilities: Default::default(),
            wants_simulation,
            engine,
            library,
            screen_region,
            screen_capture: None,
            fade: None,
            spot_underlay: None,
            last_output_colors: Default::default(),
            output,
            inputs: sources::Sources::new(),
            audio_input: sources::Sources::new(),
            screen_uses_system_audio: false,
            identify_lamp: None, setup_session: None, setup_ticket: 0,
            keys: keys::Keys::new(),
            capturing_keys: false,
            held: [[false; 4]; 2],
            device_rx: None,
            now: 0.,
            last: 0.,
            smoothed_audio: None,
            identify_until: 0.,
            dirty: false,
            saved: 0.,
        };
        if d.prefs.done {
            d.bind()
        }
        if d.prefs.sim {
            d.output.request(SIMULATION, Request::Start);
        } else if !d.prefs.ip.is_empty() && !d.prefs.plugin_restore.contains_key(HUE) {
            let command = serde_json::json!({"page": "restore", "id": d.prefs.ip, "areas": d.prefs.zone});
            d.output.request(HUE, Request::Page { ticket: 0, command, changes_inventory: true });
        }
        for m in &d.output.manifests {
            if m.id != HUE && m.id != SIMULATION { d.output.request(&m.id, Request::Inventory); }
        }
        for (id, command) in &d.prefs.plugin_restore {
            d.output.request(id, Request::Page {ticket:0, command:command.clone(),changes_inventory:true});
        }
        for id in &d.prefs.running_outputs {
            if !(d.prefs.sim && id == SIMULATION) { d.output.request(id, Request::Start); }
        }
        d.refresh_devices();
        d.listen();
        d
    }
    fn bind(&mut self) {
        let wanted = std::array::from_fn(|i| {
            if self.capturing_keys || !self.prefs.done { return None; }
            let cmd = if i < 4 { Shortcut::Drop(i as u8) } else {
                self.view.pads[i - 4]?;
                Shortcut::Pad((i - 4) as u8)
            };
            cmd.binding(&self.prefs.shortcut_overrides, self.prefs.keys)
        });
        (self.view.shortcut_status, self.view.pad_status) = self.keys.configure(wanted);
        self.view.drop_keys.copy_from_slice(&self.keys.effective[..4]);
    }

    fn update_pads(&mut self) {
        self.view.pads = resolved_pads(&self.prefs, &self.library);
    }

    fn swap_pads(&mut self, from: usize, to: usize) {
        self.prefs.pads.swap(from, to);
        self.prefs.layers.swap(from, to);
        self.prefs.pad_targets.swap(from, to);
        if let Some(i) = self.prefs.playing_pad { self.prefs.playing_pad = Some(if i == from { to } else if i == to { from } else { i }); }
        self.refresh_tableaux();
    }

    fn hue_setup(&mut self, cmd: HueCommand) {
        let changes_inventory = !matches!(cmd, HueCommand::Discover);
        if changes_inventory { self.wants_simulation = false; }
        self.output.request(HUE, Request::Setup { command: serde_json::json!(cmd), changes_inventory });
    }
    fn refresh_devices(&mut self) {
        if self.device_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.device_rx = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(sources::devices());
        });
    }
    fn needs_screen_audio(&self, screen: bool) -> bool {
        screen && self.prefs.active.is_none() && self.prefs.audio.is_none()
    }
    fn listen(&mut self) {
        self.smoothed_audio = None;
        let src = self.prefs.active;
        for s in &mut self.view.sources {
            s.level = 0.;
            s.status = if s.enabled { tr!("Ready", "Prête") } else { tr!("Disabled", "Désactivée") }.into()
        }
        self.view.active_source = src;
        let endpoint =
            src.and_then(|i| Some(self.prefs.endpoints[i].clone()).filter(|s| !s.is_empty()));
        self.screen_uses_system_audio = self.needs_screen_audio(self.uses_screen());
        let plugin_id = src.map(|i| SOURCES[i])
            .or(self.screen_uses_system_audio.then_some("system-audio"));
        self.inputs.select(plugin_id, endpoint);
        let audio = self.prefs.audio.filter(|i| Some(*i) != src);
        self.audio_input.select(audio.map(|i| SOURCES[i]), audio.and_then(|i| {
            let endpoint = &self.prefs.endpoints[i];
            (!endpoint.is_empty()).then(|| endpoint.clone())
        }));
    }
    fn press(&mut self, origin: usize, i: usize, down: bool) {
        if i >= 4 {
            return;
        }
        let before = self.held[0][i] || self.held[1][i];
        self.held[origin][i] = down;
        let after = self.held[0][i] || self.held[1][i];
        if before != after {
            if after {
                self.engine.press(DROPS[i], self.view.reference, self.now);
            } else {
                self.engine.release(DROPS[i], self.view.beat)
            }
        }
    }
    fn fade_from_display(&mut self) {
        if self.engine.scenario.renderer.has_fade() {
            self.start_display_fade(self.engine.fade_beats());
        } else {
            self.fade = None;
        }
    }

    fn start_display_fade(&mut self, beats: f64) {
        self.fade = (!self.view.lamps.is_empty()).then(|| {
            let bpm = if self.view.bpm.is_finite() && self.view.bpm > 0.0 {
                self.view.bpm
            } else {
                self.view.manual_bpm
            };
            Fade {
                from: self.spot_underlay.clone().unwrap_or_else(|| {
                    self.view.lamps.iter().map(|lamp| (lamp.id.clone(), lamp.rgb)).collect()
                }),
                start: self.now,
                duration: beats * 60.0 / bpm,
            }
        });
    }

    fn capture_fixed_hold(&mut self) {
        self.engine.fixed_hold = Arc::new(self.last_output_colors.clone());
    }

    fn apply(&mut self, act: Action) {
        if matches!(act, Action::Effect(_)) { self.capture_fixed_hold(); self.prefs.playing_pad = None; self.dirty = true; }
        match act {
            Action::SetLanguage(language) => {
                self.prefs.language = Some(language);
                self.view.preferred_language = language;
            }
            Action::OpenPluginSetup => {
                let Some(plugin) = self.view.outputs.iter().find(|p|p.id==self.view.selected_output) else {return};
                let Some(command) = plugin.setup_page.clone() else {return};
                self.setup_ticket += 1;
                self.setup_session = Some(setup_page::Session {output:plugin.id.clone(),ticket:self.setup_ticket,pending:false,requested:self.now,queued:None});
                self.view.setup_content = None;
                self.send_page(command,false);
                return;
            }
            Action::ClosePluginSetup => {
                self.setup_session = None; self.view.setup_content = None; self.view.setup_pending = false;
                return;
            }
            Action::PluginCommand(command,changes) => {
                if let Some(session) = self.setup_session.as_mut().filter(|s|s.pending) {
                    session.queued = Some((command,changes));
                } else { self.send_page(command,changes); }
                return;
            }
            Action::SelectTableau(index) => self.select_tableau(index),
            Action::NextTableau => self.select_tableau(self.prefs.current + 1),
            Action::NewTableau(duplicate) => self.new_tableau(duplicate),
            Action::RenameTableau(name) if !name.trim().is_empty() => {
                self.prefs.name = name.trim().chars().take(64).collect();
                self.refresh_tableaux();
            }
            Action::MoveTableau(from, to) => self.reorder(from, to),
            Action::AudioSource(source) => {
                self.prefs.audio = source.filter(|&i| i < 3 && self.prefs.enabled[i]);
                self.view.audio = self.prefs.audio;
                self.listen();
            }
            Action::IncludeFixture(id, on) => {
                if on { self.prefs.excluded.remove(&id); } else { self.prefs.excluded.insert(id); }
                self.refresh_tableaux();
            }
            Action::IncludeOutput(id, on) => {
                if on { self.prefs.muted_outputs.remove(&id); } else { self.prefs.muted_outputs.insert(id); }
                self.refresh_tableaux();
            }
            Action::FixtureType(id, kind) => {
                self.prefs.fixture_types.insert(id, kind);
                self.view.fixture_types = self.prefs.fixture_types.clone();
            }
            Action::SelectFixed(id) => {
                self.view.fixed_selected = id;
                return;
            }
            Action::SetFixed(id, setting) if self.view.light_devices.contains_key(&id) => {
                if !setting.enabled && self.prefs.fixed_colors.get(&id).copied().unwrap_or_default().enabled {
                    if let Some(&color) = self.last_output_colors.get(&id) {
                        Arc::make_mut(&mut self.engine.fixed_hold).insert(id.clone(), color);
                    }
                }
                self.prefs.fixed_colors.insert(id.clone(), setting);
                Arc::make_mut(&mut self.engine.fixed_colors).insert(id, setting);
                self.view.fixed_colors = self.engine.fixed_colors.clone();
            }
            Action::TestFixture(id) => {
                self.identify_lamp = Some(id);
                self.identify_until = self.now + 2.;
                return;
            }
            Action::PlayPad(slot) if slot < 9 => {
                if let Some(effect) = self.view.pads[slot] {
                    self.apply(Action::Effect(effect));
                    self.prefs.playing_pad = Some(slot);
                }
            }
            Action::LayerTarget(pad, layer, target) if pad < 9 => {
                if layer == 0 { self.prefs.pad_targets[pad] = target; }
                else if let Some(l) = self.prefs.layers[pad].get_mut(layer - 1) { l.target = target; }
                self.refresh_tableaux();
            }
            Action::SetLayer(pad, layer, effect) => self.set_layer(pad, layer, effect),
            Action::ImportEffect(path) => {
                let result = preferences::path().map_err(|e| e.to_string()).and_then(|file|
                    self.library.import(&path, &file.with_file_name("plugins")));
                self.view.import_status = match result {
                    Ok(name) => tr_format!("Imported · {name}", "Importé · {name}"),
                    Err(error) => error,
                };
                self.view.scenarios = self.library.scenarios.clone().into();
                self.update_pads();
                if self.prefs.done { self.bind(); }
                return;
            }
            Action::RefreshPlan => {
                if self.view.paired && !self.view.simulation && !self.view.streaming {
                    self.view.bridge_status = tr!("Reading lights from the bridge…", "Lecture des ampoules du pont…").into();
                    self.hue_setup(HueCommand::Refresh);
                }
                return;
            }
            Action::WaveDirection(direction) if self.view.wave_direction != direction => {
                self.prefs.wave_direction = direction;
                self.view.wave_direction = direction;
                self.engine.wave_direction = direction;
                if self.engine.scenario.renderer.is_wave() {
                    self.fade_from_display();
                }
            }
            Action::StartStream => {
                if !self.view.simulation {
                    self.apply(Action::RunOutput(HUE.into(), true));
                }
                return;
            }
            Action::StopStream => {
                self.apply(Action::RunOutput(HUE.into(), false));
                return;
            }
            Action::Simulate => {
                self.view.selected_output = SIMULATION.into();
                self.prefs.running_outputs.clear();
                self.prefs.known_outputs.insert(SIMULATION.into());
                self.wants_simulation = true;
                for plugin in &self.view.outputs {
                    if plugin.id != SIMULATION { self.output.request(&plugin.id, Request::Stop); }
                }
                self.output.request(SIMULATION, Request::Start);
                return;
            }
            Action::SelectOutput(id) => {
                self.view.selected_output = id;
                return;
            }
            Action::RefreshOutput(id) => {
                self.output.request(&id, Request::Inventory);
                return;
            }
            Action::SelectFixture(id, local) => {
                if let Some(plugin) = self.view.outputs.iter_mut().find(|p| p.id == id) {
                    self.view.selected_lamp = format!("{id}/{local}");
                    self.view.selected_output = id;
                    plugin.selected_device = local;
                }
                return;
            }
            Action::PatchFixture(id, local, included) => {
                if self.view.outputs.iter().any(|p| p.id == id && p.devices.iter().any(|f| f.id == local)) {
                    self.prefs.effect_patch.insert(format!("{id}/{local}"), included);
                    self.rebuild_scene();
                    self.dirty = true;
                }
                return;
            }
            Action::RunOutput(id, on) => {
                if on && self.prefs.known_outputs.insert(id.clone()) {
                    let current = self.prefs.current;
                    for (i, cue) in self.prefs.tableaux.iter_mut().enumerate() {
                        if i != current { cue.muted_outputs.insert(id.clone()); }
                    }
                }
                if on { self.prefs.running_outputs.insert(id.clone()); }
                else { self.prefs.running_outputs.remove(&id); }
                self.dirty = true;
                // The plugin panel controls independent instances. The legacy
                // simulation shortcut runs the virtual rig on its own.
                if on || id == SIMULATION {
                    self.wants_simulation = false;
                    self.view.simulation = false;
                    self.prefs.sim = false;
                    self.dirty = true;
                    self.rebuild_scene();
                }
                self.output.request(&id, if on { Request::Start } else { Request::Stop });
                return;
            }
            Action::MoveLamp(id, x, y) => {
                if x.is_finite() && y.is_finite() {
                    if let Some(l) = self.lamps.iter_mut().find(|l| l.id == id) {
                        l.x = x.clamp(0., 1.);
                        l.y = y.clamp(0., 1.);
                        self.prefs.positions.insert(id, (l.x, l.y));
                    }
                }
            }
            Action::ConfigureSource(i, on) if i < 3 => {
                self.prefs.enabled[i] = on;
                self.view.sources[i].enabled = on;
                if !on {
                    for cue in &mut self.prefs.tableaux {
                        if cue.audio == Some(i) { cue.audio = None; }
                        if cue.active == Some(i) { cue.active = None; }
                    }
                    self.view.audio = self.prefs.audio;
                    self.listen();
                } else {
                    self.view.sources[i].status = tr!("Ready", "Prête").into();
                }
            }
            Action::SelectEndpoint(i, id) if i < 3 => {
                self.prefs.endpoints[i] = id.clone();
                self.view.sources[i].endpoint = id;
                if self.prefs.active == Some(i) || self.prefs.audio == Some(i) {
                    self.listen()
                }
            }
            Action::RefreshSources => {
                self.refresh_devices();
                return;
            }
            Action::ActiveSource(src) => {
                self.prefs.active = src.filter(|i| *i < 3 && self.prefs.enabled[*i]);
                self.listen();
            }
            Action::ManualBpm(n) if n.is_finite() => {
                self.prefs.bpm = n.clamp(30., 300.);
                self.view.manual_bpm = self.prefs.bpm
            }
            Action::Effect(i) if i == self.view.effect && self.engine.scenario.renderer.is_wave() => {
                self.engine.trigger_wave(self.view.beat);
                return;
            }
            Action::Effect(i) if i < self.library.scenarios.len() && i != self.view.effect => {
                self.view.effect = i;
                let scenario = &self.library.scenarios[i];
                self.prefs.scenario = scenario.id.clone();
                if self.library.is_bundled(i) {
                    self.prefs.fallback = scenario.id.clone();
                }
                self.engine.scenario = scenario.clone();
                self.engine.fade = self.prefs.fade(&scenario.id);
                self.engine.clear_wave_starts();
                self.view.fade = self.engine.fade;
                self.fade_from_display();
            }
            Action::ToggleSpot => {
                self.view.spot_enabled = !self.view.spot_enabled;
                self.engine.spot = None;
                self.view.spot = None;
                return;
            }
            Action::PointSpot(point, isolated) => {
                self.engine.spot = point.filter(|_| self.view.spot_enabled);
                self.engine.spot_isolated = isolated;
                self.view.spot = self.engine.spot;
                return;
            }
            Action::SpotWheel(steps, resize) if self.view.spot_enabled => {
                if resize {
                    self.engine.spot_radius = (self.engine.spot_radius * 1.15_f32.powi(steps))
                        .clamp(0.05, 2.0);
                    self.view.spot_radius = self.engine.spot_radius;
                } else {
                    const COLORS: [[u8; 3]; 8] = [
                        [255; 3], [255, 48, 64], [255, 128, 32], [255, 230, 48],
                        [64, 255, 100], [40, 230, 255], [64, 100, 255], [220, 64, 255],
                    ];
                    let index = COLORS.iter().position(|color| *color == self.engine.spot_color).unwrap_or(0);
                    self.engine.spot_color = COLORS[(index as i32 + steps).rem_euclid(COLORS.len() as i32) as usize];
                    self.view.spot_color = self.engine.spot_color;
                }
                return;
            }
            Action::SwapPads(from, to) if from < 9 && to < 9 && from != to => {
                self.swap_pads(from, to);
                self.update_pads();
                self.bind();
            }
            Action::AssignPad(slot, effect) if slot < 9
                && effect.map_or(true, |i| i < self.library.scenarios.len()) =>
            {
                if let Some(from) = effect.and_then(|i| self.view.pads.iter().position(|pad| *pad == Some(i))) {
                    self.swap_pads(from, slot);
                } else {
                    if effect.is_none() {
                        self.prefs.layers[slot].clear();
                        self.prefs.pad_targets[slot].clear();
                    }
                    if self.prefs.playing_pad == Some(slot) { self.prefs.playing_pad = None; }
                    self.prefs.pads[slot] = effect.map(|i| self.library.scenarios[i].id.clone());
                }
                self.refresh_tableaux();
                self.update_pads();
                self.bind();
            }
            Action::ScreenRegion(region) => {
                self.prefs.screen_region = Some([region.left,region.top,region.right,region.bottom]);
                self.screen_region = Some(region);
            }
            Action::ScreenRadius(radius) => {
                self.view.screen_radius = radius.clamp(2,50);
                self.prefs.screen_radius = self.view.screen_radius;
            }
            Action::EffectFade(id,n) if self.library.index(&id).is_some() => {
                if id == self.engine.scenario.id { self.apply(Action::Fade(n)); }
                else { self.prefs.fades.insert(id,n.clamp(engine::MIN_FADE,engine::MAX_FADE)); }
                self.view.fades = self.prefs.fades.clone();
            }
            Action::Fade(n)
                if self.engine.scenario.renderer.has_fade()
                    && n != self.view.fade =>
            {
                let n = n.clamp(engine::MIN_FADE, engine::MAX_FADE);
                self.prefs.fades.insert(self.engine.scenario.id.clone(), n);
                self.view.fades = self.prefs.fades.clone();
                self.engine.fade = n;
                self.view.fade = n;
                self.fade_from_display();
            }
            Action::RotationBackground(c) if c != self.view.rotation_background => {
                self.prefs.rotation_background = c;
                self.engine.rotation_background = c;
                self.view.rotation_background = c;
                if self.engine.scenario.renderer.has_fixed_background() {
                    self.fade_from_display();
                }
            }
            Action::Palette(i) if i < PALETTES.len() && i != self.view.palette => {
                self.view.palette = i;
                self.prefs.palette = i;
                self.engine.palette = i;
                self.fade_from_display();
            }
            Action::Intensity(n) if n.is_finite() && n != self.view.intensity => {
                let n = n.clamp(0., 1.);
                self.prefs.intensity = n;
                self.engine.intensity = n;
                self.view.intensity = n;
                self.fade_from_display();
            }
            Action::AmbientMode(mode) if mode != self.prefs.ambient_mode => {
                self.prefs.ambient_mode = mode;
                self.view.ambient_mode = mode;
            }
            Action::AmbientFixed(level) if level.is_finite() => {
                let level = level.clamp(0., 1.);
                if level == self.prefs.ambient_fixed {
                    return;
                }
                self.prefs.ambient_fixed = level;
                self.view.ambient_fixed = level;
            }
            Action::AmbientSensitivity(value) if value.is_finite() => {
                self.prefs.ambient_sound.sensitivity = value.clamp(0., 1.);
                self.view.ambient_sound = self.prefs.ambient_sound;
            }
            Action::AmbientMin(value) if value.is_finite() => {
                self.prefs.ambient_sound.min = value.clamp(0., self.prefs.ambient_sound.max);
                self.view.ambient_sound = self.prefs.ambient_sound;
            }
            Action::AmbientMax(value) if value.is_finite() => {
                self.prefs.ambient_sound.max = value.clamp(self.prefs.ambient_sound.min, 1.);
                self.view.ambient_sound = self.prefs.ambient_sound;
            }
            Action::Chosen(c) => {
                self.prefs.chosen = c;
                self.engine.chosen = c;
                self.view.chosen = c;
            }
            Action::Drop(i, down) => {
                self.press(0, i, down);
                return;
            }
            Action::CaptureKeys(on) => {
                self.capturing_keys = on;
                self.bind();
                return;
            }
            Action::TriggerShortcut(cmd) => {
                if let Some(action) = cmd.action(&self.view) { self.apply(action); }
                return;
            }
            Action::SetShortcut(cmd, chord) => {
                self.capturing_keys = false;
                if let Some((other,_)) = self.view.shortcuts.iter().find(|(other, existing)|
                    *other != cmd && chord.is_some() && chord == *existing) {
                    let name = other.label();
                    self.bind();
                    self.view.shortcut_status = tr_format!("Already assigned to {name}", "Déjà affecté à {name}");
                    return;
                }
                if chord.is_some_and(|c| !cmd.accepts(c)) { self.bind(); return; }
                if let Some(c) = chord.filter(|c| cmd.global() && !self.keys.available(*c)) {
                    self.bind();
                    self.view.shortcut_status = tr_format!("Windows could not register {}", "Windows ne peut pas affecter {}", c.label());
                    return;
                }
                let Some((_, old)) = self.view.shortcuts.iter_mut().find(|(c,_)| *c == cmd) else { return };
                *old = chord;
                self.prefs.shortcut_overrides.retain(|(c,_)| *c != cmd);
                self.prefs.shortcut_overrides.push((cmd,chord));
                self.bind();
            }
            Action::FinishSetup if !self.prefs.done => {
                self.view.setup_done = true;
                self.prefs.done = true;
                self.bind();
            }
            _ => return,
        }
        self.dirty = true;
    }
    fn send_page(&mut self, command: serde_json::Value, changes_inventory: bool) {
        if let Some(s) = &mut self.setup_session {
            if s.pending { return; }
            s.pending = true;
            s.requested = self.now;
            self.view.setup_pending = true;
            self.output.request(&s.output, Request::Page {ticket:s.ticket,command,changes_inventory});
        }
    }

    fn events(&mut self) {
        self.light_events();
        if let Some(result) = self.device_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.device_rx = None;
            match result {
                Ok(list) => {
                    for (i, s) in self.view.sources.iter_mut().enumerate() {
                        s.devices = list
                            .iter()
                            .filter(|d| d.input == (i == 2))
                            .map(|d| Choice {
                                id: d.id.clone(),
                                name: d.name.clone(),
                            })
                            .collect();
                        s.devices.insert(
                            0,
                            Choice {
                                id: String::new(),
                                name: tr!("Default Windows device", "Périphérique Windows par défaut").into(),
                            },
                        );
                        if !s.endpoint.is_empty() && !s.devices.iter().any(|d| d.id == s.endpoint) {
                            s.devices.push(Choice {
                                id: s.endpoint.clone(),
                                name: tr!("Saved device (disconnected)", "Périphérique mémorisé (déconnecté)").into(),
                            });
                        }
                    }
                }
                Err(e) => {
                    for s in &mut self.view.sources {
                        s.status = e.clone()
                    }
                }
            }
        }
    }
    fn tick(&mut self) {
        self.events();
        if let Some((command,changes)) = self.setup_session.as_mut().filter(|s|!s.pending).and_then(|s|s.queued.take()) {
            self.send_page(command,changes);
        }
        if let (Some(session), Some(poll)) = (&self.setup_session, self.view.setup_content.as_ref().and_then(|p|p.poll.as_ref())) {
            if !session.pending && self.now - session.requested >= poll.interval_ms.clamp(1000,3600000) as f64 / 1000.0 {
                self.send_page(poll.command.clone(),poll.changes_inventory);
            }
        }
        for (i, down) in self.keys.poll() {
            if i < 4 { self.press(1, i, down); }
            else if down { self.apply(Action::PlayPad(i - 4)); }
        }
        let screen = self.uses_screen();
        // Editing the layers of a playing pad can change its implicit audio input.
        if self.needs_screen_audio(screen) != self.screen_uses_system_audio {
            self.listen();
        }
        let mut darkness = 0.;
        let mut sound_level = None;
        if let Some(i) = self.prefs.active {
            let r = self.inputs.snapshot();
            darkness = r.darkness;
            sound_level = r.audio_available.then_some(r.level);
            self.view.sources[i].level = r.level;
            self.view.sources[i].status = r.status.clone();
            self.view.clock_status = format!(
                "{} · {}",
                ["rekordbox", "Spotify", "Microphone"][i],
                r.status
            );
            self.view.bpm = r.bpm.unwrap_or(0.);
            if let Some(beat) = r.beat.filter(|b| b.is_finite()) {
                if beat < self.view.beat - 2.0 {
                    self.engine.clear_wave_starts();
                }
                self.view.beat = beat
            }
        } else {
            self.view.bpm = self.prefs.bpm;
            self.view.beat += (self.now - self.last) * self.prefs.bpm / 60.;
            self.view.clock_status = tr!("Manual clock", "Horloge manuelle").into();
            if screen {
                let reading = self.inputs.snapshot();
                sound_level = reading.audio_available.then_some(reading.level);
            }
        }
        if let Some(i) = self.prefs.audio.filter(|i| Some(*i) != self.prefs.active) {
            let reading = self.audio_input.snapshot();
            self.view.sources[i].level = reading.level;
            self.view.sources[i].status = reading.status;
            sound_level = reading.audio_available.then_some(reading.level);
            darkness = reading.darkness;
        }
        let elapsed = (self.now - self.last) as f32;
        self.last = self.now;
        self.view.held = self
            .engine
            .active_drop()
            .and_then(|k| DROPS.iter().position(|&d| d == k));
        let screen_colors = if screen {
            if let Some(region) = self.screen_region {
                if self.screen_capture.is_none() {
                    self.screen_capture = screen::Capture::new();
                }
                let colors = self.screen_capture.as_mut().and_then(|capture| {
                    capture.colors(region, &self.lamps, f32::from(self.view.screen_radius) / 100.0)
                });
                self.view.screen_status = if colors.is_some() {
                    tr_format!("Region: {} × {} px", "Zone de {} × {} px", region.w(), region.h())
                } else {
                    tr!("Capture unavailable", "Capture indisponible").into()
                };
                colors
            } else {
                None
            }
        } else {
            self.screen_capture = None;
            None
        };
        let use_audio = screen || self.prefs.ambient_mode == AmbientMode::Sound;
        let level = match sound_level {
            Some(sound) if use_audio => {
                self.prefs.ambient_sound.brightness(sound, &mut self.smoothed_audio, elapsed)
            }
            _ => {
                self.smoothed_audio = None;
                if screen {
                    self.prefs.ambient_sound.min
                } else {
                    self.prefs.ambient_fixed
                }
            }
        };
        self.view.ambient_level = level;
        self.view.ambient_audio_available = sound_level.is_some();
        let (mut rgb, keep_output) = self.render_layers(screen_colors.as_deref(), darkness, level);
        if let Some(fade) = &self.fade {
            let progress = (self.now - fade.start) / fade.duration;
            if progress >= 1.0 {
                self.fade = None;
            } else {
                let progress = progress.clamp(0.0, 1.0) as f32;
                for (lamp, color) in self.lamps.iter().zip(&mut rgb) {
                    if let Some(&from) = fade.from.get(&lamp.id) {
                        *color = mix(from, *color, progress);
                    }
                }
            }
        }
        self.spot_underlay = self.engine.spot.map(|_| {
            self.lamps.iter().zip(&rgb).map(|(lamp, &color)| (lamp.id.clone(), color)).collect()
        });
        self.engine.apply_spot(&self.lamps, &mut rgb);
        self.view.reference = self.lamps.first().zip(rgb.first())
            .map_or([255; 3], |(lamp, color)| self.view.preview_color(&lamp.id, *color));
        let strobe_bpm = if self.view.bpm > 0.0 && self.view.bpm.is_finite() {
            self.view.bpm
        } else {
            self.view.manual_bpm
        };
        self.engine.apply_drop(&mut rgb, self.view.beat, self.now, strobe_bpm);
        for (lamp, color) in self.lamps.iter().zip(&mut rgb) {
            if self.prefs.excluded.contains(&lamp.id) || lamp.id.split_once('/').is_some_and(|(out, _)| self.prefs.muted_outputs.contains(out)) {
                *color = [0; 3];
            }
            if self.now < self.identify_until && self.identify_lamp.as_ref() == Some(&lamp.id) { *color = [32, 140, 255]; }
        }
        self.view.lamps = self
            .lamps
            .iter()
            .zip(&rgb)
            .map(|(l, c)| ui_model::Lamp {
                id: l.id.clone(),
                name: l.name.clone(),
                x: l.x,
                y: l.y,
                rgb: self.view.preview_color(&l.id, *c),
            })
            .collect();
        let mut frame = output::Frame::default();
        for ((lamp, color), keep) in self.lamps.iter().zip(rgb).zip(keep_output) {
            if keep && self.engine.spot.is_none() && self.view.held.is_none()
                && !(self.now < self.identify_until && self.identify_lamp.as_ref() == Some(&lamp.id)) { continue; }
            if let (Some((connector, local)), Some(caps)) = (lamp.id.split_once('/'), self.capabilities.get(&lamp.id)) {
                if (self.prefs.excluded.contains(&lamp.id) || self.prefs.muted_outputs.contains(connector))
                    && !(self.now < self.identify_until && self.identify_lamp.as_ref() == Some(&lamp.id)) { continue; }
                self.last_output_colors.insert(lamp.id.clone(), color);
                frame.outputs.entry(connector.to_owned()).or_default()
                    .insert(local.to_owned(), FixtureState::from_rgb(color, caps));
            }
        }
        {
            let mut latest = self.output.frame.lock().unwrap();
            frame.revision = latest.revision + 1;
            *latest = Arc::new(frame);
        }
        if self.dirty && self.now - self.saved > 0.45 {
            self.flush()
        }
    }
    fn flush(&mut self) {
        match self.prefs.save() {
            Ok(()) => self.dirty = false,
            Err(e) => self.view.shortcut_status = tr_format!("Could not save settings · {e}", "Sauvegarde impossible · {e}"),
        }
        self.saved = self.now;
    }
}
struct App {
    screen: Arc<Mutex<View>>,
    tx: Option<mpsc::Sender<Action>>,
    worker: Option<JoinHandle<()>>,
}
impl Controller for App {
    fn snapshot(&self) -> View {
        self.screen.lock().unwrap().clone()
    }
    fn action(&mut self, act: Action) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(act);
        }
    }
}
impl Drop for App {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(t) = self.worker.take() {
            let _ = t.join();
        }
    }
}
fn main() {
    let mut args = std::env::args_os().skip(1);
    let mut first = args.next();
    let mut language = None;
    if first.as_deref().and_then(|arg| arg.to_str()) == Some("--lang") {
        language = args.next().and_then(|value| i18n::Language::parse(value.to_str()?));
        if language.is_none() {
            eprintln!("Usage: lightshow [--lang en|fr]");
            std::process::exit(2);
        }
        first = args.next();
    }
    if first.as_deref().and_then(|arg| arg.to_str()) == Some("--font-license") {
        print!("{}\n{}",include_str!("../assets/fonts/gidole/OFL.txt"),include_str!("../assets/fonts/chakra-petch/OFL.txt"));
        return;
    }
    if matches!(first.as_deref().and_then(|arg| arg.to_str()), Some("--effect-output" | "--light-output")) {
        let Some(plugin) = args.next().and_then(|arg| effect_plugins::builtin(arg.to_str()?)) else {
            std::process::exit(2);
        };
        i18n::initialize(language);
        effect_output::serve(plugin);
        return;
    }
    let profile = Settings::load();
    i18n::initialize(language.or_else(|| profile.as_ref().ok()?.language));
    let (prefs, notice) = match profile {
        Ok(p) => (p, None),
        Err(e) => (
            Settings::default(),
            Some(tr_format!("Could not load settings · {e}", "Lecture des réglages impossible · {e}")),
        ),
    };
    let library = preferences::path().ok().and_then(|path| {
        path.parent().map(|dir| Library::load(&dir.join("plugins")))
    }).unwrap_or_default();
    let screen = Arc::new(Mutex::new(initial(&prefs, &library)));
    let snapshot = screen.clone();
    let (tx, rx) = mpsc::channel();
    let worker = thread::spawn(move || {
        let directory = preferences::path().ok().and_then(|p| p.parent().map(|dir| dir.join("plugins")));
        let mut desk = Desk::with_outputs(prefs, notice, library, Output::new(directory.as_deref()));
        let start = Instant::now();
        loop {
            let tick = Instant::now();
            desk.now = start.elapsed().as_secs_f64();
            loop {
                match rx.try_recv() {
                    Ok(a) => desk.apply(a),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        if desk.dirty {
                            desk.flush()
                        }
                        return;
                    }
                }
            }
            desk.tick();
            *snapshot.lock().unwrap() = desk.view.clone();
            thread::sleep(Duration::from_millis(16).saturating_sub(tick.elapsed()));
        }
    });
    if let Err(e) = ui::run(Box::new(App {
        screen,
        tx: Some(tx),
        worker: Some(worker),
    })) {
        let title: Vec<_> = "Lightshow".encode_utf16().chain(Some(0)).collect();
        let msg: Vec<_> = e.encode_utf16().chain(Some(0)).collect();
        #[link(name = "user32")]
        extern "system" {
            fn MessageBoxW(h: isize, text: *const u16, title: *const u16, style: u32) -> i32;
        }
        unsafe {
            MessageBoxW(0, msg.as_ptr(), title.as_ptr(), 16);
        }
    }
}
