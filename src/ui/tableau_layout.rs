use super::*;

#[derive(Default)]
pub struct Editor {
    pub nav: Navigation,
    pub first: usize,
    pub setup_first: usize,
    pub fixed_page: usize,
    pub device_page: usize,
    pub shortcut_group: usize,
    pub capture: Option<crate::shortcuts::Command>,
    pub pending_chord: Option<crate::shortcuts::Chord>,
    pub phase: f32,
    pub pad: usize,
    pub layer: usize,
}

pub fn source_choices(v: &View, default: &str) -> Vec<Choice> {
    let mut options = vec![Choice {
        id: String::new(),
        name: default.into(),
    }];
    for (i, name) in SOURCES
        .iter()
        .enumerate()
        .filter(|(i, _)| v.sources[*i].enabled)
    {
        options.push(Choice {
            id: i.to_string(),
            name: (*name).into(),
        });
    }
    options
}

pub fn desk(s: &mut Scene, v: &View, w: i32, h: i32, editor: &Editor) {
    let left = 172;
    let right = (w / 4).clamp(216, 300);
    let x = left + 28;
    let panel = w - right - 16;
    let width = panel - x - 16;
    s.fill(Rect::new(0, 51, left + 10, h - 51), RAIL);
    s.label(14, 66, left, tr!("RUN ORDER", "TABLEAUX"));
    let capacity = ((h - 284) / 40).max(1) as usize;
    let first = editor.first.min(v.tableaux.len().saturating_sub(capacity));
    for (row, (i, name)) in v
        .tableaux
        .iter()
        .enumerate()
        .skip(first)
        .take(capacity)
        .enumerate()
    {
        let y = 98 + row as i32 * 40;
        s.button(
            Rect::new(10, y, left - 5, 34),
            &format!("≡  {}   {name}", i + 1),
            i == v.current,
            Click::Tableau(i),
        );
    }
    if v.tableaux.len() > capacity {
        s.button(
            Rect::new(10, h - 178, 76, 30),
            "↑",
            false,
            Click::ScrollCues(-1),
        );
        s.button(
            Rect::new(91, h - 178, 76, 30),
            "↓",
            false,
            Click::ScrollCues(1),
        );
    }
    s.button(
        Rect::new(10, h - 136, left - 5, 34),
        tr!("+ New cue", "+ Nouveau tableau"),
        false,
        Click::Send(Action::NewTableau(false)),
    );
    s.button(
        Rect::new(10, h - 95, left - 5, 34),
        tr!("Duplicate", "Dupliquer"),
        false,
        Click::Send(Action::NewTableau(true)),
    );
    s.label(x, 65, width, tr!("CUE NAME", "NOM DU TABLEAU"));
    s.input(
        150,
        Rect::new(x, 92, width, 32),
        vec![],
        &v.tableaux[v.current],
    );
    s.label(x, 143, width, tr!("ROOM LAYOUT", "PLAN DE SALLE"));
    plan(s, v, Rect::new(x, 173, width, h - 275), true);
    let half = (width - 8) / 2;
    for (col, (id, label, default, selected)) in [
        (
            124,
            tr!("Tempo source", "Source de tempo"),
            tr!("Manual", "Manuel"),
            v.active_source,
        ),
        (
            151,
            tr!("Audio reaction", "Réaction audio"),
            tr!("Tempo source", "Source de tempo"),
            v.audio,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let bx = x + col as i32 * (half + 8);
        s.label(bx, h - 82, half, label);
        s.input(
            id,
            Rect::new(bx, h - 55, half, 31),
            source_choices(v, default),
            &selected.map(|i| i.to_string()).unwrap_or_default(),
        );
    }
    s.label(panel, 65, right, tr!("OUTPUT", "SORTIE"));
    s.input(
        142,
        Rect::new(panel, 92, right, 32),
        v.outputs
            .iter()
            .map(|p| Choice {
                id: p.id.clone(),
                name: p.name.clone(),
            })
            .collect(),
        &v.selected_output,
    );
    if let Some(p) = v.outputs.iter().find(|p| p.id == v.selected_output) {
        let on = !v.muted_outputs.contains(&p.id);
        s.button(
            Rect::new(panel, 133, right, 32),
            if on {
                tr!("✓ Output in cue", "✓ Sortie incluse")
            } else {
                tr!("Include output", "Inclure la sortie")
            },
            on,
            Click::Send(Action::IncludeOutput(p.id.clone(), !on)),
        );
        s.label(panel, 187, right, tr!("FIXTURE", "APPAREIL"));
        s.input(
            143,
            Rect::new(panel, 214, right, 32),
            p.devices.clone(),
            &p.selected_device,
        );
        if !p.selected_device.is_empty() {
            let local = &p.selected_device;
            let key = format!("{}/{local}", p.id);
            let kinds = [
                ("hue", tr!("Hue bulb", "Ampoule Hue")),
                ("moving", tr!("Moving head / DMX", "Lyre DMX")),
                ("strobe", tr!("Strobe", "Stroboscope")),
                ("projector", tr!("Projector", "Rétroprojecteur")),
                ("other", tr!("Other", "Autre")),
            ];
            let kind = v
                .fixture_types
                .get(&key)
                .map(String::as_str)
                .unwrap_or(if p.id == "hue" { "hue" } else { "other" });
            s.input(
                152,
                Rect::new(panel, 255, right, 31),
                kinds
                    .into_iter()
                    .map(|(id, name)| Choice {
                        id: id.into(),
                        name: name.into(),
                    })
                    .collect(),
                kind,
            );
            if p.patched.contains(local) {
                let included = !v.excluded.contains(&key);
                s.button(
                    Rect::new(panel, 301, right, 32),
                    if included {
                        tr!("✓ Fixture in cue", "✓ Appareil inclus")
                    } else {
                        tr!("Include fixture", "Inclure l’appareil")
                    },
                    included,
                    Click::Send(Action::IncludeFixture(key.clone(), !included)),
                );
                if p.active {
                    s.button(
                        Rect::new(panel, 342, right, 32),
                        tr!("Test fixture · 2 s", "Tester l’appareil · 2 s"),
                        false,
                        Click::Send(Action::TestFixture(key)),
                    );
                } else {
                    s.button(
                        Rect::new(panel, 342, right, 32),
                        tr!("Start output to test", "Démarrer la sortie"),
                        false,
                        Click::Send(Action::RunOutput(p.id.clone(), true)),
                    );
                }
            } else {
                s.button(
                    Rect::new(panel, 301, right, 32),
                    tr!("Choose devices…", "Choisir les appareils…"),
                    false,
                    Click::Page(5),
                );
            }
        }
        s.wrap(Rect::new(panel, 384, right, 52), &p.status);
    }
    s.label(panel, h - 145, right, tr!("EFFECTS", "EFFETS"));
    s.button(
        Rect::new(panel, h - 115, right, 36),
        tr!("Edit the 9 pads", "Configurer les 9 pads"),
        false,
        Click::Page(8),
    );
}

pub fn pads(s: &mut Scene, v: &View, w: i32, editor: &Editor) {
    let pad = editor.pad;
    let layers = &v.layers[pad];
    let selected = editor
        .layer
        .min(layers.len() + usize::from(v.pads[pad].is_some()));
    let left = 24;
    let grid = (w * 44 / 100).min(480);
    let x = left + grid + 32;
    let width = w - x - 24;
    s.text(
        Rect::new(left + 162, 53, w - 210, 32),
        &v.tableaux[v.current],
        24,
        600,
        INK,
    );
    s.label(left, 125, grid, tr!("NUMBER PAD", "PAVÉ NUMÉRIQUE"));
    for (row, slots) in [[6, 7, 8], [3, 4, 5], [0, 1, 2]].into_iter().enumerate() {
        for (col, slot) in slots.into_iter().enumerate() {
            let r = Rect::new(
                left + col as i32 * (grid / 3),
                166 + row as i32 * 78,
                grid / 3 - 6,
                70,
            );
            s.fill(r, if slot == pad { SURFACE } else { PANEL });
            if slot == pad {
                s.fill(Rect::new(r.left, r.top, 3, r.h()), ACCENT);
            }
            s.label(
                r.left + 10,
                r.top + 7,
                r.w() - 16,
                format!(
                    "{}   ·   {}",
                    slot + 1,
                    v.layers[slot].len() + usize::from(v.pads[slot].is_some())
                ),
            );
            s.text(
                Rect::new(r.left + 10, r.top + 28, r.w() - 16, 32),
                v.pads[slot].map(|i| v.effect_label(i)).unwrap_or("—"),
                15,
                600,
                INK,
            );
            s.hits.push((r, Click::EditPad(slot)));
        }
    }
    s.label(
        x,
        125,
        width,
        tr_format!("PAD {} · EFFECTS", "PAD {} · EFFETS", pad + 1),
    );
    let mut list: Vec<Choice> = v.pads[pad]
        .into_iter()
        .map(|i| Choice {
            id: "0".into(),
            name: v.effect_label(i).into(),
        })
        .collect();
    list.extend(layers.iter().enumerate().map(|(i, l)| {
        Choice {
            id: (i + 1).to_string(),
            name: v
                .scenarios
                .iter()
                .find(|s| s.id == l.effect)
                .map(|s| s.display_name())
                .unwrap_or(&l.effect)
                .into(),
        }
    }));
    list.push(Choice {
        id: list.len().to_string(),
        name: tr!("+ Add an effect", "+ Ajouter un effet").into(),
    });
    s.input(
        153,
        Rect::new(x, 166, width, 32),
        list,
        &selected.to_string(),
    );
    let id = if selected == 0 {
        v.pads[pad].map(|i| v.scenarios[i].id.as_str())
    } else {
        layers.get(selected - 1).map(|l| l.effect.as_str())
    };
    s.label(
        x,
        224,
        width,
        tr!("Choose from the library", "Choisir dans la bibliothèque"),
    );
    s.input(
        154,
        Rect::new(x, 252, width, 32),
        v.scenarios
            .iter()
            .enumerate()
            .map(|(i, e)| Choice {
                id: i.to_string(),
                name: e.display_name().into(),
            })
            .collect(),
        &id.and_then(|id| v.scenarios.iter().position(|s| s.id == id))
            .map(|i| i.to_string())
            .unwrap_or_default(),
    );
    if let Some(id) = id {
        if let Some(scenario) = v.scenarios.iter().find(|e| e.id == id) {
            if scenario.renderer.uses_timeline_palette() {
                s.label(x, 488, width, tr!("Cue palette", "Palette du tableau"));
                let choices = v.palettes.iter().enumerate().map(|(i, p)| Choice {
                    id: i.to_string(),
                    name: p.name.clone(),
                }).collect();
                s.input(157, Rect::new(x, 514, width, 32), choices, &v.palette.to_string());
            }
            if matches!(scenario.renderer, crate::scenarios::Renderer::FixedColor) {
                s.button(Rect::new(x, 439, width, 32), tr!("Configure fixtures…", "Configurer les appareils…"), false, Click::Page(FIXED_COLOR));
            }
            if scenario.renderer.has_fade() {
                let fade = v
                    .fades
                    .get(id)
                    .copied()
                    .unwrap_or(crate::engine::DEFAULT_FADE);
                s.button(
                    Rect::new(x, 439, 40, 32),
                    "−",
                    false,
                    Click::Send(Action::EffectFade(id.into(), fade.saturating_sub(10))),
                );
                s.label(
                    x + 54,
                    445,
                    116,
                    tr_format!("Fade {fade} %", "Fondu {fade} %"),
                );
                s.button(
                    Rect::new(x + 172, 439, 40, 32),
                    "+",
                    false,
                    Click::Send(Action::EffectFade(id.into(), fade.saturating_add(10))),
                );
            } else if scenario.renderer.uses_screen() {
                s.button(
                    Rect::new(x, 439, width, 32),
                    tr!("Select screen region…", "Choisir la zone de l’écran…"),
                    false,
                    Click::ScreenRegion,
                );
            }
        }
        let mut targets = vec![Choice {
            id: String::new(),
            name: tr!("All included fixtures", "Tous les appareils inclus").into(),
        }];
        for p in &v.outputs {
            targets.push(Choice {
                id: p.id.clone(),
                name: p.name.clone(),
            });
            targets.extend(
                p.devices
                    .iter()
                    .filter(|l| p.patched.contains(&l.id))
                    .map(|l| Choice {
                        id: format!("{}/{}", p.id, l.id),
                        name: format!("{} · {}", p.name, l.name),
                    }),
            );
        }
        let target = if selected == 0 {
            &v.pad_targets[pad]
        } else {
            &layers[selected - 1].target
        };
        s.label(x, 302, width, tr!("Target", "Cible"));
        s.input(155, Rect::new(x, 330, width, 32), targets, target);
        s.button(
            Rect::new(x, 391, width, 34),
            if selected == 0 {
                tr!("Clear pad", "Vider le pad")
            } else {
                tr!("Remove effect", "Retirer cet effet")
            },
            false,
            Click::Send(Action::SetLayer(pad, selected, None)),
        );
    }
    s.button(
        Rect::new(left, 435, grid, 36),
        tr!("Test pad", "Tester le pad"),
        false,
        Click::Send(Action::PlayPad(pad)),
    );
}
