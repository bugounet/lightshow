//! cargo run --example audio-probe -- rekordbox [device-index] [seconds]
#[macro_use]
#[allow(dead_code)]
#[path = "../src/i18n.rs"]
mod i18n;
#[path = "../src/powershell.rs"]
mod powershell;
#[path = "../src/sources.rs"]
mod sources;
use sources::{devices, Sources};
use std::time::Duration;

fn main() -> Result<(), String> {
    i18n::initialize(None);
    let args: Vec<_> = std::env::args().skip(1).collect();
    let endpoints = devices()?;
    for (index, d) in endpoints.iter().enumerate() {
        println!(
            "[{index}] {} · {}",
            if d.input { tr!("Input", "Entrée") } else { tr!("Output", "Sortie") },
            d.name
        );
    }
    let source =
        match args.first().map(String::as_str) {
            Some(id @ ("rekordbox" | "spotify" | "micro" | "system-audio")) => id,
            None => return Ok(()),
            _ => return Err(
                tr!("Usage: audio-probe [rekordbox|spotify|micro|system-audio] [index|default] [seconds]", "Utilisation : audio-probe [rekordbox|spotify|micro|system-audio] [index|default] [secondes]")
                    .into(),
            ),
        };
    let endpoint = match args.get(1).map(String::as_str) {
        None | Some("default") => None,
        Some(value) => {
            let index: usize = value
                .parse()
                .map_err(|_| tr!("Invalid device index", "Index de périphérique incorrect"))?;
            let d = endpoints.get(index).ok_or(tr!("Unknown device", "Périphérique inconnu"))?;
            if d.input != (source == "micro") {
                return Err(tr!("This device does not match the source", "Ce périphérique ne correspond pas à la source").into());
            }
            Some(d.id.clone())
        }
    };
    let seconds = args
        .get(2)
        .map_or(Ok(12), |s| s.parse::<u64>())
        .map_err(|_| tr!("Invalid duration", "Durée incorrecte"))?
        .clamp(1, 300);
    let mut capture = Sources::new();
    capture.select(Some(source), endpoint);
    for _ in 0..seconds * 2 {
        std::thread::sleep(Duration::from_millis(500));
        let reading = capture.snapshot();
        let db = 20. * reading.level.log10();
        match (reading.bpm, reading.beat) {
            (Some(bpm), Some(beat)) => println!(
                "{db:.1} dBFS · {bpm:.2} BPM · phase {:.3} · {}",
                beat.rem_euclid(1.),
                reading.status
            ),
            _ => println!("{db:.1} dBFS · {}", reading.status),
        }
    }
    Ok(())
}
