//! Patch the plugin inventories into the room and apply worker notifications.
use crate::{
    effect_plugins::{HueInfo, HUE, SIMULATION},
    output::{Request, Update},
    patch, Choice, Desk,
};

impl Desk {
    pub(crate) fn rebuild_scene(&mut self) {
        let mut devices = Vec::new();
        self.capabilities.clear();
        for spec in &self.output.manifests {
            let plugin = self
                .view
                .outputs
                .iter_mut()
                .find(|p| p.id == spec.id)
                .unwrap();
            let available = self
                .fixtures
                .get(&spec.id)
                .map(Vec::as_slice)
                .unwrap_or_default();
            let builtin = matches!(spec.id.as_str(), HUE | SIMULATION);
            let mut candidates: Vec<_> = available.iter().map(|f| f.id.clone()).collect();
            if !builtin {
                let prefix = format!("{}/", spec.id);
                let overrides = self
                    .prefs
                    .effect_patch
                    .iter()
                    .filter(|(_, on)| **on)
                    .filter_map(|(key, _)| key.strip_prefix(&prefix));
                for local in spec.fixtures.iter().map(String::as_str).chain(overrides) {
                    if !candidates.iter().any(|id| id == local) {
                        candidates.push(local.into());
                    }
                }
            }
            plugin.devices.clear();
            plugin.patched.clear();
            for id in &candidates {
                let key = format!("{}/{id}", spec.id);
                let fixture = available.iter().find(|f| f.id == *id);
                let name = fixture
                    .map(|f| f.name.clone())
                    .unwrap_or_else(|| tr_format!("{id} · unavailable", "{id} · indisponible"));
                plugin.devices.push(Choice {
                    id: id.clone(),
                    name: name.clone(),
                });
                let included = self
                    .prefs
                    .effect_patch
                    .get(&key)
                    .copied()
                    .unwrap_or(builtin || spec.fixtures.contains(id));
                if !included {
                    continue;
                }
                plugin.patched.push(id.clone());
                if (self.view.simulation && spec.id != SIMULATION)
                    || (spec.id == SIMULATION && !plugin.active)
                {
                    continue;
                }
                if let Some(f) = fixture {
                    self.capabilities
                        .insert(key.clone(), f.capabilities.clone());
                }
                if builtin && !self.prefs.positions.contains_key(&key) {
                    if let Some(&position) = self.prefs.positions.get(id) {
                        self.prefs.positions.insert(key.clone(), position);
                        self.dirty = true;
                    }
                }
                devices.push((key, name));
            }
            if !candidates.contains(&plugin.selected_device) {
                plugin.selected_device = candidates.into_iter().next().unwrap_or_default();
            }
        }
        // Keep a fixture at its current position when another inventory changes.
        for lamp in &self.lamps {
            self.prefs
                .positions
                .entry(lamp.id.clone())
                .or_insert((lamp.x, lamp.y));
        }
        self.view.light_devices = self.capabilities.iter()
            .filter(|(_, caps)| caps.rgb || caps.dimmer)
            .map(|(id, caps)| (id.clone(), caps.rgb)).collect();
        if !self.view.light_devices.contains_key(&self.view.fixed_selected) {
            self.view.fixed_selected = self.view.light_devices.keys().next().cloned().unwrap_or_default();
        }
        self.lamps = patch(&self.prefs, devices);
    }

    pub(crate) fn light_events(&mut self) {
        let mut changed = false;
        while let Ok((id, msg)) = self.output.events.try_recv() {
            let Some(plugin) = self.view.outputs.iter_mut().find(|p| p.id == id) else {
                continue;
            };
            match msg {
                Update::Page(ticket,result) => {
                    if let Ok(page) = &result {
                        if let Some(restore) = &page.restore {
                            self.prefs.plugin_restore.insert(id.clone(),restore.clone());
                            self.dirty = true;
                        }
                    }
                    if let Some(session) = self.setup_session.as_mut().filter(|s|s.ticket==ticket && s.output==id) {
                        session.pending = false;
                        self.view.setup_pending = false;
                        match result {
                            Ok(page) => self.view.setup_content = Some(page),
                            Err(e) => {
                                plugin.status = e.clone();
                                self.view.setup_content.get_or_insert_with(Default::default).status = e;
                            }
                        }
                    } else if let Err(error) = result { plugin.status = error; }
                }
                Update::Inventory(fixtures) => {
                    self.fixtures.insert(id, fixtures);
                    changed = true;
                }
                Update::Status(message) => {
                    plugin.status = message.clone();
                    if matches!(id.as_str(), HUE | SIMULATION) {
                        self.view.bridge_status = message;
                    }
                }
                Update::Running(on) => {
                    plugin.active = on;
                    plugin.status = if on {
                        tr!("Output active.", "Sortie active.")
                    } else {
                        tr!("Output stopped.", "Sortie arrêtée.")
                    }
                    .into();
                    if id == HUE {
                        self.view.streaming = on;
                    } else if id == SIMULATION {
                        self.view.simulation = on && self.wants_simulation;
                        self.prefs.sim = self.view.simulation;
                        self.dirty = true;
                        changed = true;
                    }
                    if matches!(id.as_str(), HUE | SIMULATION) {
                        self.view.bridge_status = plugin.status.clone();
                    }
                }
                Update::Setup(value) => match serde_json::from_value(value) {
                    Ok(HueInfo::Found(ips)) => {
                        self.view.bridge_status = if ips.is_empty() {
                            tr!("No bridge found. Check the network connection.", "Aucun pont découvert. Vérifiez la connexion au réseau.")
                        } else {
                            tr!("Select a bridge, then press its button.", "Sélectionnez un pont puis appuyez sur son bouton.")
                        }
                        .into();
                    }
                    Ok(HueInfo::Patch {
                        ip,
                        paired,
                        zone,
                        status,
                        ..
                    }) => {
                        self.prefs.ip = ip;
                        self.view.paired = paired;
                        self.prefs.zone = zone;
                        self.view.bridge_status = status;
                        if self.view.simulation && !self.wants_simulation {
                            self.output.request(SIMULATION, Request::Stop);
                        }
                        changed = true;
                        self.dirty = true;
                    }
                    Err(e) => plugin.status = tr_format!("Unreadable configuration response · {e}", "Réponse de configuration illisible · {e}"),
                },
            }
        }
        if changed {
            self.rebuild_scene();
        }
    }
}
