use crate::engine::{mix, Engine, Lamp, Rgb, PALETTES};
use std::{collections::BTreeMap, fs, io, io::Read, path::Path, sync::Arc};

const MAX_BYTES: u64 = 16 * 1024;
const MAX_FRAMES: usize = 64;

pub fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id.as_bytes()[0].is_ascii_lowercase()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b".-_".contains(&b))
}

#[derive(Debug)]
enum Color {
    Palette(usize),
    Rgb(Rgb),
}

impl Color {
    fn parse(value: &str) -> Option<Self> {
        if let Some(index) = value.strip_prefix('@') {
            return index
                .parse::<usize>()
                .ok()
                .filter(|i| *i < 16)
                .map(Self::Palette);
        }
        let hex = value.strip_prefix('#')?;
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let number = u32::from_str_radix(hex, 16).ok()?;
        Some(Self::Rgb([
            (number >> 16) as u8,
            (number >> 8) as u8,
            number as u8,
        ]))
    }

    fn resolve(&self, palette: &[Rgb], intensity: f32) -> Rgb {
        match *self {
            Self::Palette(i) if !palette.is_empty() => {
                mix([255; 3], palette[i % palette.len()], intensity)
            }
            Self::Palette(_) => [255; 3],
            Self::Rgb(color) => color,
        }
    }
}

#[derive(Debug)]
enum Axis {
    Global,
    X,
    Y,
}

#[derive(Debug)]
pub struct Scenario {
    pub id: String,
    pub name: String,
    french_name: Option<String>,
    pub renderer: Renderer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Background {
    Palette,
    Black,
    Fixed,
}

#[derive(Debug)]
pub enum Renderer {
    Timeline(Timeline),
    Rotation(Background),
    Wave { black: bool },
    Blink,
    Screen,
    Blackout,
    FixedColor,
}

impl Renderer {
    pub fn uses_timeline_palette(&self) -> bool {
        matches!(self, Self::Timeline(t) if t.frames.iter().any(|(_, c)| matches!(c, Color::Palette(_))))
    }
    pub fn uses_screen(&self) -> bool {
        matches!(self, Self::Screen)
    }
    pub fn has_fade(&self) -> bool {
        !matches!(self, Self::Blink | Self::Screen | Self::Blackout | Self::FixedColor)
    }
    pub fn is_wave(&self) -> bool {
        matches!(self, Self::Wave { .. })
    }
    pub fn has_fixed_background(&self) -> bool {
        matches!(self, Self::Rotation(Background::Fixed))
    }
    pub fn has_black_background(&self) -> bool {
        matches!(
            self,
            Self::Rotation(Background::Black) | Self::Wave { black: true }
        )
    }
}

#[derive(Debug)]
pub struct Timeline {
    period: f64,
    axis: Axis,
    spread: f64,
    linear: bool,
    frames: Vec<(f64, Color)>,
}

/// Read-only input shared by every lamp in a rendered frame.
pub struct Frame<'a> {
    pub beat: f64,
    pub lamps: &'a [Lamp],
    pub palette: &'a [Rgb],
    pub intensity: f32,
}

impl Scenario {
    pub fn display_name(&self) -> &str {
        match crate::i18n::language() {
            crate::i18n::Language::English => &self.name,
            crate::i18n::Language::French => self.french_name.as_deref().unwrap_or(&self.name),
        }
    }

    pub fn parse(source: &str) -> Result<Self, String> {
        let mut rows = source
            .trim_start_matches('\u{feff}')
            .lines()
            .enumerate()
            .map(|(i, row)| (i + 1, row.trim()))
            .filter(|(_, row)| !row.is_empty() && !row.starts_with("//"));
        let v2 = match rows.next().map(|(_, row)| row) {
            Some("lightshow-scenario 1") => false,
            Some("lightshow-scenario 2") => true,
            _ => return Err(tr!("unknown scenario version (expected 1 or 2)", "version de scénario inconnue (1 ou 2 attendue)").into()),
        };

        let mut fields = BTreeMap::new();
        let mut frames = Vec::new();
        for (line, row) in rows {
            let invalid = || tr_format!("invalid line {line} or duplicate field", "ligne {line} invalide ou champ répété");
            let (key, value) = row.split_once(char::is_whitespace).ok_or_else(invalid)?;
            let value = value.trim();
            match key {
                "frame" => {
                    let parts: Vec<_> = value.split_whitespace().collect();
                    let [time, color] = parts.as_slice() else {
                        return Err(invalid());
                    };
                    let time = time
                        .parse::<f64>()
                        .ok()
                        .filter(|t| *t >= 0.0 && *t < 128.0)
                        .ok_or_else(invalid)?;
                    let color = Color::parse(color).ok_or_else(invalid)?;
                    if frames.len() == MAX_FRAMES
                        || frames
                            .last()
                            .map_or(time != 0.0, |(previous, _)| time <= *previous)
                    {
                        return Err(invalid());
                    }
                    frames.push((time, color));
                }
                "id" | "name" | "name-fr" | "period" | "axis" | "spread" | "interpolation" => {
                    if fields.insert(key, value).is_some() {
                        return Err(invalid());
                    }
                }
                "renderer" | "background" if v2 && fields.insert(key, value).is_none() => {}
                _ => return Err(invalid()),
            }
        }
        let id = fields
            .get("id")
            .copied()
            .filter(|id| valid_id(id))
            .ok_or(tr!("invalid or missing id", "id invalide ou absent"))?;
        let valid_name = |name: &&str| {
            (1..=40).contains(&name.chars().count()) && !name.chars().any(char::is_control)
        };
        let name = fields
            .get("name")
            .copied()
            .filter(valid_name)
            .ok_or(tr!("invalid or missing name", "name invalide ou absent"))?;
        let french_name = fields.get("name-fr").copied().map(|name| {
            valid_name(&name).then(|| name.to_owned())
                .ok_or(tr!("invalid name-fr", "name-fr invalide"))
        }).transpose()?;
        let renderer = match fields.remove("renderer") {
            None if !v2 => "timeline",
            Some(value) => value,
            None => return Err(tr!("missing renderer", "renderer absent").into()),
        };
        let renderer = if renderer == "timeline" {
            if fields.contains_key("background") {
                return Err(tr!("background is incompatible with timeline", "background incompatible avec timeline").into());
            }
            Renderer::Timeline(Timeline::parse(&fields, frames)?)
        } else {
            if !frames.is_empty()
                || ["axis", "spread", "period", "interpolation"]
                    .iter()
                    .any(|key| fields.contains_key(key))
            {
                return Err(tr!("timeline fields are incompatible with this renderer", "paramètres de timeline incompatibles avec ce renderer").into());
            }
            match (renderer, fields.get("background").copied()) {
                ("rotation", None | Some("palette")) => Renderer::Rotation(Background::Palette),
                ("rotation", Some("black")) => Renderer::Rotation(Background::Black),
                ("rotation", Some("fixed")) => Renderer::Rotation(Background::Fixed),
                ("wave", None | Some("palette")) => Renderer::Wave { black: false },
                ("wave", Some("black")) => Renderer::Wave { black: true },
                ("blink", None) => Renderer::Blink,
                ("screen", None) => Renderer::Screen,
                ("fixed-color", None) => Renderer::FixedColor,
                ("blackout", None) => Renderer::Blackout,
                _ => return Err(tr!("unsupported renderer or background", "renderer ou background non pris en charge").into()),
            }
        };
        Ok(Self {
            id: id.to_string(),
            name: name.to_string(),
            french_name,
            renderer,
        })
    }

    pub fn render(
        &self,
        engine: &Engine,
        lamps: &[Lamp],
        beat: f64,
        screen: Option<Vec<Rgb>>,
        darkness: f32,
    ) -> Vec<Rgb> {
        let beat = if beat.is_finite() { beat } else { 0.0 };
        match &self.renderer {
            Renderer::Timeline(timeline) => timeline.render(Frame {
                lamps,
                beat,
                palette: PALETTES[engine.palette].1,
                intensity: engine.intensity,
            }),
            Renderer::Rotation(background) => engine.rotation(lamps, beat, *background),
            Renderer::Wave { black } => engine.wave(lamps, beat, *black),
            Renderer::Blink => engine.blink(lamps, beat, darkness),
            Renderer::FixedColor => lamps.iter().map(|lamp| {
                let setting = engine.fixed_colors.get(&lamp.id).copied().unwrap_or_default();
                if setting.enabled { setting.rgb() }
                else { engine.fixed_hold.get(&lamp.id).copied().unwrap_or_default() }
            }).collect(),
            Renderer::Blackout => vec![[0; 3]; lamps.len()],
            Renderer::Screen => screen
                .filter(|colors| colors.len() == lamps.len())
                .unwrap_or_else(|| vec![[0; 3]; lamps.len()]),
        }
    }
}

impl Timeline {
    fn parse(fields: &BTreeMap<&str, &str>, frames: Vec<(f64, Color)>) -> Result<Self, String> {
        let period = fields
            .get("period")
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|n| (0.25..=128.0).contains(n))
            .ok_or(tr!("invalid or missing period", "period invalide ou absent"))?;
        let axis = match fields.get("axis").copied().unwrap_or("global") {
            "global" => Axis::Global,
            "x" => Axis::X,
            "y" => Axis::Y,
            _ => return Err(tr!("invalid axis", "axis invalide").into()),
        };
        let spread = match fields.get("spread") {
            None => 0.0,
            Some(s) => s
                .parse::<f64>()
                .ok()
                .filter(|n| (-128.0..=128.0).contains(n))
                .ok_or(tr!("invalid spread", "spread invalide"))?,
        };
        let linear = match fields.get("interpolation").copied().unwrap_or("linear") {
            "linear" => true,
            "step" => false,
            _ => return Err(tr!("invalid interpolation", "interpolation invalide").into()),
        };
        if frames.last().map_or(true, |(time, _)| *time >= period) {
            return Err(tr!("keyframes must precede the end of the period", "les images doivent précéder la fin de la période").into());
        }
        Ok(Self {
            period,
            axis,
            spread,
            linear,
            frames,
        })
    }

    /// Returns one RGB value per lamp in input order, before host overlays.
    pub fn render(&self, frame: Frame<'_>) -> Vec<Rgb> {
        let beat = if frame.beat.is_finite() {
            frame.beat.rem_euclid(self.period)
        } else {
            0.0
        };
        frame
            .lamps
            .iter()
            .map(|lamp| {
                let coordinate = match self.axis {
                    Axis::Global => 0.0,
                    Axis::X => lamp.x,
                    Axis::Y => lamp.y,
                };
                let coordinate = if coordinate.is_finite() {
                    coordinate.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let phase = (beat - f64::from(coordinate) * self.spread).rem_euclid(self.period);
                let index = self.frames.partition_point(|(time, _)| *time <= phase) - 1;
                let (start, color) = &self.frames[index];
                let from = color.resolve(frame.palette, frame.intensity);
                if !self.linear {
                    return from;
                }
                let (end, next) = self
                    .frames
                    .get(index + 1)
                    .map_or((self.period, &self.frames[0].1), |(time, color)| {
                        (*time, color)
                    });
                mix(
                    from,
                    next.resolve(frame.palette, frame.intensity),
                    ((phase - start) / (end - start)) as f32,
                )
            })
            .collect()
    }
}

const BUNDLED: &[&str] = &[
    include_str!("../plugins/rotation.lightshow"),
    include_str!("../plugins/wave.lightshow"),
    include_str!("../plugins/auto.lightshow"),
    include_str!("../plugins/rotation-off.lightshow"),
    include_str!("../plugins/rotation-fixed.lightshow"),
    include_str!("../plugins/wave-off.lightshow"),
    include_str!("../plugins/screen.lightshow"),
    include_str!("../plugins/danse-slow.lightshow"),
    include_str!("../plugins/blackout.lightshow"),
    include_str!("../plugins/fixed-color.lightshow"),
];

pub struct Library {
    pub scenarios: Vec<Arc<Scenario>>,
    pub errors: Vec<String>,
}

impl Default for Library {
    fn default() -> Self {
        let mut library = Self {
            scenarios: Vec::new(),
            errors: Vec::new(),
        };
        for source in BUNDLED {
            // Package data is checked by the catalogue tests at build time.
            let plugin = Scenario::parse(source).expect("invalid packaged scenario");
            library.scenarios.push(Arc::new(plugin));
        }
        library
    }
}

impl Library {
    pub fn is_bundled(&self, index: usize) -> bool {
        index < BUNDLED.len()
    }

    pub fn load(path: &Path) -> Self {
        let mut library = Self::default();
        let entries = match fs::read_dir(path) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return library,
            Err(e) => {
                library.errors.push(format!("{} · {e}", path.display()));
                return library;
            }
        };
        let mut paths = Vec::new();
        for entry in entries {
            match entry {
                Ok(entry)
                    if entry.path().extension().and_then(|s| s.to_str()) == Some("lightshow") =>
                {
                    paths.push(entry.path());
                }
                Ok(_) => {}
                Err(e) => library.errors.push(e.to_string()),
            }
        }
        paths.sort();
        let mut loaded = std::collections::BTreeSet::new();
        for path in paths {
            let result = (|| {
                if !fs::symlink_metadata(&path)
                    .map_err(|e| e.to_string())?
                    .is_file()
                {
                    return Err(tr!("expected a regular file", "fichier ordinaire attendu").into());
                }
                let file = fs::File::open(&path).map_err(|e| e.to_string())?;
                let mut source = String::new();
                file.take(MAX_BYTES + 1)
                    .read_to_string(&mut source)
                    .map_err(|e| e.to_string())?;
                if source.len() as u64 > MAX_BYTES {
                    return Err(tr!("file exceeds 16 KiB", "fichier supérieur à 16 Kio").into());
                }
                let scenario = Scenario::parse(&source)?;
                if !loaded.insert(scenario.id.clone()) {
                    return Err(tr_format!("ID “{}” already loaded", "identifiant « {} » déjà chargé", scenario.id));
                }
                Ok(scenario)
            })();
            match result {
                Ok(scenario) => {
                    if let Some(index) = library.index(&scenario.id) {
                        library.scenarios[index] = Arc::new(scenario);
                    } else {
                        library.scenarios.push(Arc::new(scenario));
                    }
                }
                Err(e) => library.errors.push(format!("{} · {e}", path.display())),
            }
        }
        library
    }

    pub fn import(&mut self, path: &Path, directory: &Path) -> Result<String, String> {
        use std::io::Write;
        let file = fs::File::open(path).map_err(|e| e.to_string())?;
        let mut source = String::new();
        file.take(MAX_BYTES + 1).read_to_string(&mut source).map_err(|e| e.to_string())?;
        if source.len() as u64 > MAX_BYTES { return Err(tr!("File exceeds 16 KiB", "Fichier supérieur à 16 Kio").into()); }
        let scenario = Scenario::parse(&source)?;
        if self.index(&scenario.id).is_some() { return Err(tr_format!("ID already in library · {}", "Identifiant déjà en bibliothèque · {}", scenario.id)); }
        fs::create_dir_all(directory).map_err(|e| e.to_string())?;
        let destination = directory.join(format!("{}.lightshow", scenario.id));
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&destination).map_err(|e| e.to_string())?;
        if let Err(error) = file.write_all(source.as_bytes()).and_then(|_| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(destination);
            return Err(error.to_string());
        }
        let name = scenario.display_name().to_owned();
        self.scenarios.push(Arc::new(scenario));
        Ok(name)
    }

    pub fn index(&self, id: &str) -> Option<usize> {
        self.scenarios.iter().position(|scenario| scenario.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_files_can_reuse_and_override_packaged_renderers() {
        let directory =
            std::env::temp_dir().join(format!("lightshow-effects-{}", std::process::id()));
        fs::create_dir(&directory).unwrap();
        let wave = include_str!("../plugins/wave-off.lightshow");
        let custom = wave
            .replace("lightshow.wave-off", "dj.roller")
            .replace("name Wave on Black", "name Roller");
        let screen = include_str!("../plugins/screen.lightshow")
            .replace("lightshow.screen", "lightshow.auto");
        let files = [
            ("a.lightshow", custom.as_str()),
            ("b.lightshow", screen.as_str()),
            ("c.lightshow", custom.as_str()),
            ("d.lightshow", "lightshow-scenario 9"),
        ];
        for (file, source) in files {
            fs::write(directory.join(file), source).unwrap();
        }
        let library = Library::load(&directory);
        for (file, _) in files {
            fs::remove_file(directory.join(file)).unwrap();
        }
        fs::remove_dir(directory).unwrap();

        assert_eq!(library.errors.len(), 2);
        assert_eq!(library.scenarios.len(), BUNDLED.len() + 1);
        let custom = &library.scenarios[library.index("dj.roller").unwrap()];
        let shipped = &library.scenarios[library.index("lightshow.wave-off").unwrap()];
        assert!(custom.renderer.is_wave() && custom.renderer.has_black_background());
        let lamps = [Lamp {
            id: "1".into(),
            name: String::new(),
            x: 0.25,
            y: 0.75,
        }];
        let engine = Engine::default();
        for beat in [0., 0.75, 2.5, 8.5] {
            assert_eq!(
                custom.render(&engine, &lamps, beat, None, 0.),
                shipped.render(&engine, &lamps, beat, None, 0.)
            );
        }
        let screen = &library.scenarios[library.index("lightshow.auto").unwrap()];
        assert!(screen.renderer.uses_screen());
        assert_eq!(
            screen.render(&engine, &lamps, 0., Some(vec![[12, 34, 56]]), 0.),
            [[12, 34, 56]]
        );
        assert_eq!(screen.render(&engine, &lamps, 0., None, 0.), [[0; 3]]);
    }

    #[test]
    fn v2_validates_renderer_specific_fields_and_accepts_existing_timelines() {
        let header = "lightshow-scenario 2\nid dj.example\nname Example\n";
        for body in [
            "",
            "renderer unknown",
            "renderer wave\nbackground fixed",
            "renderer screen\nperiod 4",
            "renderer blink\nframe 0 @0",
            "renderer timeline\nbackground black\nperiod 4\nframe 0 @0",
            "renderer blink\nrenderer rotation",
        ] {
            assert!(
                Scenario::parse(&format!("{header}{body}")).is_err(),
                "{body}"
            );
        }
        let v1 = include_str!("../examples/aurore.lightshow");
        let v2 = v1.replace(
            "lightshow-scenario 1",
            "lightshow-scenario 2\nrenderer timeline",
        );
        assert!(Scenario::parse(&v2).is_ok());
        assert!(
            Scenario::parse(&v1.replace("name Aurora", "name Aurora\nrenderer timeline")).is_err()
        );
    }

    #[test]
    fn example_renders_by_position_and_wraps_to_the_first_frame() {
        let scenario = Scenario::parse(include_str!("../examples/aurore.lightshow")).unwrap();
        let lamps = [0.0, 1.0].map(|x| Lamp {
            id: x.to_string(),
            name: String::new(),
            x,
            y: 0.0,
        });
        let engine = Engine::default();
        let palette = PALETTES[engine.palette].1;
        let render = |beat| scenario.render(&engine, &lamps, beat, None, 0.0);
        assert_eq!(render(2.0), [palette[1], palette[0]]);
        assert_eq!(render(8.0), [palette[0], palette[3]]);
        assert_eq!(
            render(-1.0),
            [
                mix(palette[3], palette[0], 0.5),
                mix(palette[2], palette[3], 0.5)
            ]
        );
    }

    #[test]
    fn rejects_unknown_versions_invalid_numbers_and_nonincreasing_frames() {
        let source = include_str!("../examples/aurore.lightshow");
        for invalid in [
            source.replace("scenario 1", "scenario 3"),
            source.replace("period 8", "period NaN"),
            source.replace("frame 4", "frame 2"),
            source.replace("frame 6", "frame 8"),
            source.replace("frame 0 @0", "frame 0 #ff+f00"),
        ] {
            assert!(Scenario::parse(&invalid).is_err(), "{invalid}");
        }
    }
}
