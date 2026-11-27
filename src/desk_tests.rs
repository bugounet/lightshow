use super::*;

fn await_simulation(desk: &mut Desk) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !desk.view.simulation {
        desk.events();
        assert!(Instant::now() < deadline, "Activating simulation");
        thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(desk.lamps.len(), 4);
}

#[test]
fn installed_plugin_shares_the_scene_and_receives_only_its_patched_fixture() {
    use std::{fs, path::PathBuf};
    let dir = std::env::temp_dir().join(format!("lightshow-plugin-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let log = dir.join("writes.jsonl");
    let plugin = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/effect-output.ps1");
    let powershell = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
        .join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let manifest = serde_json::json!({
        "version":1,"id":"test.dimmer","name":"Dimmer", "executable":powershell,
        "args":["-NoProfile","-NonInteractive","-ExecutionPolicy","Bypass","-File",plugin],
        "config":{"record":log}
    });
    fs::create_dir(dir.join("effects")).unwrap();
    fs::create_dir(dir.join("lights")).unwrap();
    fs::write(dir.join("effects/dimmer.json"), manifest.to_string()).unwrap();
    let mut legacy = manifest.clone();
    legacy["name"] = "Ancien nom".into();
    fs::write(dir.join("lights/duplicate.json"), legacy.to_string()).unwrap();
    let mut p = Settings { sim: true, keys: [None;4], ..Default::default() };
    p.positions.insert("demo-0".into(), (0.2, 0.3));
    let mut desk = Desk::with_outputs(p, None, Library::default(), Output::new(Some(&dir)));
    desk.saved = f64::INFINITY;
    await_simulation(&mut desk);
    assert_eq!(desk.view.plugin_errors.len(), 1);
    assert_eq!(desk.view.outputs.iter().find(|p| p.id == "test.dimmer").unwrap().name, "Dimmer");
    assert_eq!(desk.prefs.positions["simulation/demo-0"], (0.2, 0.3));
    let id = "test.dimmer";
    desk.apply(Action::RunOutput(id.into(), true));
    let wait = |desk: &mut Desk, predicate: &dyn Fn(&Desk) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !predicate(desk) {
            desk.tick();
            assert!(Instant::now() < deadline, "Plugin state: {:?}", desk.view.outputs);
            thread::sleep(Duration::from_millis(10));
        }
    };
    wait(&mut desk, &|d| d.view.outputs.iter().any(|p| p.id == id && p.active));
    assert_eq!(desk.lamps.len(), 4);
    desk.apply(Action::PatchFixture(id.into(), "demo-0".into(), true));
    desk.apply(Action::MoveLamp("test.dimmer/demo-0".into(), 0.8, 0.7));
    desk.tick();
    assert_eq!(desk.lamps.len(), 5);
    assert_eq!(desk.prefs.positions["simulation/demo-0"], (0.2, 0.3));
    let records = || fs::read_to_string(&log).unwrap_or_default().lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok()).collect::<Vec<_>>();
    wait(&mut desk, &|_| records().iter().any(|r| {
        let f = &r["fixtures"];
        let beam = &f["demo-0"]["beam"];
        beam["mode"] == "lit" && f.as_object().unwrap().len() == 1 &&
            beam["level"].as_u64() == beam["rgb"].as_array().unwrap().iter().filter_map(|v| v.as_u64()).max()
    }));
    desk.apply(Action::TestFixture("test.dimmer/demo-0".into()));
    desk.tick();
    let dimmer = desk.view.lamps.iter().find(|lamp| lamp.id == "test.dimmer/demo-0").unwrap();
    assert_eq!(dimmer.rgb, [255; 3]);
    desk.apply(Action::PatchFixture(id.into(), "demo-0".into(), false));
    desk.tick();
    let revision = desk.output.frame.lock().unwrap().revision;
    wait(&mut desk, &|_| records().iter().any(|r| r["revision"].as_u64() >= Some(revision)
        && r["fixtures"].as_object().is_some_and(|f| f.is_empty())));
    drop(desk);
    assert_eq!(records().last().unwrap()["op"], "stop");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn library_scenario_uses_the_live_pipeline_and_can_be_moved_between_pads() {
    let scenario = scenarios::Scenario::parse(
        "lightshow-scenario 1\nid test.red\nname Rouge\nperiod 4\nframe 0 #ff0000",
    ).unwrap();
    let mut library = Library::default();
    let effect = library.scenarios.len();
    library.scenarios.push(Arc::new(scenario));
    let prefs = Settings { sim: true, keys: [None; 4], ..Settings::default() };
    let mut desk = Desk::with_library(prefs, None, library);
    desk.saved = f64::INFINITY;
    await_simulation(&mut desk);
    desk.apply(Action::AssignPad(5, Some(effect)));
    desk.apply(Action::AssignPad(0, Some(effect)));
    assert_eq!(desk.view.pads[0], Some(effect));
    assert_eq!(desk.view.pads[5], Some(desk.library.index("lightshow.rotation").unwrap()));
    desk.apply(Action::Effect(effect));
    desk.apply(Action::Fade(80));
    desk.apply(Action::AmbientFixed(0.5));
    desk.tick();
    assert!(desk.view.lamps.iter().all(|lamp| lamp.rgb == mix([0; 3], [255, 0, 0], 0.5)));
    assert_eq!(desk.prefs.fades["test.red"], 80);
    assert_eq!(desk.view.effect_label(desk.view.effect), "Rouge");

    let restored_without_plugin = initial(&desk.prefs, &Library::default());
    assert_eq!(restored_without_plugin.effect, desk.library.index("lightshow.rotation").unwrap());
    assert_eq!(restored_without_plugin.pads[0], None);
    let restored_with_plugin = initial(&desk.prefs, &desk.library);
    assert_eq!(restored_with_plugin.effect, effect);
    assert_eq!(restored_with_plugin.fade, 80);
}

#[test]
fn blackout_clears_the_display_immediately_and_stays_black() {
    let prefs = Settings { sim: true, keys: [None; 4], ..Settings::default() };
    let mut desk = Desk::new(prefs, None);
    desk.saved = f64::INFINITY;
    await_simulation(&mut desk);
    desk.tick();
    assert!(desk.view.lamps.iter().any(|lamp| lamp.rgb != [0; 3]));

    let effect = desk.library.index("lightshow.blackout").unwrap();
    desk.apply(Action::Effect(effect));
    assert!(desk.fade.is_none());
    for now in [desk.now, desk.now + 5.0] {
        desk.now = now;
        desk.tick();
        assert!(desk.view.lamps.iter().all(|lamp| lamp.rgb == [0; 3]));
    }
}

#[test]
fn monochrome_drop_captures_the_composed_pad_color() {
    let mut desk = Desk::new(Settings { sim: true, ..Default::default() }, None);
    desk.saved = f64::INFINITY;
    await_simulation(&mut desk);

    let blackout = desk.library.index("lightshow.blackout");
    let fixed = desk.library.index("lightshow.fixed-color");
    let first = desk.lamps[0].id.clone();
    let red = engine::FixedColor { enabled: true, hue: 0, saturation: 100, brightness: 100 };
    desk.apply(Action::SetFixed(first.clone(), red));
    desk.apply(Action::SetLayer(5, 0, blackout));
    desk.apply(Action::SetLayer(5, 1, fixed));
    desk.apply(Action::LayerTarget(5, 1, first));
    desk.apply(Action::PlayPad(5));
    desk.tick();
    assert_eq!(desk.view.reference, [255, 0, 0]);
    assert_eq!(desk.view.lamps[1].rgb, [0; 3]);

    desk.apply(Action::Drop(2, true));
    desk.tick();
    let frame = desk.output.frame.lock().unwrap();
    assert!(frame.outputs[SIMULATION].values().all(|lamp| lamp.rgb() == [255, 0, 0]));
}

#[test]
fn editing_a_playing_screen_layer_opens_and_releases_system_audio_once() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct SystemAudio;
    impl sources::InputConnector for SystemAudio {
        fn poll(&mut self) -> sources::Reading {
            sources::Reading { audio_available: true, level: 0.7, ..Default::default() }
        }
    }
    static OPENS: AtomicUsize = AtomicUsize::new(0);
    static PLUGINS: &[sources::InputPlugin] = &[sources::InputPlugin {
        id: "system-audio",
        open: |_| {
            OPENS.fetch_add(1, Ordering::Relaxed);
            Box::new(SystemAudio)
        },
    }];
    let mut desk = Desk::new(Settings::default(), None);
    desk.saved = f64::INFINITY;
    desk.inputs = sources::Sources::with_plugins(PLUGINS);
    let screen = desk.library.index("lightshow.screen");
    desk.apply(Action::PlayPad(0));
    desk.apply(Action::SetLayer(1, 1, screen)); // Inactive pad.
    desk.tick();
    assert!(!desk.view.ambient_audio_available);

    let wait = |desk: &mut Desk, predicate: fn(&Desk) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            desk.tick();
            if predicate(desk) { return; }
            assert!(Instant::now() < deadline, "Audio state: {:?}", desk.inputs.snapshot());
            thread::sleep(Duration::from_millis(2));
        }
    };
    desk.apply(Action::SetLayer(0, 1, screen));
    wait(&mut desk, |d| d.view.ambient_audio_available);

    desk.apply(Action::PlayPad(0));
    desk.tick();
    assert!(desk.view.ambient_audio_available);
    desk.apply(Action::SetLayer(0, 1, None));
    wait(&mut desk, |d| d.inputs.snapshot().status == tr!("Manual", "Manuel"));
    assert!(!desk.view.ambient_audio_available);
    assert_eq!(OPENS.load(Ordering::Relaxed), 1);
}

#[test]
fn strobe_changes_frequency_with_the_displayed_bpm() {
    let mut prefs = Settings::default();
    prefs.sim = true;
    prefs.keys = [None; 4];
    prefs.bpm = 60.0;
    let mut desk = Desk::new(prefs, None);
    desk.saved = f64::INFINITY;
    await_simulation(&mut desk);
    desk.tick();
    desk.apply(Action::Drop(0, true));
    desk.now = 0.30;
    desk.tick();
    assert_eq!(desk.view.bpm, 60.0);
    assert!(desk.view.lamps.iter().all(|lamp| lamp.rgb == [255; 3]));

    desk.apply(Action::ManualBpm(180.0));
    desk.now = 0.40;
    desk.tick();
    assert_eq!(desk.view.bpm, 180.0);
    assert!(desk.view.lamps.iter().all(|lamp| lamp.rgb == [0; 3]));
    desk.now = 0.55;
    desk.tick();
    assert!(desk.view.lamps.iter().all(|lamp| lamp.rgb == [255; 3]));
}

#[test]
fn clicking_the_active_wave_sends_following_waves_across_the_plan() {
    for effect in ["lightshow.wave", "lightshow.wave-off"] {
        let mut prefs = Settings::default();
        prefs.keys = [None; 4];
        let mut desk = Desk::new(prefs, None);
        desk.saved = f64::INFINITY;
        let lamps = [0.0, 1.0].map(|x| Lamp {
            id: x.to_string(),
            name: x.to_string(),
            x,
            y: 0.5,
        });
        let index = desk.library.index(effect).unwrap();
        let action = || Action::Effect(index);
        desk.apply(action());
        let original_far = desk.engine.background(&lamps, 2.25)[1];
        let ramp = desk.engine.fade_beats();
        let spacing = if effect == "lightshow.wave-off" { 1.1 + ramp } else { ramp };
        let first = spacing + ramp / 2.0;
        let second = 2.0 * spacing + ramp / 2.0;
        let expected_first = desk.engine.background(&lamps, 3.0 + ramp / 2.0)[0];
        let expected_second = desk.engine.background(&lamps, 6.0 + ramp / 2.0)[0];
        assert_ne!(desk.engine.background(&lamps, first)[0], expected_first);
        desk.view.beat = 0.25;
        desk.apply(action());
        desk.apply(action());
        assert_eq!(desk.engine.background(&lamps, 2.25)[1], original_far);
        assert_eq!(desk.engine.background(&lamps, first)[0], expected_first);
        assert_eq!(desk.engine.background(&lamps, first + 2.0)[1], expected_first);
        assert_eq!(desk.engine.background(&lamps, second)[0], expected_second);
        assert_eq!(desk.engine.background(&lamps, second + 2.0)[1], expected_second);
    }
}

#[test]
fn manual_spot_tracks_the_pointer_and_wheel_in_preview_and_output() {
    let mut prefs = Settings::default();
    prefs.keys = [None; 4];
    prefs.ambient_fixed = 1.0;
    let mut desk = Desk::new(prefs, None);
    desk.saved = f64::INFINITY;
    desk.lamps = [(0.25, 0.50), (0.35, 0.50), (0.25, 0.70), (0.95, 0.50)]
        .into_iter()
        .enumerate()
        .map(|(i, (x, y))| Lamp { id: format!("test/{i}"), name: i.to_string(), x, y })
        .collect();
    for lamp in &desk.lamps {
        desk.capabilities.insert(lamp.id.clone(), effect_output::Capabilities { rgb: true, ..Default::default() });
    }
    let displayed = |desk: &Desk| {
        desk.view.lamps.iter().map(|lamp| lamp.rgb).collect::<Vec<_>>()
    };
    desk.tick();
    let background = displayed(&desk);
    desk.apply(Action::ToggleSpot);
    desk.apply(Action::PointSpot(Some((0.25, 0.50, 2.0)), false));
    desk.tick();
    let additive = displayed(&desk);
    assert_eq!(additive[0], [255; 3]);
    assert_eq!(additive[3], background[3]);

    desk.apply(Action::PointSpot(Some((0.25, 0.50, 2.0)), true));
    desk.tick();
    let isolated = displayed(&desk);
    assert_eq!(isolated[3], [0; 3]);
    assert_eq!(isolated[1], mix([0; 3], [255; 3], (-0.5_f32).exp()));
    assert_eq!(isolated[1], isolated[2]);

    desk.apply(Action::SpotWheel(1, false));
    desk.tick();
    assert_eq!(displayed(&desk)[0], [255, 48, 64]);
    let before_resize = displayed(&desk)[1];
    desk.apply(Action::SpotWheel(1, true));
    desk.tick();
    assert!(displayed(&desk)[1][0] > before_resize[0]);

    desk.apply(Action::PointSpot(Some((0.35, 0.50, 2.0)), true));
    desk.tick();
    let moved = displayed(&desk);
    assert_eq!(moved[1], [255, 48, 64]);
    let output: Vec<_> = desk.output.frame.lock().unwrap().outputs["test"].values().map(FixtureState::rgb).collect();
    assert_eq!(output, moved);
    desk.apply(Action::PointSpot(None, false));
    desk.tick();
    assert_eq!(displayed(&desk), background);
}

#[test]
fn changing_scenario_blends_from_the_display_at_the_incoming_speed() {
    let mut prefs = Settings::default();
    prefs.sim = true;
    prefs.keys = [None; 4];
    prefs.bpm = 120.0;
    prefs.fades.insert("lightshow.wave".into(), 80);
    let mut desk = Desk::new(prefs, None);
    desk.saved = f64::INFINITY;
    await_simulation(&mut desk);
    desk.tick();
    let displayed = |desk: &Desk| desk.view.lamps.iter().map(|lamp| lamp.rgb).collect::<Vec<_>>();
    let before = displayed(&desk);
    desk.apply(Action::Effect(desk.library.index("lightshow.wave").unwrap()));
    desk.tick();
    assert_eq!(desk.view.fade, 80);
    assert_eq!(displayed(&desk), before);
    desk.now = 0.2;
    desk.tick();
    let target = desk.engine.background(&desk.lamps, desk.view.beat);
    let halfway: Vec<_> = before.iter().zip(target).map(|(&a, b)| mix(a, b, 0.5)).collect();
    assert_eq!(displayed(&desk), halfway);

    desk.apply(Action::Effect(desk.library.index("lightshow.rotation-off").unwrap()));
    desk.tick();
    assert_eq!(displayed(&desk), halfway);
    desk.apply(Action::Effect(desk.library.index("lightshow.auto").unwrap()));
    desk.tick();
    assert_eq!(displayed(&desk), desk.engine.background(&desk.lamps, desk.view.beat));
}

#[test]
fn simulated_desk_runs_with_no_window_and_resumes_the_live_rotation() {
    let mut prefs = Settings::default();
    prefs.keys = [None; 4]; // Integration test must not reserve the DJ's keys.
    let mut desk = Desk::new(prefs, None);
    desk.saved = f64::INFINITY; // Keep the DJ's saved preferences untouched.

    desk.apply(Action::Simulate);
    let deadline = Instant::now() + Duration::from_secs(3);
    while !desk.view.simulation {
        desk.tick();
        assert!(
            Instant::now() < deadline,
            "the output worker did not start the simulation"
        );
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(desk.view.lamps.len(), 4);
    let first = desk.view.lamps[0].id.clone();
    desk.apply(Action::MoveLamp(first.clone(), 0.1, 0.2));
    for source in [0, 1] {
        desk.apply(Action::ConfigureSource(source, true));
    }
    assert_eq!(desk.prefs.enabled, [true, true, false]);
    assert_eq!(desk.prefs.active, None);

    desk.apply(Action::FinishSetup);
    desk.apply(Action::Effect(desk.library.index("lightshow.rotation-off").unwrap()));
    desk.apply(Action::ManualBpm(120.0));
    desk.apply(Action::Intensity(0.75));
    desk.apply(Action::Palette(1));
    desk.now = 1.0;
    desk.tick();
    assert_eq!(desk.view.beat, 2.0);
    assert_eq!(desk.prefs.positions[&first], (0.1, 0.2));
    assert_eq!((desk.view.lamps[0].x, desk.view.lamps[0].y), (0.1, 0.2));

    let old: Vec<_> = desk.view.lamps.iter().map(|lamp| lamp.rgb).collect();
    desk.press(1, 0, true); // Same event route as the F1 WM_HOTKEY handler.
    desk.now = 1.1;
    desk.tick();
    assert_eq!(desk.view.held, Some(0));
    assert!(desk.view.lamps.iter().all(|lamp| lamp.rgb == [255; 3]));
    // With both mouse and keyboard held, releasing just one must keep the drop.
    desk.apply(Action::Drop(0, true));
    desk.press(1, 0, false);
    desk.now = 1.3;
    desk.tick();
    assert_eq!(desk.view.held, Some(0));
    assert!(desk.view.lamps.iter().all(|lamp| lamp.rgb == [0; 3]));
    desk.apply(Action::Drop(0, false));
    desk.now = 1.49;
    desk.tick();
    assert_eq!(desk.view.held, None);
    assert!(desk.view.lamps.iter().all(|lamp| lamp.rgb == [0; 3]));
    desk.now = 1.51;
    desk.tick();
    assert_eq!(desk.view.held, None);
    assert!((desk.view.beat - 3.02).abs() < 1e-8);
    let new: Vec<_> = desk.view.lamps.iter().map(|lamp| lamp.rgb).collect();
    assert_ne!(old, new);
    let mut expected = Engine::default();
    expected.select_fixture("lightshow.rotation-off");
    expected.palette = 1;
    expected.intensity = 0.75;
    assert_eq!(new, expected.render(&desk.lamps, desk.view.beat, desk.now));

    desk.apply(Action::AmbientFixed(0.5));
    desk.apply(Action::AmbientMode(engine::AmbientMode::Sound));
    desk.tick();
    assert_eq!(desk.view.ambient_level, 0.5);
    let dimmed: Vec<_> = new.iter().map(|&color| mix([0; 3], color, 0.5)).collect();
    assert_eq!(
        desk.view.lamps.iter().map(|lamp| lamp.rgb).collect::<Vec<_>>(),
        dimmed
    );
    desk.apply(Action::Drop(0, true));
    desk.tick();
    assert!(desk.view.lamps.iter().all(|lamp| lamp.rgb == [255; 3]));
    desk.apply(Action::Drop(0, false));
    desk.tick();

    let simulated: Vec<_> = desk
        .output
        .frame
        .lock()
        .unwrap()
        .outputs[SIMULATION]
        .values()
        .map(FixtureState::rgb)
        .collect();
    assert_eq!(simulated, vec![[0; 3]; desk.lamps.len()]);
}
#[test]
fn cue_copy_reorder_and_layer_targets_drive_the_output_frame() {
    let mut library = Library::default();
    for (id, color) in [("test.red","#ff0000"),("test.blue","#0000ff")] {
        library.scenarios.push(Arc::new(scenarios::Scenario::parse(
            &format!("lightshow-scenario 1\nid {id}\nname {id}\nperiod 4\nframe 0 {color}")
        ).unwrap()));
    }
    let mut desk = Desk::with_library(Settings { sim:true,..Default::default() },None,library);
    desk.saved = f64::INFINITY;
    await_simulation(&mut desk);
    let red = desk.library.index("test.red");
    let blue = desk.library.index("test.blue");
    desk.apply(Action::SetLayer(5,0,red));
    desk.apply(Action::SetLayer(5,1,blue));
    let target = desk.lamps[0].id.clone();
    desk.apply(Action::LayerTarget(5,1,target.clone()));
    desk.apply(Action::PlayPad(5));
    desk.now=10.;
    desk.tick();
    assert_eq!(desk.view.lamps[0].rgb,[255,0,255]);
    assert_eq!(desk.view.lamps[1].rgb,[255,0,0]);
    desk.apply(Action::NewTableau(true));
    desk.apply(Action::RenameTableau("Montée".into()));
    desk.apply(Action::IncludeFixture(target.clone(),false));
    desk.tick();
    assert_eq!(desk.view.lamps.len(),4);
    assert!(!desk.output.frame.lock().unwrap().outputs[SIMULATION].contains_key("demo-0"));
    desk.apply(Action::MoveTableau(1,0));
    assert_eq!(desk.prefs.current,0);
    assert_eq!(desk.prefs.name,"Montée");
    desk.apply(Action::NextTableau);
    desk.tick();
    assert_eq!(desk.prefs.name,"Intro");
    assert_eq!(desk.view.lamps[0].rgb,[0; 3]);
    let duration = desk.fade.as_ref().unwrap().duration;
    desk.now += duration / 2.;
    desk.tick();
    assert!((126..=129).contains(&desk.view.lamps[0].rgb[0]));
    desk.now += duration;
    desk.tick();
    assert_eq!(desk.view.lamps[0].rgb,[255,0,255]);
    desk.apply(Action::NextTableau);
    assert_eq!(desk.prefs.current,1);
}

#[test]
fn fixed_color_applies_hsv_and_recaptures_unchecked_fixtures_on_each_activation() {
    let mut desk = Desk::new(Settings { sim: true, ..Default::default() }, None);
    desk.saved = f64::INFINITY;
    await_simulation(&mut desk);
    desk.apply(Action::AmbientFixed(0.4));
    desk.tick();

    let first = desk.lamps[0].id.clone();
    let second = desk.lamps[1].id.clone();
    let color = engine::FixedColor { enabled: true, hue: 120, saturation: 50, brightness: 80 };
    desk.apply(Action::SetFixed(first.clone(), color));
    desk.apply(Action::SetFixed(second.clone(), engine::FixedColor { enabled: false, ..color }));
    let previous = desk.view.lamps[1].rgb;
    let fixed = desk.library.index("lightshow.fixed-color").unwrap();
    desk.apply(Action::Effect(fixed));
    desk.now += 2.;
    desk.tick();
    assert_eq!(desk.view.lamps[0].rgb, [102, 204, 102]);
    assert_eq!(desk.view.lamps[1].rgb, previous);
    desk.apply(Action::AmbientFixed(0.1));
    desk.now += 3.;
    desk.tick();
    assert_eq!(desk.output.frame.lock().unwrap().outputs[SIMULATION][second.split_once('/').unwrap().1].rgb(), previous);

    desk.apply(Action::Effect(desk.library.index("lightshow.blackout").unwrap()));
    desk.tick();
    desk.apply(Action::AssignPad(5, Some(fixed)));
    desk.apply(Action::PlayPad(5));
    desk.tick();
    assert_eq!(desk.view.lamps[0].rgb, [102, 204, 102]);
    assert_eq!(desk.view.lamps[1].rgb, [0; 3]);
}

#[test]
fn fixed_color_without_a_previous_frame_leaves_unchecked_output_untouched() {
    let mut prefs = Settings { sim: true, ..Default::default() };
    prefs.scenario = "lightshow.fixed-color".into();
    prefs.fixed_colors.insert("simulation/demo-0".into(),
        engine::FixedColor { enabled: false, ..Default::default() });
    let mut desk = Desk::new(prefs, None);
    desk.saved = f64::INFINITY;
    await_simulation(&mut desk);
    desk.tick();
    assert!(!desk.output.frame.lock().unwrap().outputs[SIMULATION].contains_key("demo-0"));
}
