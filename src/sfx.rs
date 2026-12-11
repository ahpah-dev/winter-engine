//! Pure-Rust procedural synth SFX & WAV exporter (with optional live rodio playback).
use std::f32::consts::TAU;
use std::path::Path;

pub const SAMPLE_RATE: u32 = 44100;

pub const SFX_PRESETS: &[&str] = &[
    "jump", "coin", "laser", "hit", "explosion", "powerup", "click", "step", "win", "frost",
];

pub fn synthesize(preset: &str, seed: u64) -> Vec<f32> {
    let mut rng = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut next_noise = || -> f32 {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
        let bits = ((rng >> 32) as u32) as f32 / u32::MAX as f32;
        bits * 2.0 - 1.0
    };

    match preset.trim().to_ascii_lowercase().as_str() {
        "jump" => render_samples(0.22, |t, _| {
            let f = 220.0 + 480.0 * (t / 0.22).powf(0.8);
            let env = (1.0 - t / 0.22).powf(1.4);
            ((TAU * f * t).sin() * 0.6 + (TAU * f * 2.0 * t).sin() * 0.15) * env * 0.45
        }),
        "coin" | "collect" | "crystal" => render_samples(0.28, |t, _| {
            let f = if t < 0.09 { 987.77 } else { 1318.51 };
            let env = (1.0 - t / 0.28).powf(1.6);
            ((TAU * f * t).sin() + 0.3 * (TAU * f * 2.0 * t).sin()) * env * 0.36
        }),
        "laser" | "shoot" | "snowball" => render_samples(0.18, |t, _| {
            let f = 920.0 * (1.0 - t / 0.18) + 140.0;
            let env = (1.0 - t / 0.18).powf(1.2);
            (TAU * f * t).sin().signum() * 0.3 * env
        }),
        "hit" | "hurt" => render_samples(0.16, |t, _| {
            let env = (1.0 - t / 0.16).powf(2.0);
            let n = next_noise();
            ((TAU * 130.0 * (1.0 - t * 3.0).max(0.2) * t).sin() * 0.6 + n * 0.4) * env * 0.5
        }),
        "explosion" | "boom" => render_samples(0.55, |t, _| {
            let env = (1.0 - t / 0.55).powf(2.2);
            let n = next_noise();
            let sub = (TAU * (75.0 * (1.0 - t).max(0.25)) * t).sin();
            (n * 0.7 + sub * 0.5) * env * 0.55
        }),
        "powerup" => render_samples(0.45, |t, _| {
            let step = (t / 0.075).floor();
            let f = 440.0 * 1.18f32.powf(step);
            let env = (1.0 - t / 0.45).powf(1.1);
            (TAU * f * t).sin() * env * 0.38
        }),
        "click" | "ui" => render_samples(0.05, |t, _| {
            let env = (1.0 - t / 0.05).powf(3.0);
            (TAU * 1450.0 * t).sin() * env * 0.3
        }),
        "step" => render_samples(0.08, |t, _| {
            let env = (1.0 - t / 0.08).powf(2.5);
            next_noise() * env * 0.22
        }),
        "win" | "fanfare" => render_samples(0.65, |t, _| {
            let notes = [523.25, 659.25, 783.99, 1046.5];
            let idx = ((t / 0.14) as usize).min(notes.len() - 1);
            let f = notes[idx];
            let env = (1.0 - t / 0.65).powf(1.1);
            ((TAU * f * t).sin() * 0.7 + (TAU * f * 1.5 * t).sin() * 0.2) * env * 0.35
        }),
        _ => render_samples(0.30, |t, _| {
            // "frost" shimmer
            let env = (1.0 - t / 0.30).powf(1.5);
            let shimmer = (TAU * 1174.66 * t).sin() * 0.4 + (TAU * 1567.98 * t).sin() * 0.3;
            (shimmer + next_noise() * 0.12) * env * 0.35
        }),
    }
}

fn render_samples<F>(duration_secs: f32, mut f: F) -> Vec<f32>
where
    F: FnMut(f32, usize) -> f32,
{
    let n = (duration_secs * SAMPLE_RATE as f32) as usize;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE as f32;
        out.push(f(t, i).clamp(-0.98, 0.98));
    }
    out
}

pub fn write_wav(path: &Path, preset: &str, seed: u64) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
    }
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec).map_err(|e| format!("{}: {e}", path.display()))?;
    for s in synthesize(preset, seed) {
        let q = (s * i16::MAX as f32) as i16;
        writer.write_sample(q).map_err(|e| e.to_string())?;
    }
    writer.finalize().map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(feature = "gui")]
pub fn play_async(preset: &str) {
    let samples = synthesize(preset, 42);
    std::thread::spawn(move || {
        if let Ok(stream) = rodio::DeviceSinkBuilder::open_default_sink() {
            let sink = rodio::Player::connect_new(stream.mixer());
            let channels = std::num::NonZero::new(1u16).unwrap();
            let rate = std::num::NonZero::new(SAMPLE_RATE).unwrap();
            let src = rodio::buffer::SamplesBuffer::new(channels, rate, samples);
            sink.append(src);
            sink.sleep_until_end();
        }
    });
}

#[cfg(not(feature = "gui"))]
pub fn play_async(_preset: &str) {}
