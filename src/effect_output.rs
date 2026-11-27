//! Version 1 of the effect output plugin protocol. Each call has exactly one reply.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{self, BufRead, Write};

pub const VERSION: u32 = 1;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Capabilities {
    pub rgb: bool,
    pub dimmer: bool,
    pub pan_tilt: bool,
    pub strobe: bool,
    pub gobos: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Fixture {
    pub id: String,
    pub name: String,
    pub capabilities: Capabilities,
}

impl Fixture {
    pub fn rgb(id: String, name: String) -> Self {
        Self {
            id,
            name,
            capabilities: Capabilities {
                rgb: true,
                ..Default::default()
            },
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Beam {
    Dark,
    Lit { rgb: [u8; 3], level: u8 },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FixtureState {
    pub beam: Beam,
    pub pan_tilt: Option<(u16, u16)>,
    pub strobe_hz: Option<f32>,
    pub gobo: Option<String>,
}

impl FixtureState {
    pub fn from_rgb(rgb: [u8; 3], caps: &Capabilities) -> Self {
        let level = if caps.dimmer && !caps.rgb {
            *rgb.iter().max().unwrap()
        } else {
            255
        };
        let beam = if rgb == [0; 3] {
            Beam::Dark
        } else {
            Beam::Lit { rgb, level }
        };
        Self {
            beam,
            pan_tilt: None,
            strobe_hz: None,
            gobo: None,
        }
    }
    pub fn rgb(&self) -> [u8; 3] {
        match self.beam {
            Beam::Dark => [0; 3],
            Beam::Lit { rgb, level } => {
                rgb.map(|v| ((u16::from(v) * u16::from(level) + 127) / 255) as u8)
            }
        }
    }
}

pub type Projection = BTreeMap<String, FixtureState>;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OutputError {
    pub retryable: bool,
    pub message: String,
}
impl OutputError {
    pub fn config(e: impl ToString) -> Self {
        Self {
            retryable: false,
            message: e.to_string(),
        }
    }
    pub fn transport(e: impl ToString) -> Self {
        Self {
            retryable: true,
            message: e.to_string(),
        }
    }
}
pub type Result<T> = std::result::Result<T, OutputError>;
#[derive(Debug, Serialize, Deserialize)]
pub struct FixtureError {
    pub id: String,
    pub message: String,
}

pub trait EffectOutput: Send {
    fn initialize(&mut self, config: serde_json::Value) -> Result<()> {
        if config.is_null() || config.as_object().is_some_and(|o| o.is_empty()) {
            Ok(())
        } else {
            Err(OutputError::config(tr!("This plugin takes no parameters.", "Ce plugin ne prend aucun paramètre.")))
        }
    }
    fn inventory(&mut self) -> Result<Vec<Fixture>>;
    fn start(&mut self) -> Result<()>;
    fn write(&mut self, frame: &Projection) -> Result<Vec<FixtureError>>;
    fn stop(&mut self) -> Result<()>;
    fn setup(&mut self, _request: serde_json::Value) -> Result<serde_json::Value> {
        Err(OutputError::config(
            tr!("This output provides no setup commands.", "Cette sortie ne propose aucune commande de configuration."),
        ))
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Call {
    Hello {
        version: u32,
        config: serde_json::Value,
    },
    Inventory,
    Setup {
        command: serde_json::Value,
    },
    Start,
    Write {
        revision: u64,
        fixtures: Projection,
    },
    Stop,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Reply {
    Hello { version: u32 },
    Inventory { fixtures: Vec<Fixture> },
    Setup { info: serde_json::Value },
    Ok,
    Written { errors: Vec<FixtureError> },
    Error { error: OutputError },
}

pub fn dispatch(plugin: &mut dyn EffectOutput, call: Call) -> Result<Reply> {
    Ok(match call {
        Call::Hello {
            version: VERSION,
            config,
        } => {
            plugin.initialize(config)?;
            Reply::Hello { version: VERSION }
        }
        Call::Hello { .. } => return Err(OutputError::config(tr!("Incompatible plugin version.", "Version de plugin incompatible."))),
        Call::Inventory => Reply::Inventory {
            fixtures: plugin.inventory()?,
        },
        Call::Setup { command } => Reply::Setup {
            info: plugin.setup(command)?,
        },
        Call::Start => {
            plugin.start()?;
            Reply::Ok
        }
        Call::Write { fixtures, .. } => Reply::Written {
            errors: plugin.write(&fixtures)?,
        },
        Call::Stop => {
            plugin.stop()?;
            Reply::Ok
        }
    })
}

/// Bound line size before allocating a full message, including malformed input.
pub fn read_line(reader: &mut impl BufRead) -> io::Result<String> {
    use io::Read;
    const MAX: u64 = 4 * 1024 * 1024;
    let mut line = String::new();
    let n = reader.take(MAX + 1).read_line(&mut line)?;
    if n == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    if n as u64 > MAX || !line.ends_with('\n') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            tr!("Plugin message is incomplete or too long.", "Message de plugin incomplet ou trop long."),
        ));
    }
    Ok(line)
}

pub fn write_line(writer: &mut impl Write, message: &impl Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut *writer, message)?;
    writer.write_all(b"\n")?;
    writer.flush()
}

pub fn serve(mut plugin: Box<dyn EffectOutput>) {
    let mut reader = io::stdin().lock();
    let mut writer = io::BufWriter::new(io::stdout().lock());
    let mut ready = false;
    while let Ok(line) = read_line(&mut reader) {
        let result = serde_json::from_str(&line)
            .map_err(OutputError::config)
            .and_then(|call| {
                if ready == matches!(call, Call::Hello { .. }) {
                    return Err(OutputError::config(
                        tr!("Negotiate the version once per session.", "Négociation de version attendue une fois par session."),
                    ));
                }
                dispatch(&mut *plugin, call)
            });
        let reply = result.unwrap_or_else(|error| Reply::Error { error });
        ready |= matches!(reply, Reply::Hello { .. });
        if write_line(&mut writer, &reply).is_err() {
            break;
        }
    }
    let _ = plugin.stop();
}
