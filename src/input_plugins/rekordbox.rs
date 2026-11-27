use super::{audio::AudioInput, link, InputConnector, InputPlugin, Reading};
use std::time::{Duration, Instant};

const LINK_RETRY: Duration = Duration::from_secs(3);

pub(super) const PLUGIN: InputPlugin = InputPlugin {
    id: "rekordbox",
    open: |endpoint| {
        Box::new(RekordboxInput {
            audio: AudioInput::new(endpoint, false, false),
            link: None,
            link_error: String::new(),
            retry: Instant::now(),
        })
    },
};

struct RekordboxInput {
    audio: AudioInput,
    link: Option<link::Link>,
    link_error: String,
    retry: Instant,
}

impl InputConnector for RekordboxInput {
    fn poll(&mut self) -> Reading {
        if self.link.is_none() && Instant::now() >= self.retry {
            match link::Link::open() {
                Ok(link) => self.link = Some(link),
                Err(error) => self.link_error = error,
            }
            self.retry = Instant::now() + LINK_RETRY;
        }
        let mut reading = self.audio.poll_audio(false, None, false);
        if let Some(p) = self.link.as_mut().and_then(|link| link.sample()) {
            debug_assert!((p.beat.rem_euclid(1.0) - p.phase).abs() < 1e-6);
            reading.peers = p.peers;
            reading.bpm = Some(p.bpm);
            reading.beat = Some(p.beat);
            let transport = if p.via_carabiner {
                "Link (Carabiner)"
            } else {
                "Ableton Link"
            };
            reading.status = tr_format!("{transport} · {} peer(s) · {}", "{transport} · {} pair(s) · {}", p.peers, reading.status);
        } else {
            let why = if self.link.is_none() {
                self.link_error.as_str()
            } else {
                tr!("waiting for a peer", "en attente de pair")
            };
            reading.status = format!("Link {why} · {}", reading.status);
        }
        reading
    }
}
