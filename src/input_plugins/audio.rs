use super::{wasapi, Reading};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

const INPUT_RETRY: Duration = Duration::from_secs(3);

// Track attacks on fixed 10 ms windows independent of WASAPI packet sizes.
#[derive(Clone, Copy, Default)]
struct Band {
    previous: f32,
    level: f32,
    flux: f32,
}

impl Band {
    fn onset(&mut self, rms: f32) -> bool {
        // Positive changes relative to each band's own recent background.
        let flux = ((rms - self.previous) / self.level.max(0.0008)).max(0.);
        let onset = rms > 0.001 && flux > (self.flux * 3.).max(0.18);
        self.previous = rms;
        self.level += 0.035 * (rms - self.level);
        self.flux += 0.06 * (flux.min(2.) - self.flux);
        onset
    }
}

struct Detector {
    spotify: bool,
    window: u32,
    count: u32,
    energy: f32,
    attack_energy: [f32; 3],
    bands: [Band; 3],
    gain_reference: f32,
    tempo_hint: Option<f64>,
    onsets: VecDeque<[bool; 3]>,
    next_analysis: f64,
    tempo_candidate: Option<(f64, u8)>,
    recent_attacks: VecDeque<f64>,
    acceleration: Option<(f64, f64)>,
    quiet: f64,
    previous: f32,
    baseline: f32,
    elapsed: f64,
    step: f64,
    anchor: Option<f64>,
    last_attack: Option<f64>,
    intervals: VecDeque<f64>,
    period: Option<f64>,
    index: f64,
    level: f32,
    music_envelope: f32,
    music_reference: f32,
}
impl Detector {
    fn new(rate: f64, spotify: bool) -> Self {
        let window = (rate * 0.010).round().max(1.) as u32;
        Self {
            spotify,
            window,
            count: 0,
            energy: 0.,
            attack_energy: [0.; 3],
            bands: [Band::default(); 3],
            gain_reference: 0.,
            tempo_hint: None,
            onsets: VecDeque::with_capacity(800),
            next_analysis: 0.,
            tempo_candidate: None,
            recent_attacks: VecDeque::with_capacity(4),
            acceleration: None,
            quiet: 0.,
            previous: 0.,
            baseline: 0.,
            elapsed: 0.,
            step: f64::from(window) / rate,
            anchor: None,
            last_attack: None,
            intervals: VecDeque::new(),
            period: None,
            index: 0.,
            level: 0.,
            music_envelope: 0.,
            music_reference: 0.,
        }
    }
    fn frame(&mut self, energy: f32, attack_energy: [f32; 3]) {
        self.energy += energy;
        for (sum, energy) in self.attack_energy.iter_mut().zip(attack_energy) {
            *sum += energy;
        }
        self.count += 1;
        if self.count != self.window {
            return;
        }
        let rms = (self.energy / self.count as f32).sqrt();
        let bands = self.attack_energy.map(|e| (e / self.count as f32).sqrt());
        self.energy = 0.;
        self.attack_energy = [0.; 3];
        self.count = 0;
        self.elapsed += self.step;
        // Measure dynamics before Spotify's automatic gain. The envelope ignores
        // short dips, while the reference retains the recent louder passage.
        let weight = -(-self.step / 0.9).exp_m1() as f32;
        self.music_envelope += weight * (rms - self.music_envelope);
        let reference_time = if self.music_envelope > self.music_reference {
            0.45
        } else {
            20.0
        };
        let weight = -(-self.step / reference_time).exp_m1() as f32;
        self.music_reference += weight * (self.music_envelope - self.music_reference);
        if self.spotify && rms >= 0.001 {
            let response = if rms > self.gain_reference {
                0.12
            } else {
                0.004
            };
            self.gain_reference += response * (rms - self.gain_reference);
        }
        let gain = if self.spotify {
            (0.45 / self.gain_reference).clamp(1., 32.)
        } else {
            1.
        };
        self.level = (rms * gain).min(1.).max(self.level * 0.93);
        if rms < 0.001 {
            self.quiet += self.step;
        } else {
            if self.spotify && self.quiet >= 12. {
                self.clear_tempo();
            }
            self.quiet = 0.;
        }
        let t = self.elapsed - self.step * 0.5;
        if let (Some((base_period, confirmed_at)), Some(period)) = (self.acceleration, self.period)
        {
            if t - confirmed_at > period * 2.5 {
                self.set_live_period(t, base_period);
                self.acceleration = None;
            }
        }
        if self.spotify {
            let onsets = std::array::from_fn(|i| self.bands[i].onset(bands[i]) && rms >= 0.001);
            if self.onsets.len() == 800 {
                self.onsets.pop_front();
            }
            self.onsets.push_back(onsets);
            if onsets[0] || onsets[1] {
                self.track_acceleration(t);
            }
            if let Some(bpm) = self.tempo_hint {
                if self.anchor.is_none() && onsets.contains(&true) {
                    self.anchor = Some(t);
                    self.period = Some(60. / bpm);
                }
            } else if self.acceleration.is_none()
                && self.elapsed >= self.next_analysis
                && self.quiet < 0.15
            {
                self.next_analysis = self.elapsed + 0.4;
                self.analyze_periodicity(t);
            }
            return;
        }
        let envelope = rms;
        let rising = envelope > 0.009
            && envelope > self.baseline * 1.38
            && envelope - self.previous > (self.baseline * 0.16).max(0.003);
        self.previous = envelope;
        self.baseline += 0.055 * (envelope - self.baseline);
        if rising {
            self.track_acceleration(t);
            if self.acceleration.is_some() {
                self.last_attack = Some(t);
            } else {
                self.attack(t);
            }
        }
    }
    fn clear_tempo(&mut self) {
        self.intervals.clear();
        self.onsets.clear();
        self.recent_attacks.clear();
        self.acceleration = None;
        self.tempo_candidate = None;
        self.period = None;
        self.anchor = None;
        self.last_attack = None;
        self.index = 0.;
    }
    fn set_tempo_hint(&mut self, bpm: Option<f64>) {
        if bpm != self.tempo_hint {
            self.tempo_candidate = None;
            self.acceleration = None;
            if let Some(bpm) = bpm.filter(|_| self.period.is_some()) {
                self.set_live_period(self.elapsed, 60. / bpm);
            }
            self.tempo_hint = bpm;
        }
    }
    fn set_live_period(&mut self, t: f64, period: f64) {
        if let (Some(anchor), Some(previous)) = (self.anchor, self.period) {
            self.index += (t - anchor) / previous;
            self.anchor = Some(t);
            self.period = Some(period);
        }
    }

    fn track_acceleration(&mut self, t: f64) {
        if self
            .recent_attacks
            .back()
            .is_some_and(|&last| t - last < 0.19)
        {
            return;
        }
        if self.recent_attacks.len() == 4 {
            self.recent_attacks.pop_front();
        }
        self.recent_attacks.push_back(t);
        let (Some(current), 4) = (self.period, self.recent_attacks.len()) else {
            return;
        };
        let base = self.acceleration.map_or(current, |(base, _)| base);
        let [first, middle, latest] =
            std::array::from_fn(|i| self.recent_attacks[i + 1] - self.recent_attacks[i]);
        let shortening = first <= base * 1.15 && first > middle + 0.01 && middle > latest + 0.01;
        let steady =
            (first - latest).abs() <= latest * 0.08 && (middle - latest).abs() <= latest * 0.08;
        // A steady half-period may be a subdivision of the established beat.
        let subdivision = (latest / base - 0.5).abs() < 0.04;
        if latest < base * 0.90
            && latest >= 0.195
            && (shortening || (steady && (self.acceleration.is_some() || !subdivision)))
        {
            self.set_live_period(t, latest.max(0.2));
            self.acceleration = Some((base, t));
        }
    }
    fn analyze_periodicity(&mut self, t: f64) {
        let count = self.onsets.len();
        if count < 200 {
            return;
        }
        let mut best = None;
        let mut best_score = 0.42;
        for band in 0..3 {
            for lag in (0.27 / self.step).ceil() as usize..=(1.1 / self.step) as usize {
                let mut hits = 0;
                let mut matches = 0;
                let mut anchor = 0;
                for i in lag + 1..count {
                    if self.onsets[i][band] {
                        hits += 1;
                        if self.onsets[i - lag][band] {
                            matches += 2;
                            anchor = i;
                        } else if self.onsets[i - lag - 1][band] || self.onsets[i - lag + 1][band] {
                            matches += 1;
                            anchor = i;
                        }
                    }
                }
                let score = f64::from(matches) / f64::from(2 * hits) - 0.0006 * lag as f64;
                if matches >= 6 && score > best_score {
                    best_score = score;
                    best = Some((lag as f64 * self.step, anchor));
                }
            }
        }
        let Some((period, anchor)) = best else {
            self.tempo_candidate = None;
            return;
        };
        if let Some(old) = self.period {
            let ratio = period / old;
            // Keep the current BPM through subdivisions and missed beats.
            if [0.5, 1., 2.].iter().any(|r| (ratio / r - 1.).abs() < 0.06) {
                self.tempo_candidate = None;
                return;
            }
            let confirmations = self
                .tempo_candidate
                .filter(|(p, _)| (period / p - 1.).abs() < 0.05)
                .map_or(1, |(_, n)| n + 1);
            self.tempo_candidate = Some((period, confirmations));
            if confirmations < 5 {
                return;
            }
            self.index += (t - self.anchor.unwrap_or(t)) / old;
            self.anchor = Some(t);
        } else {
            self.anchor = Some(t - (count - 1 - anchor) as f64 * self.step);
        }
        self.period = Some(period);
        self.tempo_candidate = None;
    }
    fn attack(&mut self, t: f64) {
        if self.last_attack.is_some_and(|last| t - last < 0.25) {
            return;
        }
        if let Some(last) = self.last_attack.replace(t) {
            let dt = t - last;
            if !(0.27..=1.1).contains(&dt) {
                if dt > 1.1 {
                    self.intervals.clear();
                    self.period = None;
                    self.anchor = None;
                }
                return;
            }
            self.intervals.push_back(dt);
            if self.intervals.len() > 8 {
                self.intervals.pop_front();
            }
            if self.intervals.len() < 3 {
                return;
            }
            // Look for the densest group of comparable inter-onset intervals.
            let candidate = self
                .intervals
                .iter()
                .copied()
                .max_by_key(|&p| {
                    self.intervals
                        .iter()
                        .filter(|&&v| (v / p - 1.).abs() < 0.085)
                        .count()
                })
                .unwrap();
            let group: Vec<_> = self
                .intervals
                .iter()
                .copied()
                .filter(|v| (v / candidate - 1.).abs() < 0.085)
                .collect();
            if group.len() < 3 {
                return;
            }
            let period = group.iter().sum::<f64>() / group.len() as f64;
            if let (Some(anchor), Some(old)) = (self.anchor, self.period) {
                let delta = (t - anchor) / old;
                if (delta - delta.round()).abs() > 0.24 && (period / old - 1.).abs() < 0.1 {
                    return;
                }
                self.index += delta.round().max(1.);
            }
            self.period = Some(period);
            self.anchor = Some(t);
        }
    }
    fn read(&self, age: f64) -> Reading {
        let level = self.level * (-age * 9.).exp() as f32;
        let quiet = self.quiet + age;
        let silence = ((quiet - 0.15) / 0.15).clamp(0., 1.) as f32 * 0.90;
        let dynamics = if self.music_reference >= 0.001 {
            let relative_level = self.music_envelope / self.music_reference;
            ((0.80 - relative_level) / 0.65).clamp(0., 1.) * 0.55
        } else {
            0.
        };
        let darkness = silence.max(dynamics);
        if let (Some(t), Some(period)) = (self.anchor, self.period) {
            let elapsed = self.elapsed + age - t;
            // Spotify keeps running through a break. The other audio clocks
            // expire after missed attacks.
            if (self.spotify && quiet < 12.) || (!self.spotify && elapsed < period * 2.5) {
                return Reading {
                    bpm: Some(60. / period),
                    beat: Some(self.index + elapsed / period),
                    level,
                    audio_available: false,
                    darkness,
                    peers: 0,
                    status: if quiet >= 0.15 {
                        "Audio · silence"
                    } else {
                        tr!("Audio · estimated beat", "Audio · rythme estimé")
                    }
                    .into(),
                };
            }
        }
        Reading {
            level,
            darkness,
            status: if quiet >= 0.15 || level == 0. {
                "Audio · silence"
            } else {
                tr!("Audio · detecting beats", "Audio · recherche des temps")
            }
            .into(),
            ..Default::default()
        }
    }
}
struct Input {
    capture: wasapi::Capture,
    detector: Detector,
    packet_at: Instant,
}
impl Input {
    fn new(id: Option<&str>, microphone: bool, spotify: bool) -> Result<Self, String> {
        let capture = wasapi::Capture::open(id, microphone)?;
        Ok(Self {
            detector: Detector::new(capture.rate(), spotify),
            capture,
            packet_at: Instant::now(),
        })
    }
    fn read(&mut self, paused: bool) -> Result<Reading, String> {
        // Bounded drain allows source changes even if a driver continuously queues data.
        for _ in 0..12 {
            let age = self.packet_at.elapsed().as_secs_f64();
            let rate = self.capture.rate();
            let mut first = true;
            if !self
                .capture
                .pump(self.detector.spotify && !paused, |energy, attack_energy| {
                    if paused {
                        return;
                    }
                    if first && age > 0.10 {
                        if self.detector.spotify {
                            self.detector.elapsed += age;
                            self.detector.quiet += age;
                            self.detector.bands = [Band::default(); 3];
                            self.detector.onsets.clear();
                        } else if age > 1. {
                            self.detector = Detector::new(rate, false);
                        }
                    }
                    first = false;
                    self.detector.frame(energy, attack_energy);
                })?
            {
                break;
            }
            self.packet_at = Instant::now();
        }
        if paused {
            self.packet_at = Instant::now();
        }
        Ok(self.detector.read(self.packet_at.elapsed().as_secs_f64()))
    }
}
pub(super) struct AudioInput {
    endpoint: Option<String>,
    microphone: bool,
    spotify: bool,
    input: Option<Input>,
    error: String,
    retry: Instant,
}

impl AudioInput {
    pub(super) fn new(endpoint: Option<String>, microphone: bool, spotify: bool) -> Self {
        Self {
            endpoint,
            microphone,
            spotify,
            input: None,
            error: String::new(),
            retry: Instant::now(),
        }
    }

    pub(super) fn poll_audio(&mut self, paused: bool, tempo: Option<f64>, reset: bool) -> Reading {
        if Instant::now() >= self.retry {
            if self.input.is_none() {
                match Input::new(self.endpoint.as_deref(), self.microphone, self.spotify) {
                    Ok(input) => self.input = Some(input),
                    Err(error) => self.error = error,
                }
            }
            self.retry = Instant::now() + INPUT_RETRY;
        }
        if let Some(input) = &mut self.input {
            if reset {
                input.detector = Detector::new(input.capture.rate(), self.spotify);
            }
            input.detector.set_tempo_hint(tempo);
            match input.read(paused) {
                Ok(mut reading) => {
                    reading.audio_available = true;
                    return reading;
                }
                Err(error) => {
                    self.input = None;
                    self.error = error;
                }
            }
        }
        Reading {
            status: self.error.clone(),
            ..Reading::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_blink_dims_for_quiet_passages_and_recovers() {
        for spotify in [false, true] {
            let mut detector = Detector::new(1000., spotify);
            let mut feed = |level: f32, milliseconds| {
                for _ in 0..milliseconds {
                    detector.frame(level.powi(2), [0.; 3]);
                }
                detector.read(0.).darkness
            };
            assert_eq!(feed(0.10, 4000), 0.);
            assert_eq!(feed(0.02, 100), 0.);
            assert!(feed(0.02, 2400) > 0.4);
            assert_eq!(feed(0.10, 2400), 0.);
        }
    }

    #[test]
    fn audio_tempo_follows_a_build_up_and_recovers_after_the_drop() {
        for spotify in [false, true] {
            let mut detector = Detector::new(1000., spotify);
            if spotify {
                detector.set_tempo_hint(Some(120.));
            }
            let attacks = [
                0, 500, 1000, 1500, 2000, 2500, 3000, 3500, 4000, 4500, 4920, 5260, 5520, 5720,
            ];
            for i in 0..6600 {
                let kick = if attacks
                    .iter()
                    .any(|&start| (start..start + 30).contains(&i))
                {
                    0.5
                } else {
                    0.
                };
                detector.frame(kick, [kick, 0., 0.]);
                match i {
                    4499 => assert!((detector.read(0.).bpm.unwrap() - 120.).abs() < 0.01),
                    5539 => assert!((detector.read(0.).bpm.unwrap() - 60. / 0.26).abs() < 0.01),
                    5739 => assert!((detector.read(0.).bpm.unwrap() - 300.).abs() < 0.01),
                    _ => {}
                }
            }
            assert!((detector.read(0.).bpm.unwrap() - 120.).abs() < 0.01);
        }
    }

    #[test]
    fn spotify_locks_on_weak_attacks_and_keeps_time_during_breaks() {
        let mut d = Detector::new(1000., true);
        for i in 0..4000 {
            let kick = if i % 500 < 30 { 0.003_f32 } else { 0. };
            let guitar = if [110, 390, 740, 1380, 1510, 2000, 2330, 2710, 3500, 3710]
                .iter()
                .any(|&start| (start..start + 20).contains(&i))
            {
                0.004_f32
            } else {
                0.003
            };
            d.frame(
                0.005_f32.powi(2),
                [kick.powi(2), guitar.powi(2), 0.0005_f32.powi(2)],
            );
        }
        let playing = d.read(0.);
        assert!((playing.bpm.unwrap() - 120.).abs() < 0.01);
        assert!((playing.level - 0.16).abs() < 0.001);
        assert_eq!(playing.darkness, 0.);

        for i in 0..3000 {
            let high = if i % 250 < 20 { 0.004_f32 } else { 0. };
            d.frame(0.005_f32.powi(2), [0., 0., high.powi(2)]);
        }
        assert_eq!(d.read(0.).bpm, playing.bpm);
        for _ in 0..400 {
            d.frame(0., [0.; 3]);
        }
        let silent = d.read(0.);
        assert_eq!(silent.bpm, playing.bpm);
        assert!((silent.beat.unwrap() - playing.beat.unwrap() - 6.8).abs() < 0.01);
        assert_eq!(silent.darkness, 0.90);
        assert_eq!(d.read(0.4).darkness, silent.darkness);
        for _ in 0..10 {
            d.frame(0.005_f32.powi(2), [0.; 3]);
        }
        assert!(d.read(0.).darkness < silent.darkness);
        assert_eq!(d.read(0.).bpm, playing.bpm);
        assert!(d.read(12.1).bpm.is_none());
    }

    #[test]
    fn pulsed_audio_follows_phase_and_expires_on_silence() {
        let mut d = Detector::new(1000., false);
        for i in 0..5000 {
            d.frame(if i % 500 < 30 { 0.5 } else { 0. }, [0.; 3]);
        }
        let r = d.read(0.);
        assert!((r.bpm.unwrap() - 120.).abs() < 0.01);
        let beat = r.beat.unwrap();
        assert!((beat - beat.round()).abs() < 0.03);
        assert!(d.read(2.).beat.is_none());
        for _ in 0..2000 {
            d.frame(0., [0.; 3])
        }
        assert!(d.read(0.).bpm.is_none());
    }
}
