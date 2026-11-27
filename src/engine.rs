//! Light rendering shared by the preview and Entertainment output.
//! A beat is a continuous position (1.5 is half way through the second beat).
//! Wall time is monotonic, in seconds, independent of the musical clock.

use crate::scenarios::{Background, Scenario};
use std::{cmp::Ordering, sync::Arc};

pub type Rgb = [u8; 3];
pub const PALETTES: &[((&str, &str), &[Rgb])] = &[
    (
        ("Neon", "Néon"),
        &[
            [0, 227, 212],
            [244, 39, 131],
            [111, 69, 255],
            [255, 176, 42],
        ],
    ),
    (
        ("Solar", "Solaire"),
        &[[255, 78, 15], [255, 188, 32], [238, 37, 72], [255, 122, 54]],
    ),
    (
        ("Aurora", "Boréale"),
        &[
            [20, 236, 182],
            [50, 107, 255],
            [182, 81, 249],
            [64, 214, 255],
        ],
    ),
    (
        ("Velvet", "Velours"),
        &[
            [155, 51, 255],
            [238, 37, 130],
            [76, 50, 215],
            [255, 120, 160],
        ],
    ),
];

#[derive(Debug, Clone, PartialEq)]
pub struct Lamp {
    /// Stable scene key composed of the output instance and its local fixture ID.
    pub id: String,
    pub name: String,
    pub x: f32,
    pub y: f32,
}

pub const DEFAULT_FADE: u8 = 50;
pub const MIN_FADE: u8 = 10;
pub const MAX_FADE: u8 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropKind {
    White,
    Black,
    Mono,
    Chosen,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum WaveDirection {
    #[default]
    LeftToRight,
    RightToLeft,
    TopToBottom,
    BottomToTop,
}

impl WaveDirection {
    pub const ALL: [Self; 4] = [
        Self::LeftToRight,
        Self::RightToLeft,
        Self::TopToBottom,
        Self::BottomToTop,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::LeftToRight => tr!("Left → right", "Gauche → droite"),
            Self::RightToLeft => tr!("Right → left", "Droite → gauche"),
            Self::TopToBottom => tr!("Top → bottom", "Haut → bas"),
            Self::BottomToTop => tr!("Bottom → top", "Bas → haut"),
        }
    }

    fn position(self, lamp: &Lamp) -> f32 {
        match self {
            Self::LeftToRight => coordinate(lamp.x),
            Self::RightToLeft => 1.0 - coordinate(lamp.x),
            Self::TopToBottom => coordinate(lamp.y),
            Self::BottomToTop => 1.0 - coordinate(lamp.y),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct HeldDrop {
    kind: DropKind,
    color: Rgb,
    updated_at: f64,
    phase: f64,
}

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct FixedColor {
    pub enabled: bool,
    pub hue: u16,
    pub saturation: u8,
    pub brightness: u8,
}

impl Default for FixedColor {
    fn default() -> Self {
        Self { enabled: true, hue: 0, saturation: 100, brightness: 100 }
    }
}

impl FixedColor {
    pub fn rgb(self) -> Rgb {
        let h = f32::from(self.hue % 360) / 60.;
        let s = f32::from(self.saturation.min(100)) / 100.;
        let v = f32::from(self.brightness.min(100)) / 100.;
        let chroma = v * s;
        let x = chroma * (1. - (h % 2. - 1.).abs());
        let channels = match h as u8 {
            0 => [chroma, x, 0.], 1 => [x, chroma, 0.], 2 => [0., chroma, x],
            3 => [0., x, chroma], 4 => [x, 0., chroma], _ => [chroma, 0., x],
        };
        channels.map(|c| ((c + v - chroma) * 255.).round() as u8)
    }
}

#[derive(Debug, Clone)]
pub struct Engine {
    pub scenario: Arc<Scenario>,
    pub spot: Option<(f32, f32, f32)>, // x, y, rapport largeur/hauteur du plan
    pub spot_color: Rgb,
    pub spot_isolated: bool,
    pub spot_radius: f32, // fraction of the layout's shorter side
    pub palette: usize,
    /// Saturation control. At zero all palette colors become white.
    pub intensity: f32,
    pub chosen: Rgb,
    pub rotation_background: Rgb,
    pub fixed_colors: Arc<std::collections::BTreeMap<String, FixedColor>>,
    pub fixed_hold: Arc<std::collections::BTreeMap<String, Rgb>>,
    pub fade: u8,
    pub wave_direction: WaveDirection,
    wave_starts: Vec<(f64, i64)>,
    held: Vec<HeldDrop>,
    white_release_beat: Option<f64>,
}

impl Engine {
    pub fn new(scenario: Arc<Scenario>) -> Self {
        Self {
            scenario,
            spot: None,
            spot_color: [255; 3],
            spot_isolated: false,
            spot_radius: Self::DEFAULT_SPOT_RADIUS,
            palette: 0,
            intensity: 1.0,
            chosen: [255, 70, 30],
            fixed_colors: Default::default(), fixed_hold: Default::default(),
            rotation_background: [32, 80, 180],
            fade: DEFAULT_FADE,
            wave_direction: WaveDirection::default(),
            wave_starts: Vec::new(),
            held: Vec::with_capacity(4),
            white_release_beat: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum AmbientMode {
    #[default]
    Fixed,
    Sound,
}

#[derive(Clone, Copy, Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct AmbientSound {
    pub sensitivity: f32,
    pub min: f32,
    pub max: f32,
}

impl Default for AmbientSound {
    fn default() -> Self {
        Self {
            sensitivity: 0.5,
            min: 0.,
            max: 1.,
        }
    }
}

impl AmbientSound {
    pub fn brightness(self, level: f32, smoothed: &mut Option<f32>, elapsed: f32) -> f32 {
        // Expand low RMS levels and smooth the envelope independently of the UI tick rate.
        let target = level.clamp(0., 1.).sqrt();
        let time_constant = 0.65 * (1. - self.sensitivity).powi(2);
        let value = match *smoothed {
            Some(previous) if time_constant > 0. => {
                let weight = -(-elapsed.max(0.) / time_constant).exp_m1();
                previous + (target - previous) * weight
            }
            _ => target,
        };
        *smoothed = Some(value);
        self.min + (self.max - self.min) * value
    }
}

fn coordinate(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.5
    }
}

pub(crate) fn mix(left: Rgb, right: Rgb, fraction: f32) -> Rgb {
    std::array::from_fn(|i| {
        (left[i] as f32 + fraction * (right[i] as f32 - left[i] as f32)).round() as u8
    })
}

// Repeatable random bits per device and beat. Reordering the device list or
// rendering the same beat twice does not consume any random state.
fn auto_random(id: &str, beat: i64) -> u64 {
    let seed = id.bytes().fold(0xcbf29ce484222325u64, |acc, byte| {
        (acc ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    });
    let mut value = seed.wrapping_add((beat as u64).wrapping_mul(0x9e3779b97f4a7c15));
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    value ^ (value >> 31)
}

impl Engine {
    pub const DEFAULT_SPOT_RADIUS: f32 = 0.60;
    const WAVE_TRAVEL: f64 = 2.0;
    const WAVE_PERIOD: f64 = 3.0;

    pub fn clear_wave_starts(&mut self) {
        self.wave_starts.clear();
    }

    fn wave_phase(&self, beat: f64) -> (f64, i64) {
        let index = self.wave_starts.partition_point(|&(start, _)| start <= beat);
        let (anchor, sequence) = if index == 0 {
            (0.0, 0)
        } else {
            self.wave_starts[index - 1]
        };
        let elapsed = beat - anchor;
        let cycles = (elapsed / Self::WAVE_PERIOD).floor();
        (anchor + cycles * Self::WAVE_PERIOD, sequence + cycles as i64)
    }

    pub fn trigger_wave(&mut self, beat: f64) {
        // Keep the wave already reaching the farthest lamp and every queued start.
        let oldest = self.wave_starts.partition_point(|&(start, _)| {
            start <= beat - Self::WAVE_TRAVEL
        });
        self.wave_starts.drain(..oldest.saturating_sub(1));
        let (current_start, sequence) = self.wave_phase(beat);
        let spacing = if self.scenario.renderer.has_black_background() {
            1.0 + self.fade_beats() + 0.1
        } else {
            self.fade_beats()
        };
        let (previous_start, previous_sequence) = match self.wave_starts.last() {
            Some(&(start, sequence)) if start > beat => (start, sequence),
            _ => {
                if self.wave_starts.last().map(|&(start, _)| start) != Some(current_start) {
                    self.wave_starts.push((current_start, sequence));
                }
                (current_start, sequence)
            }
        };
        self.wave_starts.push((beat.max(previous_start + spacing), previous_sequence + 1));
    }

    pub fn fade_beats(&self) -> f64 {
        f64::from(self.fade) / 100.0
    }

    fn progress(&self, phase: f64) -> f32 {
        let duration = self.fade_beats();
        ((phase.fract() - (1.0 - duration)) / duration).clamp(0.0, 1.0) as f32
    }

    fn colors(&self) -> Vec<Rgb> {
        let intensity = coordinate(self.intensity);
        PALETTES[self.palette].1.iter().map(|&color| mix([255; 3], color, intensity)).collect()
    }

    pub fn rotation(&self, lamps: &[Lamp], beat: f64, background: Background) -> Vec<Rgb> {
        if lamps.is_empty() { return Vec::new(); }
        let colors = self.colors();
        let step = beat.floor() as i64;
        let mut result = vec![[0; 3]; lamps.len()];
        // Screen Y grows downward. Increasing atan2 thus moves clockwise.
        let angle =
            |lamp: &Lamp| (coordinate(lamp.y) - 0.5).atan2(coordinate(lamp.x) - 0.5);
        let mut order: Vec<_> = (0..lamps.len()).collect();
        order.sort_unstable_by(|&a, &b| {
            angle(&lamps[a])
                .partial_cmp(&angle(&lamps[b]))
                .unwrap_or(Ordering::Equal)
                .then_with(|| lamps[a].id.cmp(&lamps[b].id))
        });
        let count = order.len();
        let shift = step.rem_euclid(count as i64) as usize;
        let progress = self.progress(beat.rem_euclid(1.0));
        for (rank, &output) in order.iter().enumerate() {
            let origin = (rank + count - shift) % count;
            let color_at = |offset: usize| {
                let slot = (origin + count - offset) % count;
                match background {
                    Background::Palette if count == 1 => {
                        let i = step.rem_euclid(colors.len() as i64) as usize;
                        colors[(i + offset) % colors.len()]
                    }
                    Background::Palette => colors[slot % colors.len()],
                    _ if slot == 0 => colors[0],
                    Background::Fixed => self.rotation_background,
                    _ => [0; 3],
                }
            };
            result[output] = mix(color_at(0), color_at(1), progress);
        }
        result
    }

    pub fn wave(&self, lamps: &[Lamp], beat: f64, black: bool) -> Vec<Rgb> {
        let colors = self.colors();
        let mut result = vec![[0; 3]; lamps.len()];
        for (lamp, output) in lamps.iter().zip(&mut result) {
            let arrival_beat = beat - Self::WAVE_TRAVEL * f64::from(self.wave_direction.position(lamp));
            let (start, sequence) = self.wave_phase(arrival_beat);
            let i = sequence.rem_euclid(colors.len() as i64) as usize;
            let local = arrival_beat - start;
            if black {
                let ramp = self.fade_beats();
                let level = (local.min(1.0 + ramp - local) / ramp).clamp(0.0, 1.0);
                *output = mix([0; 3], colors[i], level as f32);
            } else {
                let progress = (local / self.fade_beats()).min(1.0) as f32;
                let previous = (i + colors.len() - 1) % colors.len();
                *output = mix(colors[previous], colors[i], progress);
            }
        }
        result
    }

    pub fn blink(&self, lamps: &[Lamp], beat: f64, darkness: f32) -> Vec<Rgb> {
        let colors = self.colors();
        let step = beat.floor() as i64;
        let mut result = vec![[0; 3]; lamps.len()];
        for (lamp, output) in lamps.iter().zip(&mut result) {
            let random = auto_random(&lamp.id, step);
            let color = colors[(random % colors.len() as u64) as usize];
            let brightness = if (random >> 56) < 43 {
                0.55 + 0.25 * ((random >> 48) & 0xff) as f32 / 255.0
            } else {
                1.0
            };
            *output = mix(mix([0; 3], color, brightness), [0; 3], darkness);
        }
        result
    }

    #[cfg(test)]
    pub fn background(&self, lamps: &[Lamp], beat: f64) -> Vec<Rgb> {
        self.scenario.render(self, lamps, beat, None, 0.0)
    }

    pub fn press(&mut self, kind: DropKind, reference: Rgb, now: f64) {
        if self.held.iter().any(|drop| drop.kind == kind) {
            return;
        }
        self.white_release_beat = None;
        let color = match kind {
            DropKind::White => [255; 3],
            DropKind::Black => [0; 3],
            DropKind::Mono => reference,
            DropKind::Chosen => self.chosen,
        };
        self.held.push(HeldDrop {
            kind,
            color,
            updated_at: now,
            phase: 0.0,
        });
    }

    pub fn release(&mut self, kind: DropKind, beat: f64) {
        if kind == DropKind::White
            && self.scenario.renderer.has_black_background()
            && self.active_drop() == Some(kind)
            && self.held.len() == 1
        {
            self.white_release_beat = Some(beat.floor());
        }
        self.held.retain(|drop| drop.kind != kind);
    }

    pub fn active_drop(&self) -> Option<DropKind> {
        self.held.last().map(|drop| drop.kind)
    }

    pub fn apply_drop(&mut self, output: &mut [Rgb], beat: f64, now: f64, bpm: f64) {
        for drop in &mut self.held {
            let elapsed = (now - drop.updated_at).max(0.0);
            drop.phase = (drop.phase + elapsed * bpm / 60.0).rem_euclid(1.0);
            drop.updated_at = now;
        }
        if let Some(drop) = self.held.last() {
            if drop.phase < 0.5 {
                output.fill(drop.color);
            } else if drop.kind != DropKind::Black {
                output.fill([0; 3]);
            }
        } else if self.white_release_beat == Some(beat.floor()) {
            output.fill([0; 3]);
        } else {
            self.white_release_beat = None;
        }
    }

    pub fn apply_spot(&self, lamps: &[Lamp], output: &mut [Rgb]) {
        let Some((x, y, aspect)) = self.spot else { return };
        let sigma = self.spot_radius / 3.0;
        for (lamp, color) in lamps.iter().zip(output) {
            let dx = (coordinate(lamp.x) - x) * aspect.max(1.0) / sigma;
            let dy = (coordinate(lamp.y) - y) * aspect.recip().max(1.0) / sigma;
            let strength = (-0.5 * (dx * dx + dy * dy)).exp();
            let spot = mix([0; 3], self.spot_color, strength);
            for (channel, added) in color.iter_mut().zip(spot) {
                *channel = if self.spot_isolated { added } else { channel.saturating_add(added) };
            }
        }
    }
    #[cfg(test)]
    pub fn render(&mut self, lamps: &[Lamp], beat: f64, now: f64) -> Vec<Rgb> {
        let mut output = self.background(lamps, beat);
        self.apply_drop(&mut output, beat, now, 120.0);
        output
    }
}

#[cfg(test)]
impl Default for Engine {
    fn default() -> Self {
        Self::new(crate::scenarios::Library::default().scenarios[0].clone())
    }
}

#[cfg(test)]
impl Engine {
    pub fn select_fixture(&mut self, id: &str) {
        let library = crate::scenarios::Library::default();
        self.scenario = library.scenarios[library.index(id).unwrap()].clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room() -> Vec<Lamp> {
        [
            ("S", 0.5, 0.9),
            ("E", 0.9, 0.5),
            ("N", 0.5, 0.1),
            ("W", 0.1, 0.5),
        ]
        .into_iter()
        .map(|(id, x, y)| Lamp {
            id: id.into(),
            name: id.into(),
            x,
            y,
        })
        .collect()
    }

    #[test]
    fn ambient_sound_smooths_transitions_and_respects_limits() {
        let slow = AmbientSound {
            sensitivity: 0.,
            min: 0.2,
            max: 0.8,
        };
        let fast = AmbientSound { sensitivity: 1., ..slow };
        let mut level = None;
        assert_eq!(slow.brightness(0., &mut level, 0.), slow.min);
        let rising = slow.brightness(1., &mut level, 0.1);
        assert!(rising > slow.min && rising < slow.max);
        assert!(slow.brightness(0., &mut level, 0.1) < rising);
        assert_eq!(fast.brightness(1., &mut level, 0.1), fast.max);
        assert_eq!(fast.brightness(0., &mut level, 0.1), fast.min);
        let mut two_ticks = Some(0.);
        slow.brightness(1., &mut two_ticks, 0.05);
        assert!((slow.brightness(1., &mut two_ticks, 0.05) - rising).abs() < 1e-6);
    }

    #[test]
    fn wave_direction_follows_coordinates_for_both_wave_effects() {
        let lamps = room();
        let mut engine = Engine::default();
        for effect in ["lightshow.wave", "lightshow.wave-off"] {
            engine.select_fixture(effect);
            engine.wave_direction = WaveDirection::LeftToRight;
            let horizontal = engine.background(&lamps, 0.7);
            assert_ne!(horizontal[1], horizontal[3]);
            for (direction, order) in [
                (WaveDirection::RightToLeft, [0, 3, 2, 1]),
                (WaveDirection::TopToBottom, [1, 0, 3, 2]),
                (WaveDirection::BottomToTop, [3, 0, 1, 2]),
            ] {
                engine.wave_direction = direction;
                assert_eq!(
                    engine.background(&lamps, 0.7),
                    order.map(|i| horizontal[i])
                );
            }
        }
    }

    #[test]
    fn rotation_moves_clockwise_in_plan_order_and_wraps() {
        let mut engine = Engine::default();
        let lamps = room();
        let a = engine.render(&lamps, -1.0, 0.0);
        let b = engine.render(&lamps, 0.0, 1.0);
        assert_eq!(b, vec![a[1], a[2], a[3], a[0]]);
        assert_eq!(b, engine.render(&lamps, 4.0, 2.0));
        let next = engine.render(&lamps, 5.0, 2.0);
        assert_eq!(
            engine.render(&lamps, 4.75, 2.0)[0],
            mix(b[0], next[0], 0.5)
        );
    }

    #[test]
    fn rotation_passes_the_same_color_over_black_or_a_fixed_background() {
        let mut engine = Engine::default();
        let lamps = room();
        let color = PALETTES[0].1[0];
        for (effect, background) in [
            ("lightshow.rotation-off", [0; 3]),
            ("lightshow.rotation-fixed", engine.rotation_background),
        ] {
            engine.select_fixture(effect);
            let at_north = engine.background(&lamps, 0.0);
            let at_east = engine.background(&lamps, 1.0);
            assert_eq!(at_north, vec![background, background, color, background]);
            assert_eq!(at_east, vec![background, color, background, background]);
            let halfway = mix(background, color, 0.5);
            assert_eq!(
                engine.background(&lamps, 0.75),
                vec![background, halfway, halfway, background]
            );
        }
    }

    #[test]
    fn wave_can_leave_darkness_or_hold_the_last_color() {
        let mut engine = Engine::default();
        let mut lamps = room();
        lamps[3].x = 0.0;
        lamps[1].x = 1.0;
        let colors = PALETTES[0].1;
        engine.select_fixture("lightshow.wave-off");
        assert_eq!(
            engine.background(&lamps, 0.25)[3],
            mix([0; 3], colors[0], 0.5)
        );
        assert_eq!(engine.background(&lamps, 0.5)[1], [0; 3]);
        assert_eq!(engine.background(&lamps, 2.5)[1], colors[0]);
        assert_eq!(engine.background(&lamps, 2.5)[3], [0; 3]);
        engine.select_fixture("lightshow.wave");
        assert_eq!(engine.background(&lamps, 0.5)[1], colors[3]);
        assert_eq!(engine.background(&lamps, 2.5)[3], colors[0]);
        assert_eq!(engine.background(&lamps, 2.5)[1], colors[0]);
    }

    #[test]
    fn f1_hold_overrides_then_restores_background_on_next_beat() {
        let mut engine = Engine::default();
        engine.select_fixture("lightshow.rotation-off");
        let lamps = room();
        let before = engine.render(&lamps, 3.0, 1.0);
        engine.press(DropKind::White, before[0], 1.0);
        assert_eq!(engine.render(&lamps, 3.0, 1.01), vec![[255; 3]; 4]);
        engine.press(DropKind::White, before[0], 1.24); // OS repeat
        assert_eq!(engine.render(&lamps, 4.0, 1.3), vec![[0; 3]; 4]);
        engine.release(DropKind::White, 4.25);
        assert_eq!(engine.render(&lamps, 4.99, 1.49), vec![[0; 3]; 4]);
        let after = engine.render(&lamps, 5.0, 1.5);
        assert_ne!(before, after);
        assert_eq!(after, engine.background(&lamps, 5.0));
    }

    #[test]
    fn mono_and_chosen_capture_colors_and_black_reveals_live_background() {
        let mut engine = Engine::default();
        let lamps = room();
        let reference = engine.background(&lamps, 0.0)[0];
        engine.press(DropKind::Mono, reference, 0.0);
        assert_eq!(engine.render(&lamps, 2.0, 1.1), vec![reference; 4]);
        let chosen = engine.chosen;
        engine.press(DropKind::Chosen, reference, 1.2);
        engine.chosen = [1, 2, 3];
        assert_eq!(engine.render(&lamps, 3.0, 1.3), vec![chosen; 4]);
        engine.release(DropKind::Mono, 3.0);
        assert_eq!(engine.active_drop(), Some(DropKind::Chosen));
        engine.release(DropKind::Chosen, 3.0);
        engine.press(DropKind::Black, reference, 2.0);
        assert_eq!(engine.render(&lamps, 3.0, 2.01), vec![[0; 3]; 4]);
        assert_eq!(
            engine.render(&lamps, 4.0, 2.3),
            engine.background(&lamps, 4.0)
        );
    }

    #[test]
    fn wave_crosses_room_and_auto_holds_until_next_beat() {
        let mut engine = Engine::default();
        let lamps = room();
        engine.select_fixture("lightshow.wave");
        let left = engine.render(&lamps, 1.25, 0.0)[3];
        let right = engine.render(&lamps, 1.25 + 1.6, 0.0)[1];
        assert_eq!(left, right);
        engine.select_fixture("lightshow.auto");
        let frame = engine.render(&lamps, 12.0, 0.0);
        assert_eq!(frame, engine.render(&lamps, 12.999, 53.0));
        assert_ne!(frame, engine.render(&lamps, 13.0, 53.0));
        engine.intensity = 0.0;
        assert_eq!(engine.render(&lamps, 12.1, 0.1), vec![[255; 3]; 4]);
    }

    #[test]
    fn auto_blink_dims_individual_lamps_for_one_beat() {
        let mut engine = Engine::default();
        engine.select_fixture("lightshow.auto");
        engine.intensity = 0.0; // All palette colors are white.
        let lamps = room();
        assert!((0..64).any(|beat| {
            let beat = f64::from(beat);
            let colors = engine.background(&lamps, beat);
            let next = engine.background(&lamps, beat + 1.0);
            colors.contains(&[255; 3])
                && colors.iter().zip(next).any(|(color, next)| {
                    (140..=204).contains(&color[0]) && next == [255; 3]
                })
                && colors == engine.background(&lamps, beat + 0.9)
        }));
    }
}
