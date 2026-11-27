use crate::effect_output::*;
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
mod process;
#[cfg(test)]
mod lifecycle_tests;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    version: u32,
    pub id: String,
    pub name: String,
    executable: PathBuf,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    config: serde_json::Value,
    /// Initial setup command. A plugin opts in by supplying this JSON value.
    #[serde(default)]
    pub setup_page: Option<serde_json::Value>,
    /// Local fixture IDs explicitly patched by the installer.
    #[serde(default)]
    pub fixtures: Vec<String>,
}
impl Manifest {
    fn bundled(id: &str, name: &str, executable: &Path) -> Self {
        Self {
            version: VERSION,
            id: id.into(),
            name: name.into(),
            executable: executable.into(),
            args: vec!["--effect-output".into(), id.into()],
            config: Default::default(),
            fixtures: vec![],
            setup_page: None,
        }
    }
    fn load(path: &Path) -> std::result::Result<Self, String> {
        let data = fs::read(path).map_err(|e| e.to_string())?;
        let mut spec: Self =
            serde_json::from_slice(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data))
                .map_err(|e| e.to_string())?;
        if spec.version != VERSION
            || !crate::scenarios::valid_id(&spec.id)
            || spec.name.trim().is_empty()
            || spec.executable.as_os_str().is_empty()
        {
            return Err(tr!("Invalid version, ID, name or executable.", "Version, identifiant, nom ou exécutable invalide.").into());
        }
        let mut seen = BTreeSet::new();
        if spec
            .fixtures
            .iter()
            .any(|id| id.is_empty() || !seen.insert(id))
        {
            return Err(tr!("Empty or duplicate device ID in the patch.", "Identifiant d’appareil vide ou répété dans le patch.").into());
        }
        spec.executable = path.parent().unwrap().join(&spec.executable);
        Ok(spec)
    }
}

pub enum Request {
    Page { ticket: u64, command: serde_json::Value, changes_inventory: bool },
    Inventory,
    Setup {
        command: serde_json::Value,
        changes_inventory: bool,
    },
    Start,
    Stop,
    Exit,
}
pub enum Update {
    Page(u64, std::result::Result<crate::setup_page::SetupPage,String>),
    Inventory(Vec<Fixture>),
    Setup(serde_json::Value),
    Running(bool),
    Status(String),
}
#[derive(Default)]
pub struct Frame {
    pub revision: u64,
    pub outputs: BTreeMap<String, Projection>,
}
struct Worker {
    tx: Sender<Request>,
    task: JoinHandle<()>,
}

pub struct Output {
    pub events: Receiver<(String, Update)>,
    pub frame: Arc<Mutex<Arc<Frame>>>,
    workers: BTreeMap<String, Worker>,
    pub manifests: Vec<Arc<Manifest>>,
    pub errors: Vec<String>,
}
impl Output {
    pub fn new(plugin_root: Option<&Path>) -> Self {
        let (tx, events) = mpsc::channel();
        let mut output = Self {
            events,
            frame: Default::default(),
            workers: BTreeMap::new(),
            manifests: vec![],
            errors: vec![],
        };
        match std::env::current_exe() {
            Ok(exe) => {
                for plugin in crate::effect_plugins::BUILTINS {
                    let mut manifest = Manifest::bundled(plugin.id, plugin.name, &exe);
                    manifest.setup_page = plugin.setup_page.map(|f|f());
                    output.register(manifest, &tx);
                }
            }
            Err(e) => output.errors.push(e.to_string()),
        }
        let directories = plugin_root.into_iter().flat_map(|root| [root.join("effects"), root.join("lights")]);
        for dir in directories {
            let files = match fs::read_dir(dir) {
                Ok(files) => files,
                Err(e) => {
                    if e.kind() != std::io::ErrorKind::NotFound {
                        output.errors.push(e.to_string());
                    }
                    continue;
                }
            };
            let mut paths = vec![];
            for entry in files {
                match entry {
                    Ok(entry) if entry.path().extension().is_some_and(|ext| ext == "json") => {
                        paths.push(entry.path())
                    }
                    Err(e) => output.errors.push(e.to_string()),
                    _ => {}
                }
            }
            paths.sort();
            for path in paths {
                match Manifest::load(&path) {
                    Ok(spec) if !output.workers.contains_key(&spec.id) => {
                        output.register(spec, &tx)
                    }
                    Ok(spec) => output
                        .errors
                        .push(tr_format!("{} · ID already loaded", "{} · identifiant déjà chargé", spec.id)),
                    Err(e) => output.errors.push(format!("{} · {e}", path.display())),
                }
            }
        }
        output
    }
    fn register(&mut self, spec: Manifest, events: &Sender<(String, Update)>) {
        let (tx, rx) = mpsc::channel();
        let spec = Arc::new(spec);
        self.manifests.push(spec.clone());
        let frame = self.frame.clone();
        let emit = events.clone();
        let id = spec.id.clone();
        let task = thread::spawn(move || {
            run(&spec, rx, &frame, |update| {
                let _ = emit.send((spec.id.clone(), update));
            })
        });
        self.workers.insert(id, Worker { tx, task });
    }
    pub fn request(&self, id: &str, request: Request) {
        if let Some(w) = self.workers.get(id) {
            let _ = w.tx.send(request);
        }
    }
}
impl Drop for Output {
    fn drop(&mut self) {
        for w in self.workers.values() {
            let _ = w.tx.send(Request::Exit);
        }
        for (_, w) in std::mem::take(&mut self.workers) {
            let _ = w.task.join();
        }
    }
}

struct Client<'a> {
    spec: &'a Manifest,
    process: Option<process::Process>,
    restore: Option<serde_json::Value>,
    restore_pending: bool,
    #[cfg(test)]
    local: Option<Box<dyn EffectOutput>>,
}
impl Client<'_> {
    fn disconnected(&mut self) -> bool {
        #[cfg(test)]
        if self.local.is_some() { return false; }
        if self.process.as_mut().is_some_and(process::Process::has_exited) {
            self.process.take();
        }
        self.process.is_none()
    }
    fn call(&mut self, call: Call) -> Result<Reply> {
        self.request(call, false)
    }
    fn request(&mut self, call: Call, manual_setup: bool) -> Result<Reply> {
        // The unit-test executable is the Rust harness. Exercise the same
        // server operations there; integration tests launch the packaged binary.
        #[cfg(test)]
        if let Some(plugin) = &mut self.local {
            return dispatch(&mut **plugin, call);
        }
        // Only the process that started the output may write to it or stop it.
        if matches!(call, Call::Write { .. } | Call::Stop) {
            if self.process.is_none() {
                return Err(OutputError::transport(tr!("Session lost. Device blackout could not be confirmed.", "Session perdue, coupure des appareils non confirmée.")));
            }
            return self.exchange(call);
        }
        let opening = self.process.is_none();
        if opening {
            self.process = Some(process::Process::open(self.spec)?);
            self.restore_pending = self.restore.is_some();
        }
        if self.restore_pending && (opening || !manual_setup) {
            let command = self.restore.clone().expect("pending restore command");
            let result = match self.exchange(Call::Setup { command }) {
                Ok(Reply::Setup { .. }) => Ok(()),
                Ok(_) => Err(OutputError::config(tr!("Invalid configuration response.", "Réponse de configuration invalide."))),
                Err(e) => Err(e),
            };
            match result {
                Ok(()) => self.restore_pending = false,
                // Keep the setup page accessible when its saved configuration is rejected.
                Err(_) if manual_setup && self.process.is_some() => {}
                Err(e) => return Err(e),
            }
        }
        self.exchange(call)
    }
    fn exchange(&mut self, call: Call) -> Result<Reply> {
        match self.process.as_mut().unwrap().call(call) {
            Ok(Reply::Error { error }) => Err(error),
            Ok(reply) => Ok(reply),
            Err(e) => {
                self.process.take();
                Err(e)
            }
        }
    }
    fn lifecycle(&mut self, call: Call) -> Result<()> {
        match self.call(call)? {
            Reply::Ok => Ok(()),
            _ => Err(OutputError::config(tr!("Invalid acknowledgment.", "Accusé de réception invalide."))),
        }
    }
    fn inventory(&mut self) -> Result<Vec<Fixture>> {
        let Reply::Inventory { fixtures } = self.call(Call::Inventory)? else {
            return Err(OutputError::config("Inventaire attendu."));
        };
        let mut ids = BTreeSet::new();
        if fixtures
            .iter()
            .any(|f| f.id.is_empty() || f.name.trim().is_empty() || !ids.insert(&f.id))
        {
            return Err(OutputError::config(
                tr!("Device has no name or its ID is empty or duplicated.", "Appareil sans nom, identifiant vide ou répété."),
            ));
        }
        Ok(fixtures)
    }
}

fn run(spec: &Manifest, rx: Receiver<Request>, frame: &Mutex<Arc<Frame>>, emit: impl Fn(Update)) {
    let mut plugin = Client {
        spec,
        process: None,
        restore: None,
        restore_pending: false,
        #[cfg(test)]
        local: crate::effect_plugins::builtin(&spec.id),
    };
    let mut running = false;
    let mut next = Instant::now();
    let mut last_diagnostic = String::new();
    let stop = |running: &mut bool, plugin: &mut Client| -> Result<()> {
        if std::mem::take(running) {
            emit(Update::Running(false));
            plugin.lifecycle(Call::Stop)?;
        }
        Ok(())
    };
    loop {
        let wait = if running {
            next.saturating_duration_since(Instant::now())
        } else {
            Duration::from_secs(60)
        };
        let command = match rx.recv_timeout(wait) {
            Ok(Request::Exit) | Err(RecvTimeoutError::Disconnected) => {
                if let Err(e) = stop(&mut running, &mut plugin) {
                    emit(Update::Status(e.message));
                }
                return;
            }
            Err(RecvTimeoutError::Timeout) => None,
            Ok(cmd) => Some(cmd),
        };
        if command.is_some() && plugin.disconnected() && running {
            if let Err(e) = stop(&mut running, &mut plugin) {
                emit(Update::Status(e.message));
            }
        }
        let result = (|| -> Result<()> {
            match command {
                Some(Request::Page { ticket, command, changes_inventory }) => {
                    let result = (|| {
                        if changes_inventory { stop(&mut running, &mut plugin)?; }
                        let saved_command = (ticket == 0).then(|| command.clone());
                        let reply = plugin.request(Call::Setup { command }, ticket != 0);
                        if let Some(saved) = saved_command {
                            plugin.restore = Some(saved);
                            plugin.restore_pending = !matches!(reply, Ok(Reply::Setup { .. }));
                        }
                        let Reply::Setup { info } = reply? else {
                            return Err(OutputError::config(tr!("Expected setup page.", "Page de configuration attendue.")));
                        };
                        let page: crate::setup_page::SetupPage = serde_json::from_value(info["page"].clone()).map_err(OutputError::config)?;
                        if let Some(restore) = &page.restore {
                            plugin.restore = Some(restore.clone());
                            plugin.restore_pending = false;
                        }
                        if spec.id == crate::effect_plugins::HUE && !info["hue"].is_null() {
                            emit(Update::Setup(info["hue"].clone()));
                        }
                        if changes_inventory && !plugin.restore_pending && info.get("hue").map_or(true, |v|!v.is_null()) { emit(Update::Inventory(plugin.inventory()?)); }
                        Ok(page)
                    })();
                    emit(Update::Page(ticket, result.map_err(|e: OutputError|e.message)));
                }
                Some(Request::Setup {
                    command,
                    changes_inventory,
                }) => {
                    if changes_inventory {
                        stop(&mut running, &mut plugin)?;
                    }
                    let Reply::Setup { info } = plugin.call(Call::Setup { command })? else {
                        return Err(OutputError::config(tr!("Invalid configuration response.", "Réponse de configuration invalide.")));
                    };
                    if changes_inventory {
                        emit(Update::Inventory(plugin.inventory()?));
                    }
                    emit(Update::Setup(info));
                }
                Some(Request::Inventory) => emit(Update::Inventory(plugin.inventory()?)),
                Some(Request::Start) if !running => {
                    emit(Update::Inventory(plugin.inventory()?));
                    plugin.lifecycle(Call::Start)?;
                    running = true;
                    emit(Update::Running(true));
                    next = Instant::now();
                }
                Some(Request::Start) => emit(Update::Running(true)),
                Some(Request::Stop) => stop(&mut running, &mut plugin)?,
                _ => {}
            }
            Ok(())
        })();
        if let Err(e) = result {
            emit(Update::Status(e.message));
        }
        if running && Instant::now() >= next {
            let snapshot = frame.lock().unwrap().clone();
            let fixtures = snapshot.outputs.get(&spec.id).cloned().unwrap_or_default();
            match plugin.call(Call::Write {
                revision: snapshot.revision,
                fixtures,
            }) {
                Ok(Reply::Written { errors }) => {
                    let message = errors
                        .iter()
                        .map(|e| format!("{} · {}", e.id, e.message))
                        .collect::<Vec<_>>()
                        .join(", ");
                    if message != last_diagnostic && !message.is_empty() {
                        emit(Update::Status(message.clone()));
                    }
                    last_diagnostic = message;
                }
                other => {
                    let mut message = other
                        .err()
                        .map_or_else(|| tr!("Invalid frame response.", "Réponse de trame invalide.").into(), |e| e.message);
                    if let Err(e) = stop(&mut running, &mut plugin) {
                        message.push_str(&tr_format!(" · Stop: {}", " · Arrêt : {}", e.message));
                    }
                    emit(Update::Status(message));
                }
            }
            next = Instant::now() + Duration::from_millis(25);
        }
    }
}
