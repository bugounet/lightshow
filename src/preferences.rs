use crate::engine::{AmbientMode, AmbientSound, WaveDirection, MIN_FADE, MAX_FADE, DEFAULT_FADE};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
};

pub const DEFAULT_SCENARIO: &str = "lightshow.rotation";
// Original profile indices. Slot 6 was retired when the manual spot became an overlay.
const LEGACY_EFFECTS: [Option<&str>; 8] = [
    Some(DEFAULT_SCENARIO), Some("lightshow.wave"), Some("lightshow.auto"),
    Some("lightshow.rotation-off"), Some("lightshow.rotation-fixed"), Some("lightshow.wave-off"),
    None, Some("lightshow.screen"),
];

fn legacy_slot(number: &str) -> Option<Option<&'static str>> {
    LEGACY_EFFECTS.get(number.parse::<usize>().ok()?).copied()
}

fn parse_pads(value: &str, legacy: bool) -> Option<[Option<String>; 9]> {
    let mut pads: [Option<String>; 9] = Default::default();
    let entries: Vec<_> = value.split(',').collect();
    if entries.len() != pads.len() { return None; }
    for (slot, entry) in entries.into_iter().enumerate() {
        if entry == "-" { continue; }
        let id = if legacy {
            let Some(id) = legacy_slot(entry)? else { continue };
            id
        } else {
            crate::scenarios::valid_id(entry).then_some(entry)?
        };
        if pads.iter().flatten().any(|other| other == id) { return None; }
        pads[slot] = Some(id.to_owned());
    }
    Some(pads)
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Layer {
    pub effect: String,
    pub target: String,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Tableau {
    pub name: String,
    pub audio: Option<usize>,
    pub screen_region: Option<[i32; 4]>,
    pub screen_radius: u8,
    pub excluded: BTreeSet<String>,
    pub muted_outputs: BTreeSet<String>,
    pub layers: [Vec<Layer>; 9],
    pub pad_targets: [String; 9],
    pub playing_pad: Option<usize>,
    pub active: Option<usize>,
    pub bpm: f64,
    pub scenario: String,
    pub fallback: String,
    pub pads: [Option<String>; 9],
    pub fades: BTreeMap<String, u8>,
    pub wave_direction: WaveDirection,
    pub fixed_colors: BTreeMap<String, crate::engine::FixedColor>,
    pub rotation_background: [u8; 3],
    pub palette: usize,
    pub intensity: f32,
    pub ambient_mode: AmbientMode,
    pub ambient_fixed: f32,
    pub ambient_sound: AmbientSound,
    pub chosen: [u8; 3],
}
impl Default for Tableau {
    fn default() -> Self {
        Self {
            name: "Intro".into(), audio: None, screen_region: None, screen_radius: 10,
            excluded: Default::default(), muted_outputs: Default::default(),
            layers: Default::default(), pad_targets: Default::default(), playing_pad: None,
            active: None,
            bpm: 128.0,
            scenario: DEFAULT_SCENARIO.into(),
            fallback: DEFAULT_SCENARIO.into(),
            pads: [Some(DEFAULT_SCENARIO), Some("lightshow.auto"), Some("lightshow.screen"),
                Some("lightshow.rotation-off"), Some("lightshow.rotation-fixed"), None,
                Some("lightshow.wave-off"), Some("lightshow.wave"), None].map(|id| id.map(String::from)),
            fades: BTreeMap::new(),
            wave_direction: WaveDirection::default(),
            fixed_colors: Default::default(),
            rotation_background: [32, 80, 180],
            palette: 0,
            intensity: 1.0,
            ambient_mode: AmbientMode::Fixed,
            ambient_fixed: 1.0,
            ambient_sound: AmbientSound::default(),
            chosen: [255, 48, 112],
        }
    }
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub language: Option<crate::i18n::Language>,
    pub done: bool,
    pub sim: bool,
    pub ip: String,
    pub zone: String,
    pub enabled: [bool; 3],
    pub endpoints: [String; 3],
    pub tableaux: Vec<Tableau>,
    pub current: usize,
    pub fixture_types: BTreeMap<String, String>,
    pub running_outputs: BTreeSet<String>,
    pub known_outputs: BTreeSet<String>,
    pub plugin_restore: BTreeMap<String, serde_json::Value>,
    pub keys: [Option<u8>; 4],
    pub shortcut_overrides: crate::shortcuts::Bindings,
    pub positions: BTreeMap<String, (f32, f32)>,
    pub effect_patch: BTreeMap<String, bool>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: None,
            done: false,
            sim: false,
            ip: String::new(),
            zone: String::new(),
            enabled: [false; 3],
            endpoints: Default::default(),
            tableaux: vec![Tableau::default()], current: 0,
            fixture_types: Default::default(), running_outputs: Default::default(), known_outputs: Default::default(), plugin_restore: Default::default(),
            keys: [Some(1), Some(2), Some(3), Some(4)],
            shortcut_overrides: Vec::new(),
            positions: BTreeMap::new(),
            effect_patch: BTreeMap::new(),
        }
    }
}

impl std::ops::Deref for Settings {
    type Target = Tableau;
    fn deref(&self) -> &Tableau { &self.tableaux[self.current] }
}
impl std::ops::DerefMut for Settings {
    fn deref_mut(&mut self) -> &mut Tableau { &mut self.tableaux[self.current] }
}

fn encode(s: &str) -> String {
    s.as_bytes().iter().map(|b| format!("{b:02x}")).collect()
}
fn decode(s: &str) -> Option<String> {
    if !s.is_ascii() || s.len() % 2 != 0 {
        return None;
    }
    let bytes = (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect::<Option<Vec<_>>>()?;
    String::from_utf8(bytes).ok()
}
pub fn path() -> io::Result<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os("LOCALAPPDATA").ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, "Profil Windows inaccessible")
        })?,
    )
    .join("Lightshow")
    .join("regie-v1.conf"))
}
impl Settings {
    pub fn fade(&self, id: &str) -> u8 {
        self.fades.get(id).copied().unwrap_or(DEFAULT_FADE)
    }

    fn serialize(&self) -> String {
        let mut rows = vec![
            format!("done {}", self.done),
            format!("sim {}", self.sim),
            format!("ip {}", encode(&self.ip)),
            format!("zone {}", encode(&self.zone)),
            format!("clock {}", self.active.unwrap_or(3)),
            format!("bpm {}", self.bpm),
            format!("scenario {}", self.scenario),
            format!("fallback {}", self.fallback),
            format!("wave_direction {}", self.wave_direction as usize),
            format!("palette {}", self.palette),
            format!("intensity {}", self.intensity),
            format!("ambient_sound {}", self.ambient_mode == AmbientMode::Sound),
            format!("ambient_fixed {}", self.ambient_fixed),
            format!(
                "ambient_tuning {} {} {}",
                self.ambient_sound.sensitivity, self.ambient_sound.min, self.ambient_sound.max
            ),
            format!(
                "rgb {} {} {}",
                self.chosen[0], self.chosen[1], self.chosen[2]
            ),
        ];
        rows.push(format!("bindings {}", self.pads.each_ref().map(|id| id.as_deref().unwrap_or("-")).join(",")));
        if let Some(language) = self.language {
            rows.push(format!("language {}", language.code()));
        }
        for (id, fade) in &self.fades {
            rows.push(format!("scenario_fade {id} {fade}"));
        }
        let [r, g, b] = self.rotation_background;
        rows.push(format!("rotation_background {r} {g} {b}"));
        for i in 0..3 {
            rows.push(format!(
                "source {i} {} {}",
                self.enabled[i],
                encode(&self.endpoints[i])
            ))
        }
        for (i, key) in self.keys.iter().enumerate() {
            rows.push(format!("key {i} {}", key.unwrap_or(0)))
        }
        rows.push(format!("shortcuts {}", serde_json::to_string(&self.shortcut_overrides).unwrap()));
        for (id, (x, y)) in &self.positions {
            rows.push(format!("lamp {} {x} {y}", encode(id)))
        }
        for (key, included) in &self.effect_patch {
            rows.push(format!("effect_patch {} {included}", encode(key)));
        }
        rows.push(format!("tableaux {}", serde_json::to_string(&(self.current, &self.tableaux)).unwrap()));
        for (id, kind) in &self.fixture_types { rows.push(format!("fixture_type {} {}", encode(id), encode(kind))); }
        rows.push(format!("plugin_restore {}",serde_json::to_string(&self.plugin_restore).unwrap()));
        for id in &self.known_outputs { rows.push(format!("known_output {}", encode(id))); }
        for id in &self.running_outputs { rows.push(format!("running_output {}", encode(id))); }
        rows.join("\n")
    }
    fn parse(s: &str) -> Self {
        let mut p = Self::default();
        let mut selected = None;
        let mut custom_pads: [Option<String>; 9] = Default::default();
        let mut tableaux = None;
        for row in s.lines() {
            if let Some(json) = row.strip_prefix("shortcuts ") {
                p.shortcut_overrides = serde_json::from_str(json).unwrap_or_default();
                p.shortcut_overrides.retain(|(cmd, chord)| chord.is_none_or(|c| cmd.accepts(c)));
                continue;
            }
            if let Some(json) = row.strip_prefix("plugin_restore ") {
                p.plugin_restore = serde_json::from_str(json).unwrap_or_default();
                continue;
            }
            if let Some(json) = row.strip_prefix("tableaux ") {
                tableaux = serde_json::from_str::<(usize, Vec<Tableau>)>(json).ok();
                continue;
            }
            let t: Vec<_> = row.split(' ').collect();
            match t.as_slice() {
                ["language", v] => p.language = crate::i18n::Language::parse(v),
                ["fixture_type", key, kind] => {
                    if let (Some(key), Some(kind)) = (decode(key), decode(kind)) { p.fixture_types.insert(key, kind); }
                }
                ["known_output", id] => { if let Some(id) = decode(id) { p.known_outputs.insert(id); } }
                ["running_output", id] => { if let Some(id) = decode(id) { p.running_outputs.insert(id); } }
                ["done", v] => p.done = *v == "true",
                ["sim", v] => p.sim = *v == "true",
                ["effect_patch" | "light_patch", key, included] => {
                    if let (Some(key), Ok(included)) = (decode(key), included.parse()) {
                        p.effect_patch.insert(key, included);
                    }
                }
                ["ip", v] => p.ip = decode(v).unwrap_or_default(),
                ["zone", v] => p.zone = decode(v).unwrap_or_default(),
                ["clock", v] => p.active = v.parse().ok().filter(|n: &usize| *n < 3),
                ["bpm", v] => {
                    p.bpm = v
                        .parse()
                        .ok()
                        .filter(|n| (30.0..=300.0).contains(n))
                        .unwrap_or(128.)
                }
                ["ambient_sound", v] => {
                    p.ambient_mode = if *v == "true" {
                        AmbientMode::Sound
                    } else {
                        AmbientMode::Fixed
                    };
                }
                ["ambient_tuning", sensitivity, min, max] => {
                    if let (Ok(sensitivity), Ok(min), Ok(max)) =
                        (sensitivity.parse::<f32>(), min.parse::<f32>(), max.parse::<f32>())
                    {
                        if (0.0..=1.0).contains(&sensitivity)
                            && (0.0..=1.0).contains(&min)
                            && (min..=1.0).contains(&max)
                        {
                            p.ambient_sound = AmbientSound { sensitivity, min, max };
                        }
                    }
                }
                ["ambient_fixed", v] => {
                    if let Some(level) = v.parse().ok().filter(|n| (0.0..=1.0).contains(n)) {
                        p.ambient_fixed = level;
                    }
                }
                ["intensity", v] => {
                    p.intensity = v
                        .parse()
                        .ok()
                        .filter(|n| (0.0..=1.0).contains(n))
                        .unwrap_or(1.)
                }
                ["effect", v] => p.fallback = legacy_slot(v).flatten().unwrap_or(DEFAULT_SCENARIO).into(),
                ["fallback", id] if crate::scenarios::valid_id(id) => p.fallback = (*id).into(),
                ["pads" | "bindings", value] => {
                    if let Some(pads) = parse_pads(value, t[0] == "pads") { p.pads = pads; }
                }
                ["fade", i, v] => {
                    if let (Some(id), Ok(fade)) = (legacy_slot(i).flatten(), v.parse::<u8>()) {
                        p.fades.insert(id.into(), fade.clamp(MIN_FADE, MAX_FADE));
                    }
                }
                ["scenario", id] if crate::scenarios::valid_id(id) => selected = Some((*id).into()),
                ["scenario_pad", slot, id] if crate::scenarios::valid_id(id) => {
                    if let Some(slot) = slot.parse::<usize>().ok().filter(|i| *i < custom_pads.len()) {
                        if !custom_pads.iter().flatten().any(|value| value == id) {
                            custom_pads[slot] = Some((*id).into());
                        }
                    }
                }
                ["scenario_fade", id, fade] if crate::scenarios::valid_id(id) => {
                    if let Ok(fade) = fade.parse::<u8>() {
                        p.fades.insert((*id).into(), fade.clamp(MIN_FADE, MAX_FADE));
                    }
                }
                ["wave_direction", v] => {
                    if let Some(direction) =
                        v.parse::<usize>().ok().and_then(|i| WaveDirection::ALL.get(i))
                    {
                        p.wave_direction = *direction;
                    }
                }
                ["palette", v] => p.palette = v.parse().unwrap_or(0),
                ["rgb", r, g, b] => {
                    if let (Ok(r), Ok(g), Ok(b)) = (r.parse(), g.parse(), b.parse()) {
                        p.chosen = [r, g, b]
                    }
                }
                ["rotation_background", r, g, b] => {
                    if let (Ok(r), Ok(g), Ok(b)) = (r.parse(), g.parse(), b.parse()) {
                        p.rotation_background = [r, g, b];
                    }
                }
                ["source", i, on, device] => {
                    if let Some(i) = i.parse::<usize>().ok().filter(|v| *v < 3) {
                        p.enabled[i] = *on == "true";
                        p.endpoints[i] = decode(device).unwrap_or_default()
                    }
                }
                ["key", i, v] => {
                    if let Some(i) = i.parse::<usize>().ok().filter(|v| *v < 4) {
                        p.keys[i] = v.parse().ok().filter(|n| (1..=24).contains(n))
                    }
                }
                ["lamp", id, x, y] => {
                    if let (Some(id), Ok(x), Ok(y)) =
                        (decode(id), x.parse::<f32>(), y.parse::<f32>())
                    {
                        if x.is_finite() && y.is_finite() {
                            p.positions.insert(id, (x.clamp(0., 1.), y.clamp(0., 1.)));
                        }
                    }
                }
                _ => {}
            }
        }
        p.scenario = selected.unwrap_or_else(|| p.fallback.clone());
        for (slot, id) in custom_pads.into_iter().enumerate() {
            if id.is_some() { p.pads[slot] = id; }
        }
        p.known_outputs.extend(p.running_outputs.iter().cloned());
        if let Some((index, mut cues)) = tableaux.filter(|(_, cues)| !cues.is_empty()) {
            for cue in &mut cues {
                cue.active = cue.active.filter(|i| *i < 3 && p.enabled[*i]);
                cue.audio = cue.audio.filter(|i| *i < 3 && p.enabled[*i]);
                cue.playing_pad = cue.playing_pad.filter(|i| *i < 9);
                cue.screen_radius = cue.screen_radius.clamp(2,50);
                cue.ambient_sound.min = cue.ambient_sound.min.clamp(0.,1.);
                cue.ambient_sound.max = cue.ambient_sound.max.clamp(cue.ambient_sound.min,1.);
                cue.ambient_sound.sensitivity = cue.ambient_sound.sensitivity.clamp(0.,1.);
                cue.intensity = cue.intensity.clamp(0.,1.);
                cue.ambient_fixed = cue.ambient_fixed.clamp(0.,1.);
                cue.bpm = cue.bpm.clamp(30.,300.);
                for fade in cue.fades.values_mut() { *fade = (*fade).clamp(MIN_FADE,MAX_FADE); }
                cue.palette = cue.palette.min(crate::engine::PALETTES.len() - 1);
            }
            p.current = index.min(cues.len() - 1);
            p.tableaux = cues;
        }
        p.active = p.active.filter(|i| p.enabled[*i]);
        p
    }
    pub fn load() -> io::Result<Self> {
        match fs::read_to_string(path()?) {
            Ok(s) => Ok(Self::parse(&s)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }
    pub fn save(&self) -> io::Result<()> {
        self.save_at(&path()?)
    }
    fn save_at(&self, path: &Path) -> io::Result<()> {
        fs::create_dir_all(path.parent().unwrap())?;
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&tmp, self.serialize())?;
        fs::rename(tmp, path)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn language_choice_survives_restart() {
        let mut settings = Settings::parse("done true");
        assert_eq!(settings.language, None);
        for language in [crate::i18n::Language::French, crate::i18n::Language::English] {
            settings.language = Some(language);
            assert_eq!(Settings::parse(&settings.serialize()).language, Some(language));
        }
    }
    #[test]
    fn saved_cues_keep_order_and_independent_routing() {
        let mut p = Settings::parse("done true\nclock 0\nsource 0 true \nscenario lightshow.wave");
        assert_eq!(p.name,"Intro");
        let mut cue = (*p).clone();
        cue.name = "Final étoilé".into();
        cue.muted_outputs.insert("hue".into());
        cue.excluded.insert("simulation/demo-2".into());
        cue.layers[0].push(Layer {effect:"lightshow.auto".into(),target:"hue".into()});
        p.tableaux.insert(0,cue);
        let restored = Settings::parse(&p.serialize());
        assert_eq!(restored.name,"Final étoilé");
        assert_eq!(restored.layers[0][0].target,"hue");
        assert!(restored.excluded.contains("simulation/demo-2"));
        assert!(restored.tableaux[1].muted_outputs.is_empty());
        assert_eq!(restored.tableaux[1].active,Some(0));
    }

    #[test]
    fn custom_chords_and_cleared_bindings_survive_a_save() {
        use crate::shortcuts::{Chord, Command};
        let mut p = Settings::parse("key 0 8\nkey 1 0");
        let chord = Chord { key: 75, mods: 6 };
        p.shortcut_overrides = vec![(Command::Pad(8), Some(chord)), (Command::Spot, None)];
        let restored = Settings::parse(&p.serialize());
        let binding = |cmd: Command| cmd.binding(&restored.shortcut_overrides, restored.keys);
        assert_eq!(binding(Command::Pad(8)), Some(chord));
        assert_eq!(binding(Command::Spot), None);
        assert_eq!(binding(Command::Drop(0)), Some(Chord { key:119, mods:0 }));
        assert_eq!(binding(Command::Drop(1)), None);
    }

    #[test]
    fn legacy_output_selections_survive_a_save() {
        let key = "simulation/demo-0";
        let settings = Settings::parse(&format!("light_patch {} false", encode(key)));
        assert_eq!(Settings::parse(&settings.serialize()).effect_patch.get(key), Some(&false));
    }
    #[test]
    fn migrates_mixed_numeric_and_plugin_bindings_to_stable_ids() {
        let profile = "scenario dj.mix\nscenario_pad 5 dj.mix\neffect 7\npads 0,2,7,3,4,-,5,1,-\nfade 4 80\nscenario_fade dj.mix 20";
        let p = Settings::parse(profile);
        assert_eq!(p.scenario, "dj.mix");
        assert_eq!(p.fallback, "lightshow.screen");
        assert_eq!(p.pads[2].as_deref(), Some("lightshow.screen"));
        assert_eq!(p.pads[5].as_deref(), Some("dj.mix"));
        assert_eq!(p.fade("lightshow.rotation-fixed"), 80);
        assert_eq!(p.fade("dj.mix"), 20);
        let saved = Settings::parse(&p.serialize());
        assert_eq!((&saved.pads, &saved.fades), (&p.pads, &p.fades));
        assert_eq!(Settings::parse("effect 6").scenario, DEFAULT_SCENARIO);
    }
    #[test]
    fn retired_spot_leaves_other_legacy_pad_assignments_in_place() {
        let settings = Settings::parse("pads 2,0,7,3,4,6,5,1,-");
        assert_eq!(settings.pads.each_ref().map(|id| id.as_deref()), [
            Some("lightshow.auto"), Some("lightshow.rotation"), Some("lightshow.screen"),
            Some("lightshow.rotation-off"), Some("lightshow.rotation-fixed"), None,
            Some("lightshow.wave-off"), Some("lightshow.wave"), None,
        ]);
        assert_eq!(Settings::parse(&settings.serialize()).pads, settings.pads);
        assert!(parse_pads("2,0,7,3,4,8,5,1,-", true).is_none());
    }
    #[test]
    fn scenario_preferences_round_trip_by_id() {
        let mut settings = Settings::default();
        settings.scenario = "exemple.aurore".into();
        settings.pads[5] = Some(settings.scenario.clone());
        settings.fades.insert("exemple.aurore".into(), 80);
        let restored = Settings::parse(&settings.serialize());
        assert_eq!(restored.scenario, settings.scenario);
        assert_eq!(restored.pads, settings.pads);
        assert_eq!(restored.fades, settings.fades);
    }

    #[test]
    fn ambient_settings_survive_restart_and_default_for_older_profiles() {
        let old = Settings::parse("intensity 0.5");
        assert_eq!(old.ambient_mode, AmbientMode::Fixed);
        assert_eq!(old.ambient_fixed, 1.0);
        let cue = Tableau {
            ambient_mode: AmbientMode::Sound,
            ambient_fixed: 0.35,
            ambient_sound: AmbientSound { sensitivity: 0.7, min: 0.2, max: 0.85 },
            ..Tableau::default()
        };
        let settings = Settings { tableaux: vec![cue], ..Default::default() };
        let restored = Settings::parse(&settings.serialize());
        assert_eq!(restored.ambient_mode, AmbientMode::Sound);
        assert_eq!(restored.ambient_fixed, 0.35);
        assert_eq!(restored.ambient_sound.sensitivity, 0.7);
        assert_eq!(restored.ambient_sound.min, 0.2);
        assert_eq!(restored.ambient_sound.max, 0.85);
    }

    #[test]
    fn plan_and_independent_sources_survive_restart() {
        let mut s = Settings::default();
        s.enabled = [true, true, false];
        s.active = Some(1);
        s.endpoints[0] = "DJ | café".into();
        s.endpoints[1] = "Casque".into();
        s.positions.insert("light|été".into(), (0.25, 0.75));
        s.keys[1] = None;
        s.pads.swap(0, 5);
        s.scenario = "lightshow.rotation-fixed".into();
        let id = s.scenario.clone();
        s.fades.insert(id, 80);
        s.rotation_background = [10, 20, 30];
        s.fixed_colors.insert("output/lamp".into(), crate::engine::FixedColor {
            enabled: false, hue: 270, saturation: 42, brightness: 17,
        });
        s.wave_direction = WaveDirection::BottomToTop;
        let r = Settings::parse(&s.serialize());
        assert_eq!(s.positions, r.positions);
        assert_eq!(s.endpoints, r.endpoints);
        assert_eq!(s.keys, r.keys);
        assert_eq!(r.active, Some(1));
        assert_eq!(r.scenario, s.scenario);
        assert_eq!(r.pads, s.pads);
        assert_eq!(r.fades, s.fades);
        assert_eq!(r.rotation_background, s.rotation_background);
        let color = r.fixed_colors["output/lamp"];
        assert_eq!((color.enabled, color.hue, color.saturation, color.brightness), (false, 270, 42, 17));
        assert_eq!(r.wave_direction, s.wave_direction);
    }
}
