//! Declarative view returned by an output's setup command over the plugin protocol.
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SetupPage {
    pub title: String,
    pub description: String,
    pub illustration: String,
    pub status: String,
    pub text_label: String,
    pub controls: Vec<Control>,
    /// Optional navigation to the parent inside the plugin. The label names the destination.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub back: Option<Control>,
    pub poll: Option<Poll>,
    /// Opaque command which restores the configured output in a new process.
    pub restore: Option<Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Control {
    pub label: String,
    pub command: Value,
    pub checked: Option<bool>,
    pub changes_inventory: bool,
    pub system_panel: Option<String>,
    pub text_key: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Poll {
    pub interval_ms: u64,
    pub command: Value,
    #[serde(default)]
    pub changes_inventory: bool,
}

pub struct Session {
    pub output: String,
    pub ticket: u64,
    pub pending: bool,
    pub requested: f64,
    pub queued: Option<(Value, bool)>,
}
