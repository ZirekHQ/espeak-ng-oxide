// `Synthesizer::with_carried` makes `synthesize_codes`, its streaming form and its marked form skip
// the clauses an earlier render spoke. With a data directory, the first clause's audio followed by
// the rest equals a whole render (#251).

use std::path::{Path, PathBuf};

use espeak_ng::phoneme::PhonemeData;
use espeak_ng::synthesize::cgen::{Resumed, SynthGlobals};
use espeak_ng::synthesize::{Synthesizer, VoiceParams};
use espeak_ng::translate::{PhonemeCode, Translator};

const TEXT: &str = "One. Two.";

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("espeak-ng-data")
}

fn inputs(data_dir: Option<PathBuf>) -> (Vec<PhonemeCode>, PhonemeData, VoiceParams) {
    inputs_of(TEXT, data_dir)
}

fn inputs_of(
    text: &str,
    data_dir: Option<PathBuf>,
) -> (Vec<PhonemeCode>, PhonemeData, VoiceParams) {
    let mut phdata = PhonemeData::load(&dir()).expect("phdata");
    phdata.select_table_by_name("en").expect("en table");
    let codes = Translator::new("en", Some(&dir()))
        .expect("translator")
        .translate_to_codes(text)
        .expect("codes");
    let voice = VoiceParams {
        lang: "en".to_string(),
        data_dir,
        ..VoiceParams::default()
    };
    (codes, phdata, voice)
}

fn carried(samples: usize) -> Resumed {
    Resumed {
        clauses: 1,
        samples,
        ..Resumed::default()
    }
}

/// The first clause's audio, rendered on `globals`, which keep the state it left.
fn first_clause(globals: &SynthGlobals) -> Vec<i16> {
    first_clause_of(TEXT, globals)
}

fn first_clause_of(text: &str, globals: &SynthGlobals) -> Vec<i16> {
    let (codes, phdata, voice) = inputs_of(text, Some(dir()));
    let mut head = Vec::new();
    Synthesizer::new(voice)
        .with_globals(globals)
        .synthesize_codes_streaming(&codes, &phdata, &mut |chunk, _| {
            head.extend_from_slice(chunk);
            !head.is_empty()
        })
        .expect("first clause");
    head
}

fn whole() -> Vec<i16> {
    let (codes, phdata, voice) = inputs(Some(dir()));
    Synthesizer::new(voice)
        .synthesize_codes(&codes, &phdata)
        .expect("whole")
}

#[test]
fn synthesize_codes_goes_on_after_the_carried_clause() {
    let full = whole();
    let globals = SynthGlobals::default();
    let head = first_clause(&globals);
    assert!(!head.is_empty() && head.len() < full.len());
    let (codes, phdata, voice) = inputs(Some(dir()));
    let rest = Synthesizer::new(voice)
        .with_globals(&globals)
        .with_carried(carried(head.len()))
        .synthesize_codes(&codes, &phdata)
        .expect("rest");
    assert_eq!([head, rest].concat(), full);
}

#[test]
fn streamed_codes_go_on_after_the_carried_clause() {
    let full = whole();
    let globals = SynthGlobals::default();
    let head = first_clause(&globals);
    let (codes, phdata, voice) = inputs(Some(dir()));
    let mut rest = Vec::new();
    Synthesizer::new(voice)
        .with_globals(&globals)
        .with_carried(carried(head.len()))
        .synthesize_codes_streaming(&codes, &phdata, &mut |chunk, _| {
            rest.extend_from_slice(chunk);
            false
        })
        .expect("rest");
    assert_eq!([head, rest].concat(), full);
}

#[test]
fn word_marks_go_on_from_the_carried_samples() {
    let globals = SynthGlobals::default();
    let head = first_clause(&globals);
    let (codes, phdata, voice) = inputs(Some(dir()));
    let (rest, words, _) = Synthesizer::new(voice)
        .with_globals(&globals)
        .with_carried(carried(head.len()))
        .synthesize_codes_with_marks(&codes, &phdata)
        .expect("rest");
    assert!(!rest.is_empty());
    assert_eq!(words.first(), Some(&head.len()));
    assert!(words.iter().all(|&w| w >= head.len()));
}

#[test]
fn sentence_marks_after_a_carried_clause_equal_those_of_a_whole_render() {
    for text in ["One, two. Three.", "One. Two. Three."] {
        let (codes, phdata, voice) = inputs_of(text, Some(dir()));
        let (_, _, whole) = Synthesizer::new(voice.clone())
            .synthesize_codes_with_marks(&codes, &phdata)
            .expect("whole");
        let globals = SynthGlobals::default();
        let head = first_clause_of(text, &globals);
        let (_, _, rest) = Synthesizer::new(voice)
            .with_globals(&globals)
            .with_carried(carried(head.len()))
            .synthesize_codes_with_marks(&codes, &phdata)
            .expect("rest");
        assert_eq!(rest.len(), 1, "{text:?}");
        assert_eq!(rest.last(), whole.last(), "{text:?}");
    }
}

#[test]
fn a_voice_without_data_skips_the_carried_clause() {
    let (codes, phdata, voice) = inputs(None);
    let full = Synthesizer::new(voice.clone())
        .synthesize_codes(&codes, &phdata)
        .expect("whole");
    let rest = Synthesizer::new(voice)
        .with_carried(carried(0))
        .synthesize_codes(&codes, &phdata)
        .expect("rest");
    assert!(!rest.is_empty() && rest.len() < full.len());
}
