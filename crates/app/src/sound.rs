// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! Plays a signaling tone on the computer, to hear it before it is written. The tone is made as the radio makes it
//! (`sigtone.c`, as in the web editor): a sine a step, faded in and out over 2 ms, and cut where the radio cuts it. The
//! system's own player sounds it, so the program needs no sound library.

use eframe::egui;
use rfcps_core::kv::{SigRecord, SIG_HZ_MAX, SIG_MS_MAX, SIG_STEPS};

const RATE: u32 = 44_100;
const FADE_MS: f64 = 2.0;
const LEVEL: f64 = 0.25;
/// Silence before and after: some players lose the first moments, and cut the last.
const QUIET_MS: u32 = 80;

#[derive(Clone, Default, PartialEq, Debug)]
pub enum State {
    #[default]
    Idle,
    Playing,
    Failed(String),
}

fn id() -> egui::Id {
    egui::Id::unique("signaling_tone_sound")
}

pub fn state(ctx: &egui::Context) -> State {
    ctx.data(|d| d.get_temp(id())).unwrap_or_default()
}

fn set(ctx: &egui::Context, s: State) {
    ctx.data_mut(|d| d.insert_temp(id(), s));
    ctx.request_repaint();
}

/// The steps that sound, as (Hz, ms) with 0 Hz a pause: up to the first of 0 ms, and no more than the radio plays in all.
pub fn steps(r: &SigRecord) -> Vec<(u16, u16)> {
    let mut left = SIG_MS_MAX;
    let mut out = Vec::new();
    for i in 0..SIG_STEPS {
        let ms = r.ms[i].min(left);
        if ms == 0 {
            break;
        }
        out.push((r.hz[i].min(SIG_HZ_MAX), ms));
        left -= ms;
    }
    out
}

/// The length of the chain as set, which can be more than the radio plays.
pub fn total_ms(r: &SigRecord) -> u32 {
    r.ms.iter().take_while(|ms| **ms > 0).map(|ms| u32::from(*ms)).sum()
}

fn samples(ms: u32) -> usize {
    (u64::from(RATE) * u64::from(ms) / 1000) as usize
}

/// A mono 16-bit WAV file of the steps.
fn wav(steps: &[(u16, u16)]) -> Vec<u8> {
    let mut pcm: Vec<i16> = vec![0; samples(QUIET_MS)];
    for &(hz, ms) in steps {
        let n = samples(u32::from(ms));
        let fade = f64::from(RATE) * FADE_MS / 1000.0;
        for i in 0..n {
            let t = i as f64;
            let edge = (t / fade).min((n - i) as f64 / fade).min(1.0);
            let s = (std::f64::consts::TAU * f64::from(hz) * t / f64::from(RATE)).sin();
            pcm.push((s * edge * LEVEL * f64::from(i16::MAX)) as i16);
        }
    }
    pcm.resize(pcm.len() + samples(QUIET_MS), 0);
    let bytes = pcm.len() as u32 * 2;
    let mut w = Vec::with_capacity(44 + bytes as usize);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + bytes).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    for v in [16u32, 1 | 1 << 16, RATE, RATE * 2, 2 | 16 << 16] {
        w.extend_from_slice(&v.to_le_bytes());
    }
    w.extend_from_slice(b"data");
    w.extend_from_slice(&bytes.to_le_bytes());
    pcm.iter().for_each(|s| w.extend_from_slice(&s.to_le_bytes()));
    w
}

/// Plays the tone on a thread of its own; `state` says when it is over. One at a time.
pub fn play(ctx: &egui::Context, r: &SigRecord) {
    let steps = steps(r);
    if steps.is_empty() || state(ctx) == State::Playing {
        return;
    }
    set(ctx, State::Playing);
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let r = sound(&wav(&steps));
        set(&ctx, r.map_or_else(State::Failed, |()| State::Idle));
    });
}

/// Plays a WAV file and returns when it is over.
#[cfg(all(windows, not(test)))]
fn sound(wav: &[u8]) -> Result<(), String> {
    #[link(name = "winmm")]
    extern "system" {
        fn PlaySoundW(sound: *const u8, module: *const core::ffi::c_void, flags: u32) -> i32;
    }
    const SND_NODEFAULT: u32 = 0x0002;
    const SND_MEMORY: u32 = 0x0004;
    // SAFETY: with SND_MEMORY the pointer is a whole WAV file in memory, which outlives the call: without SND_ASYNC it
    // returns when the sound is over.
    let ok = unsafe { PlaySoundW(wav.as_ptr(), core::ptr::null(), SND_MEMORY | SND_NODEFAULT) };
    if ok == 0 { Err("Windows could not play the tone.".into()) } else { Ok(()) }
}

#[cfg(all(not(windows), not(test)))]
fn sound(wav: &[u8]) -> Result<(), String> {
    use std::process::{Command, Stdio};
    let path = std::env::temp_dir().join(format!("rfcps-tone-{}.wav", std::process::id()));
    std::fs::write(&path, wav).map_err(|e| format!("The tone could not be played: {e}"))?;
    let players: &[&[&str]] = if cfg!(target_os = "macos") { &[&["afplay"]] } else { &[&["pw-play"], &["paplay"], &["aplay", "-q"]] };
    // the first that is there and works: a player can be installed without its sound server running
    let done = players.iter().any(|p| {
        let run = Command::new(p[0]).args(&p[1..]).arg(&path).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
        run.is_ok_and(|s| s.success())
    });
    let _ = std::fs::remove_file(&path);
    if done { Ok(()) } else { Err("No sound here: none of the system's players could play the tone.".into()) }
}

/// The tests make no sound.
#[cfg(test)]
fn sound(wav: &[u8]) -> Result<(), String> {
    assert!(wav.starts_with(b"RIFF"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(s: &[(u16, u16)]) -> SigRecord {
        let mut r = SigRecord::default();
        for (i, (hz, ms)) in s.iter().enumerate() {
            (r.hz[i], r.ms[i]) = (*hz, *ms);
        }
        r
    }

    #[test]
    fn a_chain_ends_at_the_first_empty_step_and_where_the_radio_cuts_it() {
        assert!(steps(&rec(&[])).is_empty());
        let r = rec(&[(1000, 100), (0, 50), (800, 0), (600, 300)]);
        assert_eq!((steps(&r), total_ms(&r)), (vec![(1000, 100), (0, 50)], 150));
        let r = rec(&[(1000, 600), (500, 600), (700, 100)]);
        assert_eq!((steps(&r), total_ms(&r)), (vec![(1000, 600), (500, 300)], 1300));
    }

    /// The pitch of each step, counted from the samples: zero crossings on the way up.
    #[test]
    fn the_sound_has_each_steps_pitch_and_length() {
        let s = [(1000u16, 200u16), (0, 100), (440, 300)];
        let w = wav(&s);
        let pcm: Vec<i16> = w[44..].chunks(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        assert_eq!(pcm.len(), samples(600) + 2 * samples(QUIET_MS));
        assert_eq!(u32::from_le_bytes(w[4..8].try_into().unwrap()) as usize, w.len() - 8);
        let mut at = samples(QUIET_MS);
        assert!(pcm[..at].iter().all(|v| *v == 0));
        for (hz, ms) in s {
            let part = &pcm[at..at + samples(ms.into())];
            let ups = part.windows(2).filter(|p| p[0] <= 0 && p[1] > 0).count() as i32;
            assert!((ups - i32::from(hz) * i32::from(ms) / 1000).abs() <= 1, "{hz} Hz for {ms} ms: {ups} waves");
            let peak = part.iter().map(|v| v.unsigned_abs()).max().unwrap();
            assert!(if hz == 0 { peak == 0 } else { (7900..=8200).contains(&peak) });
            assert!(part[0].abs() < 200 && part[part.len() - 1].abs() < 800, "faded, so it doesn't click");
            at += samples(ms.into());
        }
    }
}
