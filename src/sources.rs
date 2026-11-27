#[path = "input_plugins/mod.rs"]
mod input_plugins;
use std::{
    sync::{mpsc, Arc, Mutex},
    thread,
    time::Duration,
};

pub use input_plugins::Device;

pub fn devices() -> Result<Vec<Device>, String> {
    input_plugins::devices()
}

#[derive(Clone, Debug, Default)]
pub struct Reading {
    /// Positive, finite tempo in beats per minute when known.
    pub bpm: Option<f64>,
    /// Finite musical beat, continuous while synchronized. Its fractional part is the phase.
    pub beat: Option<f64>,
    /// Recent peak RMS after source gain, capped at full scale.
    pub level: f32,
    /// Whether an audio level is available, including a valid silent level.
    pub audio_available: bool,
    /// Fraction of Auto brightness to remove during quiet passages or silence.
    pub darkness: f32,
    /// Number of synchronization peers, or zero when inapplicable.
    pub peers: usize,
    /// User-facing status, including degraded operation or a recoverable error.
    pub status: String,
}
struct Output {
    generation: u64,
    reading: Reading,
}
type Selection = (u64, Option<String>, Option<String>);
pub struct Sources {
    tx: Option<mpsc::Sender<Selection>>,
    out: Arc<Mutex<Output>>,
    generation: u64,
    worker: Option<thread::JoinHandle<()>>,
}
impl Sources {
    pub fn new() -> Self {
        Self::with_plugins(input_plugins::BUILTIN)
    }

    pub fn with_plugins(plugins: &'static [InputPlugin]) -> Self {
        let (tx, rx) = mpsc::channel();
        let out = Arc::new(Mutex::new(Output {
            generation: 0,
            reading: Reading {
                status: tr!("Manual", "Manuel").into(),
                ..Reading::default()
            },
        }));
        let result = out.clone();
        let worker = thread::spawn(move || run(rx, result, plugins));
        Self {
            tx: Some(tx),
            out,
            generation: 0,
            worker: Some(worker),
        }
    }
    pub fn select(&mut self, plugin_id: Option<&str>, endpoint: Option<String>) {
        self.generation = self.generation.wrapping_add(1);
        if let Some(tx) = &self.tx {
            let _ = tx.send((self.generation, plugin_id.map(str::to_owned), endpoint));
        }
    }
    pub fn snapshot(&self) -> Reading {
        let out = self.out.lock().unwrap();
        if self.generation != out.generation {
            return Reading {
                status: tr!("Connecting…", "Connexion…").into(),
                ..Default::default()
            };
        }
        out.reading.clone()
    }
}
impl Drop for Sources {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Session owned by the input worker from selection to deselection or shutdown.
/// Keep polling bounded. Report recoverable failures in the reading and retry
/// within the connector. Release the session's resources on drop.
pub trait InputConnector {
    fn poll(&mut self) -> Reading;
}

/// Registration for a compiled input plugin. IDs must be unique within the registry.
pub struct InputPlugin {
    pub id: &'static str,
    pub open: fn(Option<String>) -> Box<dyn InputConnector>,
}

fn run(rx: mpsc::Receiver<Selection>, out: Arc<Mutex<Output>>, plugins: &[InputPlugin]) {
    let mut generation = 0;
    let mut connector = None;
    let mut status = tr!("Manual", "Manuel");
    loop {
        let wait = if connector.is_some() {
            Duration::from_millis(8)
        } else {
            Duration::from_secs(30)
        };
        match rx.recv_timeout(wait) {
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
            Ok(mut selection) => {
                while let Ok(next) = rx.try_recv() {
                    selection = next;
                }
                let (next_generation, plugin_id, endpoint) = selection;
                generation = next_generation;
                drop(connector.take());
                let plugin = plugin_id
                    .as_deref()
                    .and_then(|id| plugins.iter().find(|plugin| plugin.id == id));
                connector = plugin.map(|plugin| (plugin.open)(endpoint));
                status = if plugin_id.is_some() {
                    tr!("Input plugin unavailable", "Plugin d’entrée indisponible")
                } else {
                    tr!("Manual", "Manuel")
                };
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        let reading = match connector.as_mut() {
            Some(input) => input.poll(),
            None => Reading {
                status: status.into(),
                ..Reading::default()
            },
        };
        *out.lock().unwrap() = Output {
            generation,
            reading,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    struct TestInput(String);

    impl InputConnector for TestInput {
        fn poll(&mut self) -> Reading {
            Reading {
                bpm: Some(120.0),
                status: self.0.clone(),
                ..Reading::default()
            }
        }
    }

    #[test]
    fn select_loads_a_registered_plugin_and_clears_its_reading_on_deselection() {
        static PLUGINS: &[InputPlugin] = &[InputPlugin {
            id: "test",
            open: |endpoint| Box::new(TestInput(endpoint.unwrap())),
        }];
        let mut sources = Sources::with_plugins(PLUGINS);
        let await_status = |sources: &Sources, status| {
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                let reading = sources.snapshot();
                if reading.status == status {
                    return reading;
                }
                assert!(Instant::now() < deadline, "Last reading: {reading:?}");
                thread::sleep(Duration::from_millis(1));
            }
        };

        sources.select(Some("test"), Some("Test device".into()));
        assert_eq!(
            await_status(&sources, "Test device").bpm,
            Some(120.0)
        );

        sources.select(Some("missing"), None);
        assert_eq!(
            await_status(&sources, tr!("Input plugin unavailable", "Plugin d’entrée indisponible")).bpm,
            None
        );

        sources.select(None, None);
        assert_eq!(await_status(&sources, tr!("Manual", "Manuel")).bpm, None);
    }
}
