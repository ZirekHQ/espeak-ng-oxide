// tests/last_word_api.rs
//
// The word that an unknown `_^_name` switch repeats, kept from one call of the Rust API to the
// next. A stream that the callback stops in clause one leaves the word of that clause, not a
// later one. The expected samples come from the reference C library (f0fb11a8): probe scenario
// `multi en 0x100 !8000 "One. Two. Three." "[[_^_zz]]"` in capi/tests/c/probe.c.

mod repo_data;

use espeak_ng::translate::{LastWord, Translator};
use espeak_ng::EspeakNg;

const AFTER_ONE: (usize, u64) = (7408, 0x40b3_d802_1a56_c684);
const TEXT: &str = "One. Two. Three.";
const REPEAT: &str = "[[_^_zz]]";

/// The hash `capi/tests/c/probe.c` prints; its seed is not the FNV-1a offset basis.
fn probe_hash(pcm: &[i16]) -> u64 {
    let bytes = pcm.iter().flat_map(|s| s.to_le_bytes());
    bytes.fold(1_469_598_103_934_665_603, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

fn engine() -> Option<EspeakNg> {
    let mut e = repo_data::load(|dir| EspeakNg::builder().voice("en").data_dir(dir).build())?;
    e.set_no_final_pause(true);
    e.set_phoneme_input(true);
    Some(e)
}

fn assert_repeats_the_first_word(
    markup: bool,
    stopped_stream: impl FnOnce(&EspeakNg) -> espeak_ng::Result<u32>,
) {
    let Some(mut e) = engine() else { return };
    e.set_markup(markup);
    stopped_stream(&e).expect("stopped stream");
    let (pcm, _) = e.synth(REPEAT).expect("synth");
    assert_eq!((pcm.len(), probe_hash(&pcm)), AFTER_ONE);
}

#[test]
fn a_stopped_stream_leaves_the_word_it_reached() {
    assert_repeats_the_first_word(false, |e| e.synth_streaming(TEXT, |_, _| true));
}

#[test]
fn a_stopped_stream_with_events_leaves_the_word_it_reached() {
    assert_repeats_the_first_word(false, |e| {
        e.synth_streaming_with_events(TEXT, |_, _, _| true)
    });
}

#[test]
fn a_stopped_markup_stream_leaves_the_word_it_reached() {
    assert_repeats_the_first_word(true, |e| {
        e.synth_streaming_with_events(TEXT, |_, _, _| true)
    });
}

#[test]
fn a_stopped_stream_of_texts_leaves_the_word_it_reached() {
    assert_repeats_the_first_word(false, |e| {
        e.synth_streaming_texts(&["One.", "Two."], |_, _| true)
    });
}

#[test]
fn a_stopped_stream_of_inputs_leaves_the_word_it_reached() {
    for texts in [vec!["One.", "Two."], vec![TEXT]] {
        assert_repeats_the_first_word(false, |e| {
            e.synth_streaming_inputs_with_events(texts, |_, _, _| true)
        });
    }
}

#[test]
fn isolated_calls_start_without_a_word_and_leave_none() {
    let Some(e) = engine() else { return };
    let ipa = |text: &str| e.text_to_phonemes(text).expect("phonemes");
    assert_eq!(ipa("cat"), "kˈat");
    let isolated = e.with_isolated_state(|| (ipa(REPEAT), ipa("dog"), ipa(REPEAT)));
    assert_eq!(isolated, (String::new(), "dˈɒɡ".into(), String::new()));
    assert_eq!(ipa(REPEAT), "kˈat");
}

#[test]
fn a_translator_keeps_hands_over_and_clears_the_word() {
    let load = |dir: &std::path::Path| Translator::new("en", Some(dir));
    let (Some(mut first), Some(mut second)) = (repo_data::load(load), repo_data::load(load)) else {
        return;
    };
    first.set_phoneme_input(true);
    second.set_phoneme_input(true);
    let ipa = |t: &Translator, text: &str| t.text_to_ipa(text).expect("ipa");
    assert_eq!(ipa(&first, "cat"), "kˈat");
    assert_eq!(ipa(&second, REPEAT), "");
    second.set_last_word(first.last_word());
    assert_eq!(ipa(&second, REPEAT), "kˈat");
    assert_eq!(ipa(&first, REPEAT), "kˈat");
    first.set_last_word(LastWord::default());
    assert_eq!(ipa(&first, REPEAT), "");
}
