//! Plugins shipped inside the executable, exposed through --effect-output.
use crate::{effect_output::*, hue};

use serde::{Deserialize, Serialize};

#[path = "hue/setup.rs"]
mod hue_setup;
pub const HUE: &str = "hue";
pub const SIMULATION: &str = "simulation";

pub struct Builtin {
    pub id: &'static str,
    pub name: &'static str,
    pub setup_page: Option<fn() -> serde_json::Value>,
    create: fn() -> Box<dyn EffectOutput>,
}
pub const BUILTINS: &[Builtin] = &[
    Builtin {
        id: HUE,
        name: "Philips Hue",
        setup_page: Some(|| serde_json::json!({"page":"open"})),
        create: || Box::new(Hue::default()),
    },
    Builtin {
        id: SIMULATION,
        name: "Simulation",
        setup_page: None,
        create: || Box::new(Simulation::default()),
    },
];
pub fn builtin(kind: &str) -> Option<Box<dyn EffectOutput>> {
    BUILTINS.iter().find(|p| p.id == kind).map(|p| (p.create)())
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HueCommand {
    Discover,
    Pair(String),
    Restore(String, String),
    Refresh,
    Zone(String),
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HueInfo {
    Found(Vec<String>),
    Patch {
        ip: String,
        paired: bool,
        zones: Vec<(String, String)>,
        zone: String,
        inventory: Vec<(String, String)>,
        status: String,
    },
}

#[derive(Default)]
struct Simulation {
    active: bool,
}
impl EffectOutput for Simulation {
    fn inventory(&mut self) -> Result<Vec<Fixture>> {
        Ok([
            tr!("Front right", "Avant droit"),
            tr!("Rear right", "Arrière droit"),
            tr!("Rear left", "Arrière gauche"),
            tr!("Front left", "Avant gauche"),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, name)| Fixture::rgb(format!("demo-{i}"), name.into()))
        .collect())
    }
    fn start(&mut self) -> Result<()> {
        self.active = true;
        Ok(())
    }
    fn write(&mut self, _frame: &Projection) -> Result<Vec<FixtureError>> {
        if !self.active {
            return Err(OutputError::config(tr!(
                "Simulation stopped.",
                "Simulation arrêtée."
            )));
        }
        Ok(vec![])
    }
    fn stop(&mut self) -> Result<()> {
        self.active = false;
        Ok(())
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
struct Bridge {
    ip: String,
    selected: String,
    qualified_ids: bool,
    omitted: std::collections::BTreeSet<String>,
    ambient: std::collections::BTreeSet<String>,
    #[serde(skip)]
    zones: Vec<hue::Zone>,
    #[serde(skip)]
    inventory: Vec<hue::Lamp>,
}
impl Bridge {
    fn fixture_id(&self, device: &str) -> String {
        if self.qualified_ids {
            format!("{}:{device}", self.ip)
        } else {
            device.to_owned()
        }
    }
    fn refresh(&mut self) -> Result<()> {
        let (zones, lamps) = hue::zones(&self.ip).map_err(OutputError::transport)?;
        self.zones = zones;
        self.inventory = lamps;
        Ok(())
    }
    fn refresh_all(bridges: &mut [Bridge]) -> Result<()> {
        std::thread::scope(|scope| {
            let jobs: Vec<_> = bridges
                .iter_mut()
                .map(|b| scope.spawn(|| b.refresh()))
                .collect();
            let errors: Vec<_> = jobs
                .into_iter()
                .filter_map(|job| job.join().unwrap().err().map(|e| e.message))
                .collect();
            if errors.is_empty() {
                Ok(())
            } else {
                Err(OutputError::transport(errors.join(" · ")))
            }
        })
    }
    fn zone(&self) -> Option<&hue::Zone> {
        self.zones.iter().find(|z| z.id == self.selected)
    }
    fn in_zone(&self, id: &str) -> bool {
        self.zone()
            .is_some_and(|z| z.lamps.iter().any(|l| l.id == id))
    }
    fn ambient_lamps(&self) -> impl Iterator<Item = &hue::Lamp> {
        self.inventory.iter().filter(|lamp| self.ambient.contains(&lamp.id) && !self.in_zone(&lamp.id))
    }
}
struct RoutedStream {
    stream: hue::Stream,
    // A bridge addresses its own devices; the desk addresses the combined inventory.
    routes: Vec<(String, String)>,
}
impl RoutedStream {
    fn new(bridge: &Bridge, zone: &hue::Zone, stream: hue::Stream) -> Self {
        let routes = zone
            .lamps
            .iter()
            .map(|l| (l.id.clone(), bridge.fixture_id(&l.id)))
            .collect();
        Self { stream, routes }
    }
}
fn routed_colors(routes: &[(String, String)], frame: &Projection) -> Vec<(String, [u8; 3])> {
    routes
        .iter()
        .filter_map(|(local, fixture)| frame.get(fixture).map(|s| (local.clone(), s.rgb())))
        .collect()
}
#[derive(Default)]
struct Hue {
    bridges: Vec<Bridge>,
    current: usize,
    fresh_inventory: bool,
    streams: Vec<RoutedStream>,
    ambient_workers: Vec<hue::ambient::Worker>,
    wizard: hue_setup::Wizard,
}
impl Hue {
    fn bridge(&self) -> Result<&Bridge> {
        self.bridges.get(self.current).ok_or_else(|| {
            OutputError::config(tr!("Choose a bridge first.", "Choisissez d’abord un pont."))
        })
    }
    fn connect(&mut self, ip: String, selected: Option<String>) -> Result<()> {
        if !hue::paired(&ip) {
            return Err(OutputError::config(tr!(
                "Pair the bridge first.",
                "Appairez d’abord le pont."
            )));
        }
        let existing = self.bridges.iter().position(|b| b.ip == ip);
        let mut b = existing
            .map(|i| self.bridges[i].clone())
            .unwrap_or_else(|| Bridge {
                ip,
                qualified_ids: !self.bridges.is_empty(),
                ..Default::default()
            });
        b.refresh()?;
        if let Some(ids) = selected {
            b.selected = ids
                .split(',')
                .find(|id| b.zones.iter().any(|z| z.id == *id))
                .unwrap_or("")
                .into();
        } else if existing.is_none() && b.zones.len() == 1 {
            b.selected.clone_from(&b.zones[0].id);
        }
        match existing {
            Some(i) => {
                self.bridges[i] = b;
                self.current = i;
            }
            None => {
                self.current = self.bridges.len();
                self.bridges.push(b);
            }
        }
        Ok(())
    }
    fn configure(&mut self, cmd: HueCommand) -> Result<HueInfo> {
        if matches!(cmd, HueCommand::Discover) {
            return Ok(HueInfo::Found(
                hue::discover().map_err(OutputError::transport)?,
            ));
        }
        self.stop()?;
        match cmd {
            HueCommand::Pair(ip) => {
                hue::pair(&ip).map_err(OutputError::config)?;
                self.connect(ip, None)?;
            }
            HueCommand::Restore(ip, zone) => self.connect(ip, Some(zone))?,
            HueCommand::Refresh => {
                Bridge::refresh_all(&mut self.bridges)?;
            }
            HueCommand::Zone(id) => {
                if !self.bridge()?.zones.iter().any(|z| z.id == id) {
                    return Err(OutputError::config(tr!("Unknown area.", "Zone inconnue.")));
                }
                self.bridges[self.current].selected = id;
            }
            HueCommand::Discover => unreachable!(),
        }
        self.fresh_inventory = true;
        self.info()
    }
    fn info(&self) -> Result<HueInfo> {
        let b = self.bridge()?;
        Ok(HueInfo::Patch {
            ip: b.ip.clone(),
            paired: true,
            zones: b
                .zones
                .iter()
                .map(|z| (z.id.clone(), z.name.clone()))
                .collect(),
            zone: b.selected.clone(),
            inventory: b
                .inventory
                .iter()
                .map(|l| (l.id.clone(), l.name.clone()))
                .collect(),
            status: tr_format!(
                "{} configured bridge(s)",
                "{} pont(s) configuré(s)",
                self.bridges.len()
            ),
        })
    }
}
impl EffectOutput for Hue {
    fn initialize(&mut self, config: serde_json::Value) -> Result<()> {
        if config.is_null() || config.as_object().is_some_and(|o| o.is_empty()) {
            return Ok(());
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Config {
            ip: String,
            zone: String,
        }
        let c: Config = serde_json::from_value(config).map_err(OutputError::config)?;
        self.configure(HueCommand::Restore(c.ip, c.zone))?;
        if self.bridge()?.zone().is_none() {
            return Err(OutputError::config(tr!(
                "Configured area not found.",
                "Zone configurée introuvable."
            )));
        }
        Ok(())
    }
    fn setup(&mut self, request: serde_json::Value) -> Result<serde_json::Value> {
        if request.get("page").is_some() {
            return self.setup_page(request);
        }
        let cmd = serde_json::from_value(request).map_err(OutputError::config)?;
        serde_json::to_value(self.configure(cmd)?).map_err(OutputError::config)
    }
    fn inventory(&mut self) -> Result<Vec<Fixture>> {
        if !std::mem::take(&mut self.fresh_inventory)
            && self.streams.is_empty()
            && self.ambient_workers.is_empty()
        {
            Bridge::refresh_all(&mut self.bridges)?;
        }
        let mut fixtures = Vec::new();
        for b in &self.bridges {
            for l in &b.inventory {
                let ambient = b.ambient.contains(&l.id) && !b.in_zone(&l.id);
                if ambient || (b.in_zone(&l.id) && !b.omitted.contains(&l.id)) {
                    let name = if ambient {
                        tr_format!("{} · ambient", "{} · ambiance", l.name)
                    } else {
                        l.name.clone()
                    };
                    let id = b.fixture_id(&l.id);
                    fixtures.push(if ambient {
                        Fixture { id, name, capabilities: l.ambient_capabilities.clone() }
                    } else {
                        Fixture::rgb(id, name)
                    });
                }
            }
        }
        Ok(fixtures)
    }
    fn start(&mut self) -> Result<()> {
        if !self.streams.is_empty() || !self.ambient_workers.is_empty() {
            return Ok(());
        }
        let streams = std::thread::scope(|scope| -> Result<Vec<RoutedStream>> {
            let mut jobs = Vec::new();
            for bridge in &self.bridges {
                if bridge.selected.is_empty() {
                    continue;
                }
                let zone = bridge.zone().ok_or_else(|| {
                    OutputError::config(tr!(
                        "Selected area unavailable.",
                        "Zone sélectionnée indisponible."
                    ))
                })?;
                jobs.push(scope.spawn(move || {
                    let stream = hue::Stream::start(&bridge.ip, zone).map_err(|e| {
                        OutputError::transport(format!("{} · {} · {e}", bridge.ip, zone.name))
                    })?;
                    Ok(RoutedStream::new(bridge, zone, stream))
                }));
            }
            jobs.into_iter().map(|job| job.join().unwrap()).collect()
        })?;
        for b in &self.bridges {
            let ids: Vec<_> = b
                .ambient_lamps()
                .map(|lamp| hue::ambient::Route {
                    device: lamp.id.clone(),
                    fixture: b.fixture_id(&lamp.id),
                    rgb: lamp.ambient_capabilities.rgb,
                })
                .collect();
            if !ids.is_empty() {
                self.ambient_workers
                    .push(hue::ambient::Worker::new(b.ip.clone(), ids));
            }
        }
        if streams.is_empty() && self.ambient_workers.is_empty() {
            return Err(OutputError::config(tr!(
                "Choose a zone or ambient lights.",
                "Choisissez une zone ou des éclairages d’ambiance."
            )));
        }
        self.streams = streams;
        Ok(())
    }
    fn write(&mut self, frame: &Projection) -> Result<Vec<FixtureError>> {
        if self.streams.is_empty() && self.ambient_workers.is_empty() {
            return Err(OutputError::config(tr!(
                "Output stopped.",
                "Sortie arrêtée."
            )));
        }
        for route in &mut self.streams {
            route
                .stream
                .send(&routed_colors(&route.routes, frame))
                .map_err(OutputError::transport)?;
        }
        let mut errors = Vec::new();
        for worker in &mut self.ambient_workers {
            errors.extend(worker.update(frame));
        }
        Ok(errors)
    }
    fn stop(&mut self) -> Result<()> {
        let mut errors = Vec::new();
        for mut stream in self.streams.drain(..) {
            if let Err(e) = stream.stream.send(&[]) {
                errors.push(e);
            }
            if let Err(e) = stream.stream.stop() {
                errors.push(e);
            }
        }
        for worker in self.ambient_workers.drain(..) {
            if let Err(e) = worker.stop() {
                errors.push(e);
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(OutputError::transport(errors.join(" · ")))
        }
    }
}
