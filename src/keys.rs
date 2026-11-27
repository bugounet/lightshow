//! Global drops and assigned pads are registered on the engine thread.
use crate::shortcuts::Chord;
use std::{marker::PhantomData, rc::Rc};

const FIRST_ID: usize = 0x4010;
const WM_HOTKEY: u32 = 0x0312;

#[repr(C)]
#[derive(Default)]
struct Message {
    window: isize,
    message: u32,
    w_param: usize,
    l_param: isize,
    time: u32,
    point: [i32; 2],
    private: u32,
}
#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterHotKey(window: isize, id: i32, modifiers: u32, key: u32) -> i32;
    fn UnregisterHotKey(window: isize, id: i32) -> i32;
    fn PeekMessageW(msg: *mut Message, window: isize, min: u32, max: u32, remove: u32) -> i32;
    fn GetAsyncKeyState(key: i32) -> i16;
}

pub struct Keys {
    pub effective: [Option<Chord>; 13],
    down: [bool; 4],
    pending: Vec<(usize, bool)>,
    _thread_bound: PhantomData<Rc<()>>,
}
impl Keys {
    pub fn new() -> Self {
        Self {
            effective: [None; 13],
            down: [false; 4],
            pending: vec![],
            _thread_bound: PhantomData,
        }
    }
    pub fn available(&self, chord: Chord) -> bool {
        if self.effective.contains(&Some(chord)) {
            return true;
        }
        let probe = (FIRST_ID + 13) as i32;
        unsafe {
            if chord.key == 123
                || RegisterHotKey(0, probe, 0x4000 | u32::from(chord.mods), chord.key.into()) == 0
            {
                return false;
            }
            UnregisterHotKey(0, probe);
        }
        true
    }
    pub fn configure(&mut self, wanted: [Option<Chord>; 13]) -> (String, String) {
        for (i, target) in wanted.iter().enumerate() {
            if self.effective[i].is_some() && self.effective[i] != *target {
                unsafe {
                    UnregisterHotKey(0, (FIRST_ID + i) as i32);
                }
                self.effective[i] = None;
                self.release(i);
            }
        }
        let mut drops = Vec::new();
        let mut pads = Vec::new();
        for (i, chord) in wanted.into_iter().enumerate() {
            let Some(chord) = chord else { continue };
            if self.effective[i] == Some(chord) {
                continue;
            }
            if chord.valid()
                && chord.key != 123
                && unsafe {
                    RegisterHotKey(
                        0,
                        (FIRST_ID + i) as i32,
                        0x4000 | u32::from(chord.mods),
                        chord.key.into(),
                    )
                } != 0
            {
                self.effective[i] = Some(chord);
            } else {
                let name = chord.label();
                let error = tr_format!("{name} unavailable", "{name} indisponible");
                if i < 4 {
                    drops.push(error);
                } else {
                    pads.push(error);
                }
            }
        }
        (drops.join(" · "), pads.join(" · "))
    }
    fn release(&mut self, slot: usize) {
        if slot < 4 && std::mem::take(&mut self.down[slot]) {
            self.pending.push((slot, false));
        }
    }
    fn notified(&mut self, msg: &Message) {
        let Some(i) = msg.w_param.checked_sub(FIRST_ID).filter(|i| *i < 13) else {
            return;
        };
        let Some(chord) = self.effective[i] else {
            return;
        };
        if msg.l_param as u32 & 0xffff000f != (u32::from(chord.key) << 16 | u32::from(chord.mods)) {
            return;
        }
        if i < 4 {
            self.release(i);
            self.down[i] = true;
        }
        self.pending.push((i, true));
    }
    pub fn poll(&mut self) -> Vec<(usize, bool)> {
        let mut msg = Message::default();
        while unsafe { PeekMessageW(&mut msg, -1, WM_HOTKEY, WM_HOTKEY, 1) } != 0 {
            self.notified(&msg);
        }
        for i in 0..4 {
            if let Some(chord) = self.effective[i] {
                if !self.down[i] {
                    continue;
                }
                let pressed = |key| unsafe { GetAsyncKeyState(key) < 0 };
                let mods = u8::from(pressed(18))
                    | u8::from(pressed(17)) << 1
                    | u8::from(pressed(16)) << 2
                    | u8::from(pressed(91) || pressed(92)) << 3;
                if !pressed(chord.key.into()) || mods & chord.mods != chord.mods {
                    self.release(i);
                }
            }
        }
        std::mem::take(&mut self.pending)
    }
}
impl Drop for Keys {
    fn drop(&mut self) {
        self.configure([None; 13]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rapid_taps_and_stale_notifications() {
        let mut keys = Keys::new();
        keys.effective[0] = Some(Chord { key: 112, mods: 2 });
        for mods in [2, 2, 0] {
            keys.notified(&Message {
                w_param: FIRST_ID,
                l_param: (112 << 16) | mods,
                ..Default::default()
            });
        }
        keys.release(0);
        assert_eq!(keys.pending, [(0, true), (0, false), (0, true), (0, false)]);
        keys.effective[0] = None;
    }
    #[test]
    fn pad_combination_matches_both_key_and_modifiers() {
        let mut keys = Keys::new();
        keys.effective[12] = Some(Chord { key: 75, mods: 6 });
        for (key, mods) in [(75, 2), (76, 6), (75, 6)] {
            keys.notified(&Message {
                w_param: FIRST_ID + 12,
                l_param: (key << 16) | mods,
                ..Default::default()
            });
        }
        assert_eq!(keys.pending, [(12, true)]);
        keys.effective[12] = None;
    }

    #[test]
    fn reserved_or_duplicate_keys_are_excluded_from_effective_bindings() {
        let mut keys = Keys::new();
        let mut wanted = [None; 13];
        wanted[0] = Some(Chord { key: 134, mods: 0 });
        wanted[1] = wanted[0];
        wanted[2] = Some(Chord { key: 123, mods: 0 });
        let status = keys.configure(wanted);
        assert!(keys.effective[1..].iter().all(Option::is_none));
        assert!(status.0.contains("F12"));
    }
}
