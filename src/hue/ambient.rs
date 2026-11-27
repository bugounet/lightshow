use super::control;
use crate::effect_output::{Beam, FixtureError, Projection};
use std::{
    collections::BTreeMap,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

type Colors = BTreeMap<String, [u8; 3]>;

pub struct Route {
    pub device: String,
    pub fixture: String,
    pub rgb: bool,
}

/// Average a short window of frames. Keep at most one REST batch in flight per bridge.
pub struct Worker {
    ip: String,
    routes: Vec<Route>,
    sums: BTreeMap<String, [u64; 3]>,
    samples: u64,
    since: Instant,
    sent: Colors,
    pending: Option<JoinHandle<Result<Colors, String>>>,
    error: Option<String>,
}
impl Worker {
    pub fn new(ip: String, routes: Vec<Route>) -> Self {
        Self {
            ip,
            sums: routes.iter().map(|route| (route.device.clone(), [0; 3])).collect(),
            routes,
            samples: 0,
            since: Instant::now(),
            sent: Colors::new(),
            pending: None,
            error: None,
        }
    }
    fn finish(&mut self) {
        if let Some(handle) = self.pending.take() {
            match handle
                .join()
                .unwrap_or_else(|_| Err("Hue REST worker".into()))
            {
                Ok(changes) => {
                    self.sent.extend(changes);
                    self.error = None;
                }
                Err(error) => {
                    self.sent.clear();
                    self.error = Some(error);
                }
            }
        }
    }
    pub fn update(&mut self, frame: &Projection) -> Option<FixtureError> {
        if self.pending.as_ref().is_some_and(|p| p.is_finished()) {
            self.finish();
        }
        for route in &self.routes {
            let sum = self.sums.get_mut(&route.device).unwrap();
            let rgb = match frame.get(&route.fixture) {
                Some(state) if route.rgb => state.rgb(),
                Some(state) => match state.beam {
                    Beam::Lit { level, .. } => [level; 3],
                    Beam::Dark => [0; 3],
                },
                None => [0; 3],
            };
            for (total, channel) in sum.iter_mut().zip(rgb) {
                *total += u64::from(channel);
            }
        }
        self.samples += 1;
        if self.pending.is_none() && self.since.elapsed() >= Duration::from_secs(2) {
            let mut changes = Colors::new();
            for (id, sum) in &mut self.sums {
                let rgb = sum.map(|v| (v / self.samples) as u8);
                if self.sent.get(id) != Some(&rgb) {
                    changes.insert(id.clone(), rgb);
                }
                *sum = [0; 3];
            }
            self.samples = 0;
            self.since = Instant::now();
            if !changes.is_empty() {
                let ip = self.ip.clone();
                self.pending = Some(thread::spawn(move || {
                    control(&ip, "ambient", &serde_json::json!(changes).to_string())?;
                    Ok(changes)
                }));
            }
        }
        self.error.as_ref().map(|message| FixtureError {
            id: self.ip.clone(),
            message: message.clone(),
        })
    }
    pub fn stop(mut self) -> Result<(), String> {
        self.finish();
        let dark: Colors = self.sums.into_keys().map(|id| (id, [0; 3])).collect();
        control(&self.ip, "ambient", &serde_json::json!(dark).to_string()).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect_output::{Capabilities, FixtureState};

    #[test]
    fn white_light_uses_the_dimmer_level_once() {
        let routes = ["white", "color"].map(|id| Route {
            device: id.into(), fixture: id.into(), rgb: id == "color",
        });
        let mut worker = Worker::new(String::new(), routes.into());
        let mut frame = Projection::new();
        for route in &worker.routes {
            let caps = Capabilities { rgb: route.rgb, dimmer: true, ..Default::default() };
            frame.insert(route.fixture.clone(), FixtureState::from_rgb([128, 32, 64], &caps));
        }
        worker.update(&frame);
        assert_eq!(worker.sums["white"], [128; 3]);
        assert_eq!(worker.sums["color"], [128, 32, 64]);
    }
}
