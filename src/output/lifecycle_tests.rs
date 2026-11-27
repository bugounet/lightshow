use super::*;
use crate::{effect_plugins::HUE, ui_model::Action, Desk, Settings};
use serde_json::json;
use std::cell::RefCell;

#[test]
fn hue_toolbar_and_settings_share_the_saved_running_state() {
    let mut desk = Desk::new(Settings::default(), None);
    desk.apply(Action::RunOutput(HUE.into(), true));
    desk.dirty = false;
    desk.apply(Action::StopStream);
    assert!(!desk.prefs.running_outputs.contains(HUE));
    assert!(desk.dirty);

    desk.dirty = false;
    desk.apply(Action::StartStream);
    assert!(desk.prefs.running_outputs.contains(HUE));
    assert!(desk.dirty);
    desk.apply(Action::RunOutput(HUE.into(), false));
    assert!(!desk.prefs.running_outputs.contains(HUE));
}

fn fixture_updates(requests: Vec<Request>) -> Vec<Update> {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/effect-output.ps1");
    let mut manifest = Manifest::bundled("test.dimmer", "Dimmer", &crate::powershell::executable().unwrap());
    manifest.args = vec![
        "-NoProfile".into(), "-NonInteractive".into(), "-ExecutionPolicy".into(),
        "Bypass".into(), "-File".into(), script.to_string_lossy().into_owned(),
    ];
    let (tx, rx) = mpsc::channel();
    for request in requests {
        tx.send(request).unwrap();
    }
    tx.send(Request::Exit).unwrap();

    let updates = RefCell::new(Vec::new());
    run(&manifest, rx, &Mutex::default(), |event| updates.borrow_mut().push(event));
    updates.into_inner()
}

fn page(ticket: u64, command: serde_json::Value) -> Request {
    Request::Page { ticket, command, changes_inventory: false }
}

#[test]
fn refresh_restores_the_latest_configuration_after_the_output_process_exits() {
    let updates = fixture_updates(vec![
        page(1, json!({"name": "First area"})),
        page(1, json!({"name": "Second area"})),
        page(1, json!("open")),
        Request::Setup { command: json!("exit"), changes_inventory: false },
        Request::Setup { command: json!("refresh"), changes_inventory: true },
    ]);
    assert!(matches!(updates.as_slice(), [
        Update::Page(_, Ok(_)), Update::Page(_, Ok(_)), Update::Page(_, Ok(_)),
        Update::Status(_), Update::Inventory(fixtures), Update::Setup(_)
    ] if fixtures.len() == 1 && fixtures[0].name == "Second area"));
}

#[test]
fn a_rejected_restore_can_be_retried_and_repaired_in_the_setup_page() {
    let updates = fixture_updates(vec![
        page(0, json!("missing area")),
        Request::Inventory,
        page(1, json!("exit")),
        page(1, json!("open")),
        Request::Inventory,
        page(1, json!({"name": "New area"})),
        Request::Inventory,
    ]);
    assert!(matches!(updates.as_slice(), [
        Update::Page(0, Err(_)), Update::Status(first), Update::Page(1, Err(_)), Update::Page(1, Ok(_)),
        Update::Status(second), Update::Page(1, Ok(_)), Update::Inventory(fixtures)
    ] if first == "Area unavailable" && second == first && fixtures[0].name == "New area"));
}
