use super::{audio::AudioInput, spotify_client, InputConnector, InputPlugin, Reading};

pub(super) const PLUGIN: InputPlugin = InputPlugin {
    id: "spotify",
    open: |endpoint| {
        Box::new(SpotifyInput {
            audio: AudioInput::new(endpoint, false, true),
            client: spotify_client::Client::start(),
            track_id: None,
        })
    },
};

struct SpotifyInput {
    audio: AudioInput,
    client: Option<spotify_client::Client>,
    track_id: Option<String>,
}

impl InputConnector for SpotifyInput {
    fn poll(&mut self) -> Reading {
        let playback = self.client.as_ref().map(spotify_client::Client::playback);
        let (paused, tempo, reset) = match &playback {
            Some(spotify_client::Playback::Track {
                id, paused, tempo, ..
            }) => {
                let changed = self.track_id.as_ref() != Some(id);
                if changed {
                    self.track_id = Some(id.clone());
                }
                (*paused, *tempo, changed)
            }
            Some(spotify_client::Playback::Idle) => {
                self.track_id = None;
                (true, None, false)
            }
            _ => (false, None, false),
        };
        let mut reading = self.audio.poll_audio(paused, tempo, reset);
        if paused {
            reading.beat = None;
            reading.level = 0.;
            reading.darkness = 0.90;
        }
        match playback {
            Some(spotify_client::Playback::Track { title, .. }) => {
                reading.bpm = if paused {
                    tempo.or(reading.bpm)
                } else {
                    reading.bpm.or(tempo)
                };
                let status = if paused {
                    tr!("paused", "en pause")
                } else if tempo.is_some() && tempo == reading.bpm && reading.beat.is_some() {
                    "BPM Spotify"
                } else {
                    &reading.status
                };
                reading.status = format!("{title} · {status}");
            }
            Some(spotify_client::Playback::Idle) => {
                reading.bpm = None;
                reading.status = tr!("Spotify · no playback", "Spotify · aucune lecture").into();
            }
            Some(spotify_client::Playback::Offline) => {
                reading.status = tr_format!("API unavailable · {}", "API indisponible · {}", reading.status);
            }
            None => {}
        }
        reading
    }
}
