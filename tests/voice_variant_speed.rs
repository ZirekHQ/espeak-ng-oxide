// C `LoadVoice`: `speed` and `fast_test2` run `SetSpeed(3)` at once; a variant's `VoiceReset`
// resets `speed_percent` without another. That speed lasts until the rate is set again.
// Values: PCM byte counts from C `espeak-ng <before> -w <file> <after>`.

mod repo_data;
#[path = "common/wav.rs"]
mod wav;

use espeak_ng::{EspeakNg, Parameter};

const CASES: &[(&[&str], &[&str], usize)] = &[
    (&["-v", "uk+f3"], &["--", "привіт світ"], 69146),
    (&["-v", "uk+fast"], &["--", "привіт світ"], 55324),
    (&["-v", "sv+f3"], &["--", "hej på dig"], 23376),
    (&["-v", "be+m1"], &["--", "[[s]]"], 19754),
    (&["-v", "ps+f3"], &["--", "[[s]]"], 19942),
    (&["-v", "uk+f3", "-s", "175"], &["--", "привіт світ"], 55158),
    (&["-s", "120", "-v", "uk+f3"], &["--", "привіт світ"], 82366),
    (&["-v", "uk", "-s", "140"], &["--", "привіт світ"], 88820),
    (
        &["-v", "en"],
        &[
            "-m",
            "--",
            "<speak>one <voice name=\"uk+f3\">привіт світ</voice> two</speak>",
        ],
        241390,
    ),
    (
        &["-v", "en"],
        &[
            "-m",
            "--",
            "<speak>one <voice name=\"uk\">привіт світ</voice> two</speak>",
        ],
        98426,
    ),
    (
        &["-v", "uk+f3"],
        &[
            "-m",
            "--",
            "<speak>привіт <prosody rate=\"150%\">світ</prosody> привіт</speak>",
        ],
        75904,
    ),
    (
        &["-v", "uk+f3"],
        &[
            "-m",
            "--",
            "<speak>привіт <voice name=\"en\">one two</voice> світ</speak>",
        ],
        101644,
    ),
];

#[test]
fn a_variant_keeps_the_speed_its_voice_file_set_as_c_does() {
    let bad: Vec<String> = CASES
        .iter()
        .filter_map(|&(before, after, len)| {
            let got = wav::wav_samples(before, after).len();
            (got != len).then(|| format!("{before:?} {after:?}: {got}, C {len}"))
        })
        .collect();
    assert!(bad.is_empty(), "differs from C:\n{}", bad.join("\n"));
}

fn uk_f3_samples(rate: Option<u32>, set_after_build: bool) -> Option<usize> {
    let mut engine = repo_data::load(|dir| {
        let b = EspeakNg::builder().voice("uk+f3").data_dir(dir);
        match rate {
            Some(r) => b.rate(r),
            None => b,
        }
        .build()
    })?;
    if set_after_build {
        engine.set_parameter(Parameter::Rate, 175);
    }
    let pcm = engine.synth("привіт світ").expect("synth").0;
    assert!(!pcm.is_empty(), "empty output");
    Some(pcm.len())
}

#[test]
fn a_rate_set_after_the_variant_replaces_its_voice_speed_as_c_does() {
    for (rate, after, c_bytes) in [
        (None, false, 69146),
        (Some(175), false, 55158),
        (None, true, 55158),
    ] {
        let Some(got) = uk_f3_samples(rate, after) else {
            return;
        };
        assert_eq!(got * 2, c_bytes, "rate {rate:?}, set after build {after}");
    }
}

fn second_call_samples(rate_between: bool) -> Option<usize> {
    let mut engine =
        repo_data::load(|dir| EspeakNg::builder().voice("uk+f3").data_dir(dir).build())?;
    let first = engine.synth("\u{1}250Sтак").expect("synth").0;
    assert_eq!(first.len() * 2, 16012, "first call");
    if rate_between {
        engine.set_parameter(Parameter::Rate, 175);
    }
    let pcm = engine.synth("так").expect("synth").0;
    assert!(!pcm.is_empty(), "empty output");
    Some(pcm.len())
}

// Values: PCM byte counts from C `espeak-ng -v uk+f3`: the second line of stdin
// "\x01250Sтак\nтак\n" less the first, and `-s 175 -- так`.
#[test]
fn an_embedded_speed_carries_into_the_next_call_as_c_does() {
    for (rate_between, c_bytes) in [(false, 16022), (true, 27214)] {
        let Some(got) = second_call_samples(rate_between) else {
            return;
        };
        assert_eq!(got * 2, c_bytes, "rate set between calls: {rate_between}");
    }
}
