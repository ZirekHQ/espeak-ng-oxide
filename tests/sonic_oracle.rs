//! `synthesize::tempo` against C `sonic` (`sonicSetSpeed`, `sonicSetPitch`, quality 0).
//!
//! Opt-in: `SONIC_SRC=<dir with sonic.c and sonic.h> cargo test --release --test sonic_oracle -- --ignored --nocapture`.
//! The port is a pitch-synchronous overlap-add, not a transliteration of sonic, so the
//! comparison is on length, fundamental frequency and level, not on samples.

mod repo_data;

use espeak_ng::synthesize::tempo::{change_pitch, change_tempo};
use espeak_ng::EspeakNg;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const RATE: u32 = 22_050;
const SONIC_QUALITY: &str = "0";

fn sonic_src() -> PathBuf {
    let dir = std::env::var("SONIC_SRC").expect("SONIC_SRC must name the sonic source directory");
    let dir = PathBuf::from(dir);
    for file in ["sonic.c", "sonic.h"] {
        assert!(dir.join(file).is_file(), "{} missing in SONIC_SRC", file);
    }
    dir
}

fn build_driver(src: &Path) -> PathBuf {
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("sonic_driver");
    let status = Command::new("cc")
        .args(["-O2", "-o"])
        .arg(&out)
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/sonic/driver.c"))
        .arg(src.join("sonic.c"))
        .arg("-I")
        .arg(src)
        .arg("-lm")
        .status()
        .expect("cc must run");
    assert!(status.success(), "building the sonic driver failed");
    out
}

fn run_c(driver: &Path, pcm: &[i16], speed: f64, pitch: f64) -> Vec<i16> {
    let mut child = Command::new(driver)
        .args([RATE.to_string(), speed.to_string(), pitch.to_string()])
        .arg(SONIC_QUALITY)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("driver must start");
    let mut stdin = child.stdin.take().expect("stdin");
    let bytes: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
    let writer = std::thread::spawn(move || stdin.write_all(&bytes));
    let out = child.wait_with_output().expect("driver output");
    writer
        .join()
        .expect("writer thread")
        .expect("write to driver");
    assert!(out.status.success(), "driver failed");
    out.stdout
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i16::from_le_bytes(*b))
        .collect()
}

fn tone(f0: f64, secs: f64) -> Vec<i16> {
    let n = (RATE as f64 * secs) as usize;
    (0..n)
        .map(|i| {
            let t = i as f64 / RATE as f64;
            let v: f64 = (1..=6)
                .map(|h| (2.0 * std::f64::consts::PI * f0 * h as f64 * t).sin() / h as f64)
                .sum();
            (v * 6000.0) as i16
        })
        .collect()
}

fn speech() -> Vec<i16> {
    let engine = repo_data::load(|dir| EspeakNg::builder().voice("en").data_dir(dir).build())
        .expect("espeak-ng-data must be present");
    assert_eq!(engine.sample_rate(), RATE);
    let pcm = engine
        .synth("The quick brown fox jumps over the lazy dog, and then it sleeps.")
        .expect("synth")
        .0;
    assert!(!pcm.is_empty(), "synthesis returned no audio");
    pcm.to_vec()
}

fn rms(s: &[i16]) -> f64 {
    (s.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / s.len().max(1) as f64).sqrt()
}

fn f0(s: &[i16]) -> f64 {
    let mid = &s[s.len() / 4..s.len() * 3 / 4];
    let (lo, hi) = (RATE as usize / 400, RATE as usize / 60);
    let score = |lag: usize| -> f64 {
        mid.iter()
            .zip(&mid[lag..])
            .map(|(&a, &b)| a as f64 * b as f64)
            .sum::<f64>()
            / (mid.len() - lag) as f64
    };
    let scores: Vec<f64> = (lo..hi).map(score).collect();
    let peak = scores.iter().cloned().fold(f64::MIN, f64::max);
    let first = scores
        .iter()
        .position(|&s| s >= 0.9 * peak)
        .expect("a lag reaches the peak");
    let window = &scores[first..(first + 8).min(scores.len())];
    let top = window.iter().cloned().fold(f64::MIN, f64::max);
    let best = lo
        + first
        + window
            .iter()
            .position(|&s| s == top)
            .expect("top in window");
    RATE as f64 / best as f64
}

struct Row {
    label: String,
    len_ratio: f64,
    f0_ratio: f64,
    rms_ratio: f64,
}

fn compare(label: &str, port: &[i16], c: &[i16]) -> Row {
    assert!(!c.is_empty() && !port.is_empty(), "{label}: empty output");
    Row {
        label: label.to_string(),
        len_ratio: port.len() as f64 / c.len() as f64,
        f0_ratio: f0(port) / f0(c),
        rms_ratio: rms(port) / rms(c),
    }
}

#[test]
#[ignore = "needs SONIC_SRC and cc"]
fn tempo_and_pitch_track_c_sonic() {
    let driver = build_driver(&sonic_src());
    let signals = [
        ("tone120", tone(120.0, 2.0)),
        ("tone210", tone(210.0, 2.0)),
        ("speech", speech()),
    ];
    let mut rows = Vec::new();
    for (name, pcm) in &signals {
        for speed in [0.5, 0.75, 1.5, 2.0] {
            let port = change_tempo(pcm, speed, RATE);
            rows.push(compare(
                &format!("{name} tempo {speed}"),
                &port,
                &run_c(&driver, pcm, speed, 1.0),
            ));
        }
        for pitch in [0.7, 1.4, 2.0] {
            let port = change_pitch(pcm, pitch, RATE);
            rows.push(compare(
                &format!("{name} pitch {pitch}"),
                &port,
                &run_c(&driver, pcm, 1.0, pitch),
            ));
        }
    }
    println!("{:<22} {:>8} {:>8} {:>8}", "case", "len", "f0", "rms");
    for r in &rows {
        println!(
            "{:<22} {:>8.3} {:>8.3} {:>8.3}",
            r.label, r.len_ratio, r.f0_ratio, r.rms_ratio
        );
    }
    let bad: Vec<&str> = rows
        .iter()
        .filter(|r| {
            !(0.95..1.05).contains(&r.len_ratio)
                || !(0.97..1.03).contains(&r.f0_ratio)
                || !(0.8..1.25).contains(&r.rms_ratio)
        })
        .map(|r| r.label.as_str())
        .collect();
    assert!(bad.is_empty(), "port diverges from C sonic: {bad:?}");
}
