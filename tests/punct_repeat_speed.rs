// C `AnnouncePunctuation` speaks a punctuation name repeated 2 or 3 times faster only while
// `embedded_value[EMBED_S]` is below 300. That value is the rate, or the speed an embedded
// command left in an earlier clause or call.

mod repo_data;
#[path = "common/wav.rs"]
mod wav;

use espeak_ng::{EspeakNg, Parameter};

// Values: PCM byte counts from C `espeak-ng --punct <args> -w <file>`.
const CASES: &[(&[&str], usize)] = &[
    (&["-s", "175", "--", "a ** b"], 70500),
    (&["-s", "300", "--", "a ** b"], 37440),
    (&["-s", "350", "--", "a ** b"], 30312),
    (&["--", "\u{1}350S a. b ** c"], 41342),
    (
        &[
            "-m",
            "--",
            "<speak><prosody rate=\"x-fast\">a. b ** c</prosody></speak>",
        ],
        68302,
    ),
];

#[test]
fn repeated_punctuation_names_read_the_speed_in_effect_as_c_does() {
    let bad: Vec<String> = CASES
        .iter()
        .filter_map(|&(args, len)| {
            let got = wav::wav_samples(&["--punct"], args).len();
            (got != len).then(|| format!("{args:?}: {got}, C {len}"))
        })
        .collect();
    assert!(bad.is_empty(), "differs from C:\n{}", bad.join("\n"));
}

// Values: PCM byte counts (2 per sample) from C `espeak-ng --punct -w`: stdin "\x01350Sa\n"
// alone, and stdin "\x01350Sa\na ** b\n" less that.
#[test]
fn repeated_punctuation_names_read_a_speed_carried_from_the_last_call_as_c_does() {
    let Some(mut engine) =
        repo_data::load(|dir| EspeakNg::builder().voice("en").data_dir(dir).build())
    else {
        return;
    };
    engine.set_parameter(Parameter::Punctuation, 1);
    let first = engine.synth("\u{1}350Sa").expect("synth").0;
    assert_eq!(first.len() * 2, 4080, "first call");
    let second = engine.synth("a ** b").expect("synth").0;
    assert_eq!(second.len() * 2, 30332, "second call");
}
