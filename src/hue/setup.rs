use super::*;
use crate::setup_page::{Control, Poll, SetupPage};
use serde_json::{json, Value};
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Wizard {
    step: u8,
    found: Vec<String>,
    target: String,
    note: String,
    edit_area: String,
    original: BTreeSet<String>,
    draft: BTreeSet<String>,
    overflow: String,
    pending_ambient: BTreeSet<String>,
}

impl Hue {
    fn edit_area(&mut self, id: &str) -> Result<()> {
        let b = self.bridge()?;
        let zone = b.zones.iter().find(|z| z.id == id);
        if !id.is_empty() && zone.is_none() {
            return Err(OutputError::config(tr!(
                "Area unavailable.",
                "Zone indisponible."
            )));
        }
        let original: BTreeSet<_> = zone
            .into_iter()
            .flat_map(|z| &z.lamps)
            .map(|l| l.id.clone())
            .collect();
        self.wizard.pending_ambient.clear();
        self.wizard.original = original.clone();
        self.wizard.draft = original;
        self.wizard.edit_area = id.into();
        self.wizard.step = 5;
        Ok(())
    }
    fn restore(&mut self, cmd: &Value) -> Result<()> {
        if let Some(saved) = cmd.get("bridges") {
            let mut bridges: Vec<Bridge> =
                serde_json::from_value(saved.clone()).map_err(OutputError::config)?;
            let mut ips = BTreeSet::new();
            if bridges.iter().any(|b| !ips.insert(b.ip.clone())) {
                return Err(OutputError::config("Duplicate Hue Bridge"));
            }
            if let Err(e) = Bridge::refresh_all(&mut bridges) {
                self.wizard.note = e.message;
            }
            self.current = bridges
                .iter()
                .position(|b| Some(b.ip.as_str()) == cmd["id"].as_str())
                .unwrap_or(0);
            self.bridges = bridges;
        } else {
            self.connect(
                cmd["id"].as_str().unwrap_or("").into(),
                Some(cmd["areas"].as_str().unwrap_or("").into()),
            )?;
            self.bridges[self.current].omitted =
                serde_json::from_value(cmd["omitted"].clone()).unwrap_or_default();
        }
        Ok(())
    }
    pub(super) fn setup_page(&mut self, cmd: Value) -> Result<Value> {
        let op = cmd["page"].as_str().unwrap_or("");
        let id = cmd["id"].as_str().unwrap_or("");
        let mut changed = false;
        self.wizard.note.clear();
        match op {
            "open" => self.wizard.step = if self.bridges.is_empty() { 1 } else { 4 },
            "discover" => {
                self.wizard.step = 2;
                match hue::discover() {
                    Ok(found) => self.wizard.found = found,
                    Err(e) => self.wizard.note = e,
                }
            }
            "select" if self.wizard.found.iter().any(|ip| ip == id) => {
                self.wizard.target = id.into();
                self.wizard.step = 3;
            }
            "authenticate" if self.wizard.step == 3 => {
                let ip = self.wizard.target.clone();
                let result = if hue::paired(&ip) && self.connect(ip.clone(), None).is_ok() {
                    Ok(())
                } else {
                    hue::pair(&ip)
                        .map_err(OutputError::config)
                        .and_then(|_| self.connect(ip, None))
                };
                match result {
                    Ok(()) => {
                        self.wizard.step = 4;
                        changed = true;
                    }
                    Err(e) => self.wizard.note = e.message,
                }
            }
            "bridge" => {
                self.current = self
                    .bridges
                    .iter()
                    .position(|b| b.ip == id)
                    .ok_or_else(|| OutputError::config("Unknown bridge"))?;
                self.wizard.step = 4;
            }
            "remove" => {
                self.bridge()?;
                self.bridges.remove(self.current);
                self.current = 0;
                self.wizard.step = if self.bridges.is_empty() { 1 } else { 4 };
                changed = true;
            }
            "refresh" => {
                self.bridges
                    .get_mut(self.current)
                    .ok_or_else(|| OutputError::config("Unknown bridge"))?
                    .refresh()?;
                changed = true;
            }
            "area" if self.bridge()?.zones.iter().any(|z| z.id == id) => {
                let b = &mut self.bridges[self.current];
                b.selected = if b.selected == id {
                    String::new()
                } else {
                    id.into()
                };
                changed = true;
            }
            "edit" => self.edit_area(id)?,
            "member"
                if self.wizard.step == 5
                    && self
                        .bridge()?
                        .inventory
                        .iter()
                        .any(|l| l.id == id && l.renderer) =>
            {
                if !self.wizard.draft.remove(id) {
                    if self.wizard.draft.len() >= 10 {
                        self.wizard.overflow = id.into();
                        self.wizard.step = 6;
                    } else {
                        self.wizard.draft.insert(id.into());
                    }
                }
            }
            "back_edit" => self.wizard.step = 5,
            "save" | "save_and_discover"
                if matches!(self.wizard.step, 5 | 6)
                    && (1..=10).contains(&self.wizard.draft.len()) =>
            {
                let b = &mut self.bridges[self.current];
                let area = hue::save_area(
                    &b.ip,
                    &self.wizard.edit_area,
                    &self.wizard.draft,
                    &self.wizard.original,
                )
                .map_err(OutputError::config)?;
                b.selected = area;
                b.omitted.retain(|id| !self.wizard.draft.contains(id));
                b.ambient.append(&mut self.wizard.pending_ambient);
                b.ambient.retain(|id| !self.wizard.draft.contains(id));
                // The bridge has accepted the write. Persist its selection even if the readback fails.
                if let Err(e) = b.refresh() {
                    self.wizard.note = e.message;
                }
                self.wizard.step = if op == "save_and_discover" { 2 } else { 4 };
                if self.wizard.step == 2 {
                    self.wizard.found.clear();
                }
                changed = true;
            }
            "ambient_page" => self.wizard.step = 7,
            "ambient"
                if self.bridge()?.inventory.iter().any(|l| l.id == id)
                    && (!self.bridge()?.in_zone(id)
                        || self.wizard.step == 6 && id == self.wizard.overflow) =>
            {
                let b = &mut self.bridges[self.current];
                if self.wizard.step == 6 {
                    self.wizard.step = 5;
                    self.wizard.note = if b.in_zone(id) {
                        self.wizard.pending_ambient.insert(id.into());
                        tr!(
                            "Save your area to move this light to ambient lighting.",
                            "Enregistrez la zone pour passer cette lampe en ambiance."
                        )
                    } else {
                        b.ambient.insert(id.into());
                        tr!(
                            "Added to ambient lights.",
                            "Ajouté aux éclairages d’ambiance."
                        )
                    }
                    .into();
                } else if !b.ambient.remove(id) {
                    b.ambient.insert(id.into());
                }
                changed = true;
            }
            "restore" => {
                self.restore(&cmd)?;
                self.wizard.step = if self.bridges.is_empty() { 1 } else { 4 };
                changed = true;
            }
            _ => {
                return Err(OutputError::config(tr!(
                    "Unknown setup action.",
                    "Commande de configuration inconnue."
                )))
            }
        }
        let mut page = self.wizard_page();
        let b = self.bridges.get(self.current);
        if changed || op == "bridge" {
            page.restore =
                Some(json!({"page":"restore","id":b.map(|b| &b.ip),"bridges":self.bridges}));
        }
        let patch = if changed {
            self.fresh_inventory = true;
            Some(if b.is_some() {
                self.info()?
            } else {
                HueInfo::Patch {
                    ip: String::new(),
                    paired: false,
                    zones: vec![],
                    zone: String::new(),
                    inventory: vec![],
                    status: String::new(),
                }
            })
        } else {
            None
        };
        Ok(json!({"page":page,"hue":patch}))
    }
    fn wizard_page(&self) -> SetupPage {
        let step = self.wizard.step;
        let current = self.bridges.get(self.current);
        let (art,title,description) = match step {
            1 => ("network",tr!("Connect to Wi-Fi","Connexion au réseau"),tr!("Connect this computer to the same network as your Hue bridges.","Connectez cet ordinateur au même réseau que vos ponts Hue.")),
            2 => ("discovery",tr!("Choose a Hue Bridge","Choisir un pont Hue"),tr!("Bridges on this network are listed here.","Choisissez un pont sur ce réseau.")),
            3 => ("press",tr!("Press the round button","Appuyez sur le bouton rond"),tr!("Press the button on the selected bridge. Pairing is retried every five seconds.","Appuyez sur le bouton du pont choisi. Lightshow réessaie toutes les cinq secondes.")),
            5 => ("synced",tr!("Synchronized lights","Lampes synchronisées"),tr!("Choose up to ten lights. Save to update this Entertainment area on the bridge.","Choisissez jusqu’à dix lampes. Enregistrez pour appliquer vos choix à la zone de loisirs du pont.")),
            6 => ("synced",tr!("10-light limit reached","Limite de 10 lampes atteinte"),tr!("This bridge supports ten synchronized lights. Pair the extra light with another bridge, or use it for ambient lighting on this one.","Ce pont accepte dix lampes synchronisées. Appairez la lampe supplémentaire à un autre pont ou utilisez-la en ambiance sur celui-ci.")),
            7 => ("synced",tr!("Ambient lighting","Éclairage d’ambiance"),tr!("These lights react more slowly. They follow colors and slow fades. Fast or beat-synced effects cannot be reproduced accurately.","Ces lampes réagissent plus lentement. Elles suivent les couleurs et les fondus lents. Les effets rapides ou calés sur le tempo ne sont pas tous compatibles.")),
            _ => ("synced",tr!("Hue zones","Zones Hue"),tr!("Select one Entertainment area per bridge. All configured bridges play the show together.","Choisissez une zone de loisirs par pont. Tous les ponts configurés jouent le spectacle ensemble.")),
        };
        let mut page = SetupPage {
            illustration: art.into(),
            title: title.into(),
            description: description.into(),
            status: self.wizard.note.clone(),
            ..Default::default()
        };
        let parent = match step {
            2 if current.is_none() => Some((tr!("Network", "Réseau"), "open")),
            2 | 5 | 7 => Some((tr!("Hue zones", "Zones Hue"), "open")),
            3 => Some((tr!("Bridges", "Ponts Hue"), "discover")),
            6 => Some((tr!("Light selection", "Sélection des lampes"), "back_edit")),
            _ => None,
        };
        page.back = parent.map(|(label, op)| Control {
            label: label.into(),
            command: json!({"page":op}),
            ..Default::default()
        });
        let mut add =
            |label: String, op: &str, id: &str, checked: Option<bool>, changes_inventory: bool| {
                page.controls.push(Control {
                    label,
                    command: json!({"page":op,"id":id}),
                    checked,
                    changes_inventory,
                    ..Default::default()
                });
            };
        match step {
            1 => {
                add(
                    tr!("Find bridges", "Rechercher les ponts").into(),
                    "discover",
                    "",
                    None,
                    false,
                );
                page.controls.push(Control {
                    label: tr!("Windows Wi-Fi settings", "Réglages Wi-Fi de Windows").into(),
                    system_panel: Some("wifi".into()),
                    ..Default::default()
                });
            }
            2 => {
                for ip in &self.wizard.found {
                    add(format!("Hue Bridge · {ip}"), "select", ip, None, false);
                }
                if self.wizard.found.is_empty() && page.status.is_empty() {
                    page.status = tr!("Searching for bridges…", "Recherche des ponts…").into();
                }
                page.poll = Some(Poll {
                    interval_ms: 10000,
                    command: json!({"page":"discover"}),
                    changes_inventory: false,
                });
            }
            3 => {
                page.poll = Some(Poll {
                    interval_ms: 5000,
                    command: json!({"page":"authenticate"}),
                    changes_inventory: true,
                });
            }
            _ => {
                if let Some(b) = current {
                    match step {
                        5 => {
                            let name = b
                                .zones
                                .iter()
                                .find(|z| z.id == self.wizard.edit_area)
                                .map_or("Light Show", |z| z.name.as_str());
                            page.title = name.into();
                            page.description = tr_format!("{}/10 synchronized lights. Save to apply your selection to this bridge.", "{}/10 lampes synchronisées. Enregistrez pour appliquer votre sélection à ce pont.",self.wizard.draft.len());
                            if !self.wizard.draft.is_empty() {
                                add(
                                    tr!("Save area", "Enregistrer la zone").into(),
                                    "save",
                                    "",
                                    None,
                                    true,
                                );
                            }
                            for l in b.inventory.iter().filter(|l| l.renderer) {
                                add(
                                    l.name.clone(),
                                    "member",
                                    &l.id,
                                    Some(self.wizard.draft.contains(&l.id)),
                                    false,
                                );
                            }
                        }
                        6 => {
                            let id = &self.wizard.overflow;
                            let name = b
                                .inventory
                                .iter()
                                .find(|l| &l.id == id)
                                .map_or("", |l| l.name.as_str());
                            page.title = format!("{name} · 10/10");
                            add(
                                tr!("Add to ambient lighting", "Ajouter à l’ambiance").into(),
                                "ambient",
                                id,
                                None,
                                true,
                            );
                            if self.wizard.original == self.wizard.draft
                                && self.wizard.edit_area == b.selected
                            {
                                add(
                                    tr!("Configure another bridge", "Configurer un autre pont")
                                        .into(),
                                    "discover",
                                    "",
                                    None,
                                    false,
                                );
                            } else {
                                add(
                                    tr!(
                                        "Save these lights and configure another bridge",
                                        "Enregistrer ces lampes et configurer un autre pont"
                                    )
                                    .into(),
                                    "save_and_discover",
                                    "",
                                    None,
                                    true,
                                );
                            }
                        }
                        7 => {
                            for l in b.inventory.iter().filter(|l| !b.in_zone(&l.id)) {
                                add(
                                    l.name.clone(),
                                    "ambient",
                                    &l.id,
                                    Some(b.ambient.contains(&l.id)),
                                    true,
                                );
                            }
                        }
                        _ => {
                            page.title = format!("Hue · {}", b.ip);
                            if let Some(zone) = b.zone() {
                                add(
                                    tr_format!(
                                        "Edit {} · {}/10",
                                        "Modifier {} · {}/10",
                                        zone.name,
                                        zone.lamps.len()
                                    ),
                                    "edit",
                                    &zone.id,
                                    None,
                                    false,
                                );
                            }
                            if !b
                                .zones
                                .iter()
                                .any(|z| z.name.eq_ignore_ascii_case("Light Show"))
                            {
                                add(
                                    tr!("Create Light Show area", "Créer la zone Light Show")
                                        .into(),
                                    "edit",
                                    "",
                                    None,
                                    false,
                                );
                            }
                            add(
                                tr_format!(
                                    "Ambient lighting ({})",
                                    "Éclairage d’ambiance ({})",
                                    b.ambient_lamps().count()
                                ),
                                "ambient_page",
                                "",
                                None,
                                false,
                            );
                            for z in &b.zones {
                                add(
                                    z.name.clone(),
                                    "area",
                                    &z.id,
                                    Some(b.selected == z.id),
                                    true,
                                );
                            }
                            for other in self.bridges.iter().filter(|x| x.ip != b.ip) {
                                add(
                                    tr_format!(
                                        "Configure bridge {}",
                                        "Configurer le pont {}",
                                        other.ip
                                    ),
                                    "bridge",
                                    &other.ip,
                                    None,
                                    false,
                                );
                            }
                            add(
                                tr!("Add a bridge", "Ajouter un pont").into(),
                                "discover",
                                "",
                                None,
                                false,
                            );
                            add(
                                tr!("Refresh devices", "Actualiser les appareils").into(),
                                "refresh",
                                "",
                                None,
                                true,
                            );
                            add(
                                tr!(
                                    "Remove this bridge from Lightshow",
                                    "Retirer ce pont de Lightshow"
                                )
                                .into(),
                                "remove",
                                "",
                                None,
                                true,
                            );
                        }
                    }
                }
            }
        }
        page
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bridge(ip: &str, base: u32, count: usize) -> Bridge {
        let uuid = |n| format!("00000000-0000-0000-0000-{n:012x}");
        let zone = uuid(base);
        let mut lines = Vec::new();
        for i in 1..=count + 1 {
            lines.push(format!("L\t{}\tSpot {i}\t1\t1", uuid(base + i as u32)));
        }
        lines.push(format!("Z\t{zone}\t0\tStage"));
        for i in 1..=count {
            lines.push(format!("C\t{i}\t{}\tSpot {i}", uuid(base + i as u32)));
        }
        let (zones, inventory) = hue::decode_inventory(&lines.join("\n")).unwrap();
        Bridge {
            ip: ip.into(),
            selected: zone,
            zones,
            inventory,
            ..Default::default()
        }
    }

    #[test]
    fn overflow_preserves_ten_members_and_routes_extra_to_ambient() {
        let b = bridge("192.0.2.1", 100, 10);
        let extra = b
            .inventory
            .iter()
            .find(|l| l.name == "Spot 11")
            .unwrap()
            .id
            .clone();
        let zone = b.selected.clone();
        let mut hue = Hue {
            bridges: vec![b, bridge("192.0.2.2", 200, 2)],
            ..Default::default()
        };
        hue.setup_page(json!({"page":"edit","id":zone})).unwrap();
        let limit = hue.setup_page(json!({"page":"member","id":extra})).unwrap();
        assert_eq!(hue.wizard.draft.len(), 10);
        assert_eq!(hue.wizard.step, 6);
        assert_eq!(limit["page"]["back"]["command"]["page"], "back_edit");
        assert!(limit["page"]["controls"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["command"]["page"] == "discover"));
        let saved = hue
            .setup_page(json!({"page":"ambient","id":extra}))
            .unwrap();
        assert_eq!(
            saved["page"]["restore"]["bridges"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(saved["page"]["restore"]["bridges"][0]["ambient"][0], extra);
        assert_eq!(hue.inventory().unwrap().len(), 13);
        hue.setup_page(json!({"page":"bridge","id":"192.0.2.2"}))
            .unwrap();
        let second = hue.bridge().unwrap().selected.clone();
        hue.setup_page(json!({"page":"area","id":second})).unwrap();
        assert_eq!(hue.inventory().unwrap().len(), 11);
        assert_eq!(hue.bridges[0].selected, zone);
        let config: Vec<Bridge> =
            serde_json::from_value(saved["page"]["restore"]["bridges"].clone()).unwrap();
        assert_eq!(config[1].selected, second);
        assert!(config[0].ambient.contains(&extra));
    }

    #[test]
    fn ambient_inventory_distinguishes_color_and_white_lights() {
        let white = "00000000-0000-0000-0000-000000000001";
        let color = "00000000-0000-0000-0000-000000000002";
        let rows = format!("A\t{white}\tWhite\t0\t1\nA\t{color}\tColor\t1\t1");
        let (_, inventory) = hue::decode_inventory(&rows).unwrap();
        let bridge = Bridge {
            inventory,
            ambient: [white.to_owned(), color.to_owned()].into(),
            ..Default::default()
        };
        let mut hue = Hue { bridges: vec![bridge], fresh_inventory: true, ..Default::default() };
        let fixtures = hue.inventory().unwrap();
        assert_eq!(fixtures.len(), 2);
        for (id, rgb) in [(white, false), (color, true)] {
            let caps = &fixtures.iter().find(|fixture| fixture.id == id).unwrap().capabilities;
            assert_eq!(caps.rgb, rgb);
            assert!(caps.dimmer);
        }
    }

    #[test]
    fn bridge_local_addresses_receive_their_own_projected_colors() {
        let first = bridge("192.0.2.1", 100, 1);
        let mut second = bridge("192.0.2.2", 100, 1);
        second.qualified_ids = true;
        let local = &first.zone().unwrap().lamps[0].id;
        let red = [255, 0, 0];
        let blue = [0, 0, 255];
        let mut frame = Projection::new();
        for (b, color) in [(&first, red), (&second, blue)] {
            frame.insert(
                b.fixture_id(local),
                FixtureState::from_rgb(color, &Capabilities::default()),
            );
        }
        let mut hue = Hue::default();
        let mut receivers = Vec::new();
        for b in [&first, &second] {
            let zone = b.zone().unwrap();
            let (stream, receiver) = hue::Stream::loopback(zone.clone());
            hue.streams.push(RoutedStream::new(b, zone, stream));
            receivers.push(receiver);
        }
        hue.write(&frame).unwrap();
        for (receiver, color) in receivers.into_iter().zip([red, blue]) {
            let packet = receiver.join().unwrap().unwrap();
            assert_eq!(&packet[..9], b"HueStream");
            assert_eq!(
                &packet[53..],
                &[color[0], color[0], color[1], color[1], color[2], color[2]]
            );
        }
    }

    #[test]
    fn cancel_and_pairing_navigation_do_not_modify_membership() {
        let b = bridge("192.0.2.1", 100, 2);
        let first = b.zone().unwrap().lamps[0].id.clone();
        let zone = b.selected.clone();
        let mut hue = Hue {
            bridges: vec![b],
            ..Default::default()
        };
        hue.setup_page(json!({"page":"edit","id":zone})).unwrap();
        hue.setup_page(json!({"page":"member","id":first})).unwrap();
        let parent = hue.wizard_page().back.unwrap().command;
        let zones = hue.setup_page(parent).unwrap();
        assert!(zones["page"]["back"].is_null());
        assert_eq!(hue.wizard.step, 4);
        assert!(hue.bridge().unwrap().in_zone(&first));
        hue.wizard.step = 2;
        hue.wizard.found = vec!["192.0.2.2".into()];
        assert_eq!(hue.wizard_page().poll.unwrap().interval_ms, 10000);
        let selection = hue
            .setup_page(json!({"page":"select","id":"192.0.2.2"}))
            .unwrap();
        assert_eq!(selection["page"]["poll"]["interval_ms"], 5000);
        assert!(selection["page"]["restore"].is_null());
        assert_eq!(hue.bridge().unwrap().ip, "192.0.2.1");
    }
}
