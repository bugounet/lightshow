use super::{audio::AudioInput, InputConnector, InputPlugin, Reading};

pub(super) const PLUGIN: InputPlugin = InputPlugin {
    id: "micro",
    open: |endpoint| Box::new(MicrophoneInput(AudioInput::new(endpoint, true, false))),
};

struct MicrophoneInput(AudioInput);

impl InputConnector for MicrophoneInput {
    fn poll(&mut self) -> Reading {
        self.0.poll_audio(false, None, false)
    }
}
