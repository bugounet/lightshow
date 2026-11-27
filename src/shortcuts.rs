use crate::ui_model::{Action, View};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Chord {
    pub key: u8,
    pub mods: u8, // Win32 MOD_ALT, MOD_CONTROL, MOD_SHIFT and MOD_WIN.
}
impl Chord {
    pub fn valid(self) -> bool {
        self.mods < 16
            && (8..=254).contains(&self.key)
            && !matches!(self.key, 16..=18 | 27 | 91 | 92 | 160..=165)
    }
    pub fn label(self) -> String {
        let mut parts = Vec::new();
        for (mask, name) in [
            (2, "Ctrl"),
            (1, "Alt"),
            (4, tr!("Shift", "Maj")),
            (8, "Win"),
        ] {
            if self.mods & mask != 0 {
                parts.push(name.to_owned());
            }
        }
        parts.push(match self.key {
            96..=105 => format!("{} {}", tr!("Num", "Pavé"), self.key - 96),
            112..=135 => format!("F{}", self.key - 111),
            9 => "Tab".into(),
            32 => tr!("Space", "Espace").into(),
            33 => "PgUp".into(),
            34 => "PgDn".into(),
            37 => "←".into(),
            38 => "↑".into(),
            39 => "→".into(),
            40 => "↓".into(),
            48..=57 | 65..=90 => char::from(self.key).to_string(),
            key => {
                #[link(name = "user32")]
                unsafe extern "system" {
                    fn MapVirtualKeyW(code: u32, kind: u32) -> u32;
                    fn GetKeyNameTextW(param: i32, name: *mut u16, size: i32) -> i32;
                }
                let mut buf = [0u16; 64];
                let scan = unsafe { MapVirtualKeyW(key.into(), 4) };
                let param = ((scan & 255) << 16) | (u32::from(scan > 255) << 24);
                let n = unsafe { GetKeyNameTextW(param as i32, buf.as_mut_ptr(), 64) };
                if n > 0 {
                    String::from_utf16_lossy(&buf[..n as usize])
                } else {
                    format!("VK {key:02X}")
                }
            }
        });
        parts.join(" + ")
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Command {
    Drop(u8),
    Pad(u8),
    PaletteSlot(u8),
    BrightnessMode,
    NextAudio,
    SpotIsolate,
    IntensityDown,
    IntensityUp,
    BrightnessDown,
    BrightnessUp,
    MinDown,
    MinUp,
    MaxDown,
    MaxUp,
    SensitivityDown,
    SensitivityUp,
    FadeDown,
    FadeUp,
    NextSource,
    Manual,
    Rekordbox,
    Spotify,
    Mic,
    BpmDown,
    BpmUp,
    Spot,
    SpotColor,
    SpotSmaller,
    SpotLarger,
    NextCue,
    PrevCue,
    CueList,
    PrevPalette,
    NextPalette,
}
pub type Bindings = Vec<(Command, Option<Chord>)>;
pub fn group(index: usize) -> Vec<Command> {
    use Command::*;
    match index {
        0 => (0..9).map(Pad).collect(),
        1 => (0..4).map(Drop).collect(),
        2 => vec![
            IntensityDown,
            IntensityUp,
            BrightnessDown,
            BrightnessUp,
            MinDown,
            MinUp,
            MaxDown,
            MaxUp,
            SensitivityDown,
            SensitivityUp,
            FadeDown,
            FadeUp,
            BrightnessMode,
        ],
        3 => vec![
            NextSource, Manual, Rekordbox, Spotify, Mic, BpmDown, BpmUp, NextAudio,
        ],
        4 => vec![Spot, SpotColor, SpotSmaller, SpotLarger, SpotIsolate],
        _ => vec![
            NextCue,
            PrevCue,
            CueList,
            PrevPalette,
            NextPalette,
            PaletteSlot(0),
            PaletteSlot(1),
            PaletteSlot(2),
            PaletteSlot(3),
        ],
    }
}
impl Command {
    pub fn global(self) -> bool {
        matches!(self, Self::Pad(_) | Self::Drop(_))
    }
    pub fn repeats(self) -> bool {
        use Command::*;
        matches!(
            self,
            IntensityDown
                | IntensityUp
                | BrightnessDown
                | BrightnessUp
                | MinDown
                | MinUp
                | MaxDown
                | MaxUp
                | SensitivityDown
                | SensitivityUp
                | FadeDown
                | FadeUp
                | BpmDown
                | BpmUp
                | SpotSmaller
                | SpotLarger
        )
    }
    pub fn accepts(self, chord: Chord) -> bool {
        chord.valid() || self == Self::SpotIsolate && chord == (Chord { key: 16, mods: 0 })
    }
    pub fn label(self) -> String {
        match self {
            Self::BrightnessMode => {
                tr!("Fixed / audio brightness", "Luminosité fixe / audio").into()
            }
            Self::NextAudio => tr!(
                "Cycle reactive audio source",
                "Changer de source de réaction audio"
            )
            .into(),
            Self::SpotIsolate => tr!("Isolate spot (hold)", "Isoler le spot (maintenir)").into(),
            Self::Pad(i) => format!("Pad {}", i + 1),
            Self::PaletteSlot(i) => format!("Palette {}", i + 1),
            Self::Drop(i) => format!(
                "Drop {}",
                [
                    tr!("White", "blanc"),
                    tr!("Black", "noir"),
                    "monochrome",
                    tr!("Custom color", "couleur choisie")
                ][i as usize]
            ),
            Self::IntensityDown => tr!("Color intensity −", "Intensité couleur −").into(),
            Self::IntensityUp => tr!("Color intensity +", "Intensité couleur +").into(),
            Self::BrightnessDown => tr!("Fixed brightness −", "Luminosité fixe −").into(),
            Self::BrightnessUp => tr!("Fixed brightness +", "Luminosité fixe +").into(),
            Self::MinDown => tr!("Minimum brightness −", "Luminosité min. −").into(),
            Self::MinUp => tr!("Minimum brightness +", "Luminosité min. +").into(),
            Self::MaxDown => tr!("Maximum brightness −", "Luminosité max. −").into(),
            Self::MaxUp => tr!("Maximum brightness +", "Luminosité max. +").into(),
            Self::SensitivityDown => tr!("Audio sensitivity −", "Sensibilité audio −").into(),
            Self::SensitivityUp => tr!("Audio sensitivity +", "Sensibilité audio +").into(),
            Self::FadeDown => tr!("Fade −", "Fondu −").into(),
            Self::FadeUp => tr!("Fade +", "Fondu +").into(),
            Self::NextSource => tr!("Cycle tempo source", "Changer de source de tempo").into(),
            Self::Manual => tr!("Manual tempo", "Tempo manuel").into(),
            Self::Rekordbox => tr!("Use rekordbox", "Utiliser rekordbox").into(),
            Self::Spotify => tr!("Use Spotify", "Utiliser Spotify").into(),
            Self::Mic => tr!("Use microphone", "Utiliser le micro").into(),
            Self::BpmDown => tr!("Manual BPM −", "BPM manuel −").into(),
            Self::BpmUp => tr!("Manual BPM +", "BPM manuel +").into(),
            Self::Spot => tr!("Manual spot on/off", "Activer / couper le spot").into(),
            Self::SpotColor => tr!("Next spot color", "Couleur suivante du spot").into(),
            Self::SpotSmaller => tr!("Smaller spot", "Réduire le spot").into(),
            Self::SpotLarger => tr!("Larger spot", "Agrandir le spot").into(),
            Self::NextCue => tr!(
                "Next cue (hold for list)",
                "Tableau suivant (maintenir pour la liste)"
            )
            .into(),
            Self::PrevCue => tr!("Previous cue", "Tableau précédent").into(),
            Self::CueList => tr!("Choose cue", "Choisir un tableau").into(),
            Self::PrevPalette => tr!("Previous palette", "Palette précédente").into(),
            Self::NextPalette => tr!("Next palette", "Palette suivante").into(),
        }
    }
    pub fn action(self, v: &View) -> Option<Action> {
        const STEP: f32 = 0.05;
        Some(match self {
            Self::Pad(_) | Self::Drop(_) | Self::CueList | Self::SpotIsolate => return None,
            Self::BrightnessMode => Action::AmbientMode(match v.ambient_mode {
                crate::engine::AmbientMode::Fixed => crate::engine::AmbientMode::Sound,
                crate::engine::AmbientMode::Sound => crate::engine::AmbientMode::Fixed,
            }),
            Self::NextAudio => Action::AudioSource(next_source(v, v.audio)),
            Self::Rekordbox if !v.sources[0].enabled => return None,
            Self::Spotify if !v.sources[1].enabled => return None,
            Self::Mic if !v.sources[2].enabled => return None,
            Self::IntensityDown => Action::Intensity(v.intensity - STEP),
            Self::IntensityUp => Action::Intensity(v.intensity + STEP),
            Self::BrightnessDown => Action::AmbientFixed(v.ambient_fixed - STEP),
            Self::BrightnessUp => Action::AmbientFixed(v.ambient_fixed + STEP),
            Self::MinDown => Action::AmbientMin(v.ambient_sound.min - STEP),
            Self::MinUp => Action::AmbientMin(v.ambient_sound.min + STEP),
            Self::MaxDown => Action::AmbientMax(v.ambient_sound.max - STEP),
            Self::MaxUp => Action::AmbientMax(v.ambient_sound.max + STEP),
            Self::SensitivityDown => Action::AmbientSensitivity(v.ambient_sound.sensitivity - STEP),
            Self::SensitivityUp => Action::AmbientSensitivity(v.ambient_sound.sensitivity + STEP),
            Self::FadeDown => Action::Fade(v.fade.saturating_sub(10)),
            Self::FadeUp => Action::Fade(v.fade.saturating_add(10)),
            Self::NextSource => Action::ActiveSource(next_source(v, v.active_source)),
            Self::Manual => Action::ActiveSource(None),
            Self::Rekordbox => Action::ActiveSource(Some(0)),
            Self::Spotify => Action::ActiveSource(Some(1)),
            Self::Mic => Action::ActiveSource(Some(2)),
            Self::BpmDown => Action::ManualBpm(v.manual_bpm - 1.),
            Self::BpmUp => Action::ManualBpm(v.manual_bpm + 1.),
            Self::Spot => Action::ToggleSpot,
            Self::SpotColor => Action::SpotWheel(1, false),
            Self::SpotSmaller => Action::SpotWheel(-1, true),
            Self::SpotLarger => Action::SpotWheel(1, true),
            Self::NextCue => Action::NextTableau,
            Self::PaletteSlot(i) => Action::Palette(usize::from(i)),
            Self::PrevCue => Action::SelectTableau(v.current.saturating_sub(1)),
            Self::PrevPalette => {
                Action::Palette((v.palette + v.palettes.len() - 1) % v.palettes.len())
            }
            Self::NextPalette => Action::Palette((v.palette + 1) % v.palettes.len()),
        })
    }
    pub fn binding(self, overrides: &Bindings, legacy: [Option<u8>; 4]) -> Option<Chord> {
        if let Some((_, value)) = overrides.iter().find(|(cmd, _)| *cmd == self) {
            return *value;
        }
        let (key, mods) = match self {
            Self::Drop(i) => (111 + legacy[i as usize]?, 0),
            Self::Pad(i) => (97 + i, 0),
            Self::PaletteSlot(i) => (49 + i, 0),
            Self::IntensityDown => (37, 2),
            Self::IntensityUp => (39, 2),
            Self::BrightnessDown => (40, 2),
            Self::BrightnessUp => (38, 2),
            Self::MinDown => (40, 4),
            Self::MinUp => (38, 4),
            Self::MaxDown => (40, 6),
            Self::MaxUp => (38, 6),
            Self::SensitivityDown => (37, 4),
            Self::SensitivityUp => (39, 4),
            Self::FadeDown => (37, 6),
            Self::FadeUp => (39, 6),
            Self::BrightnessMode => (66, 2),
            Self::NextSource => (83, 2),
            Self::NextAudio => (83, 6),
            Self::Manual => (48, 2),
            Self::Rekordbox => (49, 2),
            Self::Spotify => (50, 2),
            Self::Mic => (51, 2),
            Self::BpmDown => (40, 1),
            Self::BpmUp => (38, 1),
            Self::Spot => (32, 0),
            Self::SpotIsolate => (16, 0),
            Self::SpotColor => (67, 4),
            Self::SpotSmaller => (37, 1),
            Self::SpotLarger => (39, 1),
            Self::NextCue => (9, 0),
            Self::PrevCue => (8, 0),
            Self::CueList => (76, 0),
            Self::PrevPalette => (33, 0),
            Self::NextPalette => (34, 0),
        };
        Some(Chord { key, mods })
    }
}
fn next_source(v: &View, current: Option<usize>) -> Option<usize> {
    let start = current.unwrap_or(3);
    for offset in 1..=4 {
        let index = (start + offset) % 4;
        if index == 3 {
            return None;
        }
        if v.sources[index].enabled {
            return Some(index);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_distinct_and_usable() {
        let mut assigned = std::collections::BTreeSet::new();
        for cmd in (0..6).flat_map(group) {
            let chord = cmd
                .binding(&vec![], [Some(1), Some(2), Some(3), Some(4)])
                .unwrap();
            assert!(cmd.accepts(chord));
            assert!(
                assigned.insert((chord.key, chord.mods)),
                "duplicate for {cmd:?}"
            );
        }
    }

    #[test]
    fn live_commands_use_current_levels_and_enabled_sources() {
        let mut v = crate::initial(&crate::Settings::default(), &crate::Library::default());
        v.sources.iter_mut().for_each(|s| s.enabled = false);
        v.sources[2].enabled = true;
        v.active_source = None;
        assert!(matches!(
            Command::NextSource.action(&v),
            Some(Action::ActiveSource(Some(2)))
        ));
        v.active_source = Some(2);
        assert!(matches!(
            Command::NextSource.action(&v),
            Some(Action::ActiveSource(None))
        ));
        assert!(Command::Spotify.action(&v).is_none());
        v.intensity = 0.5;
        assert!(matches!(Command::IntensityUp.action(&v), Some(Action::Intensity(n)) if n == 0.55));
        v.palette = v.palettes.len() - 1;
        assert!(matches!(
            Command::NextPalette.action(&v),
            Some(Action::Palette(0))
        ));
    }
}
