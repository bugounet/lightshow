#[path = "../link.rs"]
mod link;
#[path = "../spotify.rs"]
mod spotify_client;
#[path = "../wasapi.rs"]
mod wasapi;

mod audio;
mod microphone;
mod rekordbox;
mod spotify;
mod system_audio;

use super::{InputConnector, InputPlugin, Reading};
pub use wasapi::{devices, Device};

pub(super) const BUILTIN: &[InputPlugin] = &[
    rekordbox::PLUGIN,
    spotify::PLUGIN,
    microphone::PLUGIN,
    system_audio::PLUGIN,
];
