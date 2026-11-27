use std::{
    io::{BufRead, BufReader},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Playback {
    Track {
        id: String,
        title: String,
        paused: bool,
        tempo: Option<f64>,
    },
    Idle,
    Offline,
}

impl Playback {
    fn parse(line: &str) -> Option<Self> {
        if line == "idle" {
            return Some(Self::Idle);
        }
        if line == "offline" {
            return Some(Self::Offline);
        }
        let mut fields = line.splitn(4, '\t');
        let paused = match fields.next()? {
            "paused" => true,
            "playing" => false,
            _ => return None,
        };
        Some(Self::Track {
            paused,
            id: fields.next()?.to_owned(),
            tempo: fields
                .next()?
                .parse()
                .ok()
                .filter(|bpm| (30.0..=350.0).contains(bpm)),
            title: fields.next()?.to_owned(),
        })
    }
}

pub(super) struct Client {
    child: Child,
    latest: Arc<Mutex<(Instant, Playback)>>,
}

impl Client {
    pub(super) fn start() -> Option<Self> {
        let config =
            PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Lightshow/spotify.json");
        if !config.is_file() {
            return None;
        }
        let mut child = Command::new(crate::powershell::executable()?)
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "& ([scriptblock]::Create($env:LIGHTSHOW_SPOTIFY_SCRIPT)) -Poll",
            ])
            .env(
                "LIGHTSHOW_SPOTIFY_SCRIPT",
                include_str!("../scripts/Connect-Spotify.ps1"),
            )
            .creation_flags(0x08000000)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .ok()?;
        let stdout = child.stdout.take().expect("stdout is piped");
        let latest = Arc::new(Mutex::new((Instant::now(), Playback::Offline)));
        let output = latest.clone();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Some(playback) = Playback::parse(&line) {
                    *output.lock().unwrap() = (Instant::now(), playback);
                }
            }
            *output.lock().unwrap() = (Instant::now(), Playback::Offline);
        });
        Some(Self { child, latest })
    }

    pub(super) fn playback(&self) -> Playback {
        let state = self.latest.lock().unwrap();
        if state.0.elapsed() > Duration::from_secs(12) {
            Playback::Offline
        } else {
            state.1.clone()
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_accepts_paused_tracks_with_or_without_catalog_tempo() {
        for (tempo, expected) in [("", None), ("123.45", Some(123.45)), ("NaN", None)] {
            assert_eq!(
                Playback::parse(&format!("paused\tspotify:track:x\t{tempo}\tTrack")),
                Some(Playback::Track {
                    id: "spotify:track:x".into(),
                    title: "Track".into(),
                    paused: true,
                    tempo: expected,
                })
            );
        }
    }
}
