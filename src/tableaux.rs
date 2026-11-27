use super::*;
use preferences::{Layer, Tableau};

impl Desk {
    pub(super) fn refresh_tableaux(&mut self) {
        self.view.current = self.prefs.current;
        self.view.tableaux = self
            .prefs
            .tableaux
            .iter()
            .map(|cue| cue.name.clone())
            .collect();
        self.view.layers = self.prefs.layers.clone();
        self.view.pad_targets = self.prefs.pad_targets.clone();
        self.view.excluded = self.prefs.excluded.clone();
        self.view.muted_outputs = self.prefs.muted_outputs.clone();
        self.view.audio = self.prefs.audio;
    }

    pub(super) fn select_tableau(&mut self, index: usize) {
        if index >= self.prefs.tableaux.len() || index == self.prefs.current {
            return;
        }
        let old_sources = (self.prefs.active, self.prefs.audio);
        self.capture_fixed_hold();
        self.prefs.current = index;
        self.engine.fixed_colors = Arc::new(self.prefs.fixed_colors.clone());
        self.view.fixed_colors = self.engine.fixed_colors.clone();
        let p = &self.prefs;
        let effect = self
            .library
            .index(&p.scenario)
            .or_else(|| self.library.index(&p.fallback))
            .unwrap_or(0);
        self.view.effect = effect;
        self.engine.scenario = self.library.scenarios[effect].clone();
        self.engine.fade = p.fade(&self.engine.scenario.id);
        self.engine.clear_wave_starts();
        self.view.fade = self.engine.fade;
        self.view.fades = p.fades.clone();
        self.view.screen_radius = p.screen_radius.clamp(2, 50);
        self.screen_region = p.screen_region.map(ui::win32::Rect::from_edges);
        self.view.palette = p.palette;
        self.engine.palette = p.palette;
        self.view.manual_bpm = p.bpm;
        self.view.chosen = p.chosen;
        self.engine.chosen = p.chosen;
        self.view.intensity = p.intensity;
        self.engine.intensity = p.intensity;
        self.view.ambient_mode = p.ambient_mode;
        self.view.ambient_fixed = p.ambient_fixed;
        self.view.ambient_sound = p.ambient_sound;
        self.view.rotation_background = p.rotation_background;
        self.engine.rotation_background = p.rotation_background;
        self.view.wave_direction = p.wave_direction;
        self.engine.wave_direction = p.wave_direction;
        self.identify_until = 0.;
        self.start_display_fade(1.0);
        self.refresh_tableaux();
        self.update_pads();
        if self.prefs.done {
            self.bind();
        }
        if old_sources != (self.prefs.active, self.prefs.audio) {
            self.listen();
        }
    }

    pub(super) fn new_tableau(&mut self, duplicate: bool) {
        let mut cue = if duplicate {
            (*self.prefs).clone()
        } else {
            Tableau::default()
        };
        cue.name = if duplicate {
            tr_format!("{} copy", "{} (copie)", cue.name)
        } else {
            tr_format!("Cue {}", "Tableau {}", self.prefs.tableaux.len() + 1)
        };
        let index = self.prefs.current + 1;
        self.prefs.tableaux.insert(index, cue);
        self.select_tableau(index);
    }

    pub(super) fn reorder(&mut self, from: usize, to: usize) {
        if from >= self.prefs.tableaux.len() || to >= self.prefs.tableaux.len() {
            return;
        }
        let current = self.prefs.current;
        self.prefs.current = if current == from {
            to
        } else if from < current && current <= to {
            current - 1
        } else if to <= current && current < from {
            current + 1
        } else {
            current
        };
        let cue = self.prefs.tableaux.remove(from);
        self.prefs.tableaux.insert(to, cue);
        self.refresh_tableaux();
    }

    pub(super) fn set_layer(&mut self, pad: usize, layer: usize, effect: Option<usize>) {
        if pad >= 9 {
            return;
        }
        if layer == 0 {
            self.apply(Action::AssignPad(pad, effect));
            return;
        }
        if self.prefs.pads[pad].is_none() {
            return;
        }
        let layers = &mut self.prefs.layers[pad];
        let index = layer - 1;
        if let Some(scenario) = effect.and_then(|i| self.library.scenarios.get(i)) {
            if index == layers.len() {
                layers.push(Layer {
                    effect: scenario.id.clone(),
                    target: String::new(),
                });
            } else if let Some(layer) = layers.get_mut(index) {
                layer.effect = scenario.id.clone();
            }
        } else if index < layers.len() {
            layers.remove(index);
        }
        self.refresh_tableaux();
    }

    pub(super) fn uses_screen(&self) -> bool {
        self.engine.scenario.renderer.uses_screen()
            || self.prefs.playing_pad.is_some_and(|pad| {
                self.prefs.layers[pad]
                    .iter()
                    .filter_map(|l| self.library.index(&l.effect))
                    .any(|i| self.library.scenarios[i].renderer.uses_screen())
            })
    }

    pub(super) fn render_layers(&self, screen: Option<&[Rgb]>, darkness: f32, level: f32) -> (Vec<Rgb>, Vec<bool>) {
        let pad = self.prefs.playing_pad;
        let mut colors = vec![[0; 3]; self.lamps.len()];
        // On startup there may be no known color for an unchecked fixture.
        // Omit its command unless another layer contributes to the same fixture.
        let mut keep_output = vec![false; self.lamps.len()];
        let mut contributed = vec![false; self.lamps.len()];
        let mut render = |scenario: &scenarios::Scenario, target: &str| {
            let fixed = matches!(scenario.renderer, Renderer::FixedColor);
            let mut lamps = Vec::new();
            let mut indices = Vec::new();
            for (i, lamp) in self.lamps.iter().enumerate() {
                let output = lamp.id.split_once('/').map_or("", |(output, _)| output);
                if self.prefs.excluded.contains(&lamp.id)
                    || self.prefs.muted_outputs.contains(output)
                    || !(target.is_empty() || target == output || target == lamp.id)
                {
                    continue;
                }
                if fixed && !self.view.light_devices.contains_key(&lamp.id) {
                    keep_output[i] = true;
                    continue;
                }
                indices.push(i);
                lamps.push(lamp.clone());
            }
            let sample = screen.map(|pixels| indices.iter().map(|&i| pixels[i]).collect());
            let mut engine = self.engine.clone();
            engine.fade = self.prefs.fade(&scenario.id);
            let rendered = scenario.render(&engine, &lamps, self.view.beat, sample, darkness);
            for (index, color) in indices.into_iter().zip(rendered) {
                let id = &self.lamps[index].id;
                if fixed && self.prefs.fixed_colors.get(id).is_some_and(|s| !s.enabled)
                    && !self.engine.fixed_hold.contains_key(id)
                {
                    keep_output[index] = true;
                    continue;
                }
                contributed[index] = true;
                let color = if fixed { self.view.preview_color(id, color) } else { color };
                let color = if !fixed && level < 1. { mix([0; 3], color, level) } else { color };
                for (channel, value) in colors[index].iter_mut().zip(color) {
                    *channel = (*channel).max(value);
                }
            }
        };
        render(
            &self.engine.scenario,
            pad.map_or("", |i| &self.prefs.pad_targets[i]),
        );
        if let Some(pad) = pad {
            for layer in &self.prefs.layers[pad] {
                if let Some(index) = self.library.index(&layer.effect) {
                    render(&self.library.scenarios[index], &layer.target);
                }
            }
        }
        for (keep, used) in keep_output.iter_mut().zip(contributed) {
            *keep &= !used;
        }
        (colors, keep_output)
    }
}
