use super::{audio::AudioInput, InputConnector, InputPlugin, Reading};

pub(super) const PLUGIN: InputPlugin = InputPlugin {
    id: "system-audio",
    open: |endpoint| Box::new(SystemAudioInput(AudioInput::new(endpoint, false, false))),
};

struct SystemAudioInput(AudioInput);

impl InputConnector for SystemAudioInput {
    fn poll(&mut self) -> Reading {
        self.0.poll_audio(false, None, false)
    }
}
