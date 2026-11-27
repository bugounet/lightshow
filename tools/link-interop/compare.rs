#[macro_use]
#[allow(dead_code, unused_macros)]
#[path = "../../src/i18n.rs"]
mod i18n;

#[path = "../../src/link.rs"]
mod link;

use std::thread::sleep;
use std::time::{Duration, Instant};

#[link(name = "link_reference")]
extern "C" {
    fn reference_start(bpm: f64) -> i32;
    fn reference_read(bpm: *mut f64, phase: *mut f64) -> i32;
    fn reference_stop();
}

struct Reference;
impl Drop for Reference {
    fn drop(&mut self) {
        unsafe { reference_stop() }
    }
}

fn compare(observer: &link::Link, bpm: f64) -> Result<(), String> {
    if unsafe { reference_start(bpm) } == 0 {
        return Err("The Ableton reference peer did not start.".into());
    }
    let _reference = Reference;
    let deadline = Instant::now() + Duration::from_secs(12);
    let mut offsets = Vec::new();
    while Instant::now() < deadline && offsets.len() < 60 {
        sleep(Duration::from_millis(33));
        let Some(beat) = observer.sample() else { continue };
        let (mut reference_bpm, mut reference_phase) = (0., 0.);
        if unsafe { reference_read(&mut reference_bpm, &mut reference_phase) } == 0 {
            return Err("Close other Link peers to isolate the test.".into());
        }
        if (reference_bpm - bpm).abs() > 0.01 || (beat.bpm - bpm).abs() > 0.01 {
            return Err(format!("Requested tempo {bpm}, SDK {reference_bpm}, Lightshow {}", beat.bpm));
        }
        let distance = (beat.phase - reference_phase + 0.5).rem_euclid(1.) - 0.5;
        offsets.push(distance.abs() * 60_000. / bpm);
    }
    if offsets.len() != 60 {
        return Err(format!("Peer at {bpm} BPM: {} of 60 measurements.", offsets.len()));
    }
    offsets.sort_by(f64::total_cmp);
    let p95 = offsets[56];
    println!("{bpm} BPM: median {:.1} ms, P95 {p95:.1} ms, maximum {:.1} ms.", offsets[29], offsets[59]);
    if p95 > 20. {
        return Err("The phase difference exceeds 20 ms at the 95th percentile.".into());
    }
    Ok(())
}

fn main() -> Result<(), String> {
    let observer = link::Link::open()?;
    for bpm in [120., 137.] {
        compare(&observer, bpm)?;
        let deadline = Instant::now() + Duration::from_secs(8);
        while observer.sample().is_some() {
            if Instant::now() >= deadline { return Err("The stopped peer is still driving phase.".into()); }
            sleep(Duration::from_millis(20));
        }
    }
    Ok(())
}
