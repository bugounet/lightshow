use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

struct Plugin(Child, ChildStdin, BufReader<ChildStdout>);
impl Plugin {
    fn load(kind: &str) -> Self {
        Self::with_flag("--effect-output", kind)
    }
    fn with_flag(flag: &str, kind: &str) -> Self {
        Self::launch(&[flag, kind], None)
    }
    fn launch(args: &[&str], language: Option<&str>) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_lightshow"));
        command.env_remove("LIGHTSHOW_LANG");
        if let Some(language) = language {
            command.env("LIGHTSHOW_LANG", language);
        }
        let mut child = command
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self(child, input, output)
    }
    fn call(&mut self, message: Value) -> Value {
        writeln!(self.1, "{message}").unwrap();
        self.1.flush().unwrap();
        let mut reply = String::new();
        self.2.read_line(&mut reply).unwrap();
        serde_json::from_str(&reply).unwrap()
    }
}

#[test]
fn simulator_localizes_fixture_names_without_changing_ids() {
    let worker = ["--effect-output", "simulation"];
    let explicit_english = ["--lang", "en", "--effect-output", "simulation"];
    for (args, env, name) in [
        (worker.as_slice(), None, "Front right"),
        (worker.as_slice(), Some("fr-FR"), "Avant droit"),
        (explicit_english.as_slice(), Some("fr"), "Front right"),
    ] {
        let mut plugin = Plugin::launch(args, env);
        assert_eq!(plugin.call(json!({"op":"hello","version":1,"config":null}))["type"], "hello");
        let inventory = plugin.call(json!({"op":"inventory"}));
        let first = &inventory["fixtures"][0];
        assert_eq!(first["id"], "demo-0");
        assert_eq!(first["name"], name);
    }
}

#[test]
fn existing_manifests_can_still_launch_the_simulator() {
    let mut plugin = Plugin::with_flag("--light-output", "simulation");
    assert_eq!(plugin.call(json!({"op":"hello","version":1,"config":null}))["type"], "hello");
    assert_eq!(plugin.call(json!({"op":"inventory"}))["fixtures"].as_array().unwrap().len(), 4);
}
impl Drop for Plugin {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn packaged_outputs_speak_the_same_protocol() {
    for kind in ["hue", "simulation"] {
        let mut plugin = Plugin::load(kind);
        assert_eq!(
            plugin.call(json!({"op":"hello","version":9,"config":null}))["type"],
            "error"
        );
        assert_eq!(
            plugin.call(json!({"op":"hello","version":1,"config":null})),
            json!({"type":"hello","version":1})
        );
        let inventory = plugin.call(json!({"op":"inventory"}));
        assert_eq!(inventory["type"], "inventory");
        if kind == "simulation" {
            assert_eq!(inventory["fixtures"].as_array().unwrap().len(), 4);
            assert_eq!(plugin.call(json!({"op":"start"}))["type"], "ok");
            let reply = plugin.call(json!({"op":"write","revision":3,"fixtures":{
                "demo-1": {"beam":{"mode":"lit","rgb":[255,90,20],"level":127}}
            }}));
            assert_eq!(reply, json!({"type":"written","errors":[]}));
        } else {
            assert!(inventory["fixtures"].as_array().unwrap().is_empty());
            assert_eq!(plugin.call(json!({"op":"start"}))["type"], "error");
        }
        for _ in 0..2 {
            assert_eq!(plugin.call(json!({"op":"stop"}))["type"], "ok");
        }
        assert_eq!(
            plugin.call(json!({"op":"write","revision":4,"fixtures":{}}))["type"],
            "error"
        );
    }
}
