#![cfg(feature = "wav-analysis")]

use espeak_ng::analysis::{Pcm, PitchOptions};

fn wav(channels: u16, rate: u32, frames: &[i16]) -> Vec<u8> {
    let data: Vec<u8> = frames.iter().flat_map(|s| s.to_le_bytes()).collect();
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2 * u32::from(channels)).to_le_bytes());
    out.extend_from_slice(&(2 * channels).to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&data);
    out
}

#[test]
fn parse_wav_never_panics_on_a_cut_file() {
    let bytes = wav(1, 22_050, &[1, 2, 3, 4, 5, 6, 7, 8]);
    for cut in 0..=bytes.len() {
        let _ = Pcm::parse_wav(&bytes[..cut]);
    }
}

#[test]
fn parse_wav_clamps_a_chunk_size_that_overruns_the_file() {
    let mut bytes = wav(1, 22_050, &[1, 2, 3, 4]);
    bytes[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
    let pcm = Pcm::parse_wav(&bytes).expect("data chunk is clamped to the file");
    assert_eq!(pcm.samples, vec![1, 2, 3, 4]);
}

#[test]
fn parse_wav_averages_channels_toward_zero() {
    let bytes = wav(2, 44_100, &[100, 201, -4, -7, 5, 5]);
    let pcm = Pcm::parse_wav(&bytes).expect("stereo PCM parses");
    assert_eq!(pcm.sample_rate, 44_100);
    assert_eq!(pcm.samples, vec![150, -5, 5]);
}

#[test]
fn parse_wav_drops_a_trailing_partial_frame() {
    let bytes = wav(2, 22_050, &[10, 20, 30]);
    let pcm = Pcm::parse_wav(&bytes).expect("stereo PCM parses");
    assert_eq!(pcm.samples, vec![15]);
}

#[test]
fn analysis_handles_signals_shorter_than_one_frame() {
    let pcm = Pcm::from_samples(vec![1000, -1000, 500], 22_050);
    assert_eq!(pcm.energy_envelope(1024, 256).len(), 1);
    assert!(pcm.pitch_track(PitchOptions::default()).is_empty());
    assert_eq!(pcm.avg_spectrum(1024, 256).len(), 513);
    assert!(pcm.spectral_centroid(1024, 256).is_finite());
    assert!(pcm.spectral_flatness(1024, 256).is_finite());
}

#[test]
fn compare_handles_empty_and_single_sample_signals() {
    let empty = Pcm::from_samples(Vec::new(), 22_050);
    let one = Pcm::from_samples(vec![7], 22_050);
    let sim = espeak_ng::analysis::compare(&empty, &one);
    assert_eq!(sim.dur_ratio, 0.0);
    assert_eq!(sim.rms_ratio, 0.0);
}
