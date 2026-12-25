// C `espeak_ng_SetVoiceByName("mn")` finds no file `mn`; `SelectVoiceByName` then matches `xgn/mn`
// before `xgn/mn-f` (Ankhmaa). Values: PCM byte counts from C f0fb11a8 `espeak-ng -v <voice> -w`.
// C seeds the Mongolian breath noise from the clock, so only lengths compare.

#[path = "common/wav.rs"]
mod wav;

const CASES: &[(&str, &[&str], usize)] = &[
    ("mn", &["--", "сайн байна уу"], 58904),
    ("Mongolian", &["--", "сайн байна уу"], 58904),
    ("xgn/mn", &["--", "сайн байна уу"], 58904),
    ("Ankhmaa", &["--", "сайн байна уу"], 58694),
    ("mn-f", &["--", "сайн байна уу"], 58694),
    ("xgn/mn-f", &["--", "сайн байна уу"], 58694),
    (
        "Ankhmaa",
        &[
            "-m",
            "--",
            "<speak>сайн <voice name=\"mn\">байна</voice> уу</speak>",
        ],
        60608,
    ),
    (
        "mn",
        &[
            "-m",
            "--",
            "<speak>сайн <voice name=\"Ankhmaa\">байна</voice> уу</speak>",
        ],
        58128,
    ),
];

#[test]
fn a_mongolian_voice_name_selects_the_voice_c_selects() {
    let bad: Vec<String> = CASES
        .iter()
        .filter_map(|&(voice, args, len)| {
            let got = wav::wav_samples(&["-v", voice], args).len();
            (got != len).then(|| format!("{voice} {args:?}: {got}, C {len}"))
        })
        .collect();
    assert!(bad.is_empty(), "differs from C:\n{}", bad.join("\n"));
}
