//! Every plain-text entry point cuts clauses where C f0fb11a8's `ReadClause` cuts them.

use std::path::Path;
use std::process::Command;

use espeak_ng::{EspeakNg, EventKind, Translator};

#[path = "common/fnv.rs"]
mod fnv;
#[path = "common/transcript.rs"]
mod transcript;
#[path = "common/wav.rs"]
mod wav;

fn data() -> &'static Path {
    Path::new("espeak-ng-data")
}

fn engine() -> EspeakNg {
    EspeakNg::builder()
        .voice("en")
        .data_dir(data())
        .build()
        .expect("engine")
}

fn mnemonics(text: &str) -> String {
    mnemonics_in("en", text)
}

fn mnemonics_in(voice: &str, text: &str) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_espeak-ng-rs"))
        .arg(concat!("--path=", env!("CARGO_MANIFEST_DIR")))
        .env("ESPEAK_DATA_PATH", env!("CARGO_MANIFEST_DIR"))
        .args(["-v", voice, "-q", "-x", "--", text])
        .output()
        .expect("run espeak-ng-rs");
    assert!(out.status.success(), "{text:?}");
    String::from_utf8(out.stdout).expect("utf-8")
}

#[test]
fn blank_line_prints_two_lines() {
    assert_eq!(mnemonics("Hello\n\nworld"), "h@l'oU\nw'3:ld\n");
}

#[test]
fn synth_and_synth_with_events_agree() {
    for text in ["Hello world, this is a test.", "Hello.\n\nWorld."] {
        let (plain, _) = engine().synth(text).expect("synth");
        let (with_events, _, _) = engine().synth_with_events(text).expect("synth");
        assert!(!plain.is_empty(), "{text:?}");
        assert!(plain == with_events, "{text:?}: PCM differs");
    }
}

#[test]
fn words_join_to_the_transcription() {
    let text = "Dr. Who went. Then\n\nhe left, 'n man.";
    let translator = Translator::new("en", Some(data())).expect("translator");
    let words = translator.text_to_ipa_words(text).expect("words");
    let whole = translator.text_to_ipa(text).expect("ipa");
    let joined: Vec<&str> = words.iter().map(|word| word.phonemes.as_str()).collect();
    assert_eq!(joined.join(" "), whole.replace('\n', " "));
    for word in &words {
        let found = text.get(word.offset..word.offset + word.length);
        assert_eq!(found, Some(word.word.as_str()));
    }
}

#[test]
fn a_word_span_covers_the_characters_the_reader_drops() {
    let translator = Translator::new("en", Some(data())).expect("translator");
    let spans = |text: &str| -> Vec<(usize, usize)> {
        let words = translator.text_to_ipa_words(text).expect("words");
        words.iter().map(|w| (w.offset, w.length)).collect()
    };
    assert_eq!(spans("hel\u{ad}lo hello"), [(0, 7), (8, 5)]);
    assert_eq!(spans("one\u{200c}two two"), [(0, 9), (10, 3)]);
}

/// The sample count and each word event's position and length.
fn words(voice: &str, text: &str) -> (usize, Vec<(u32, u32)>) {
    let engine = EspeakNg::builder()
        .voice(voice)
        .data_dir(data())
        .build()
        .expect("engine");
    let (pcm, _, events) = engine.synth_with_events(text).expect("synth");
    let words = events
        .iter()
        .filter(|event| matches!(event.kind, EventKind::Word(_)))
        .map(|event| (event.text_position, event.length))
        .collect();
    (pcm.len(), words)
}

#[test]
fn a_no_break_space_behind_a_command_takes_the_commands_pause() {
    for (text, line, samples) in [
        ("w\u{1}S\u{a0}", "d'Vb@Lj,u: _|\n", 16_883),
        ("w\u{1}S\u{a0} a", "d'Vb@Lj,u: _| 'eI\n", 20_725),
    ] {
        assert_eq!(mnemonics(text), line, "{text:?}");
        assert_eq!(words("en", text).0, samples, "{text:?}");
    }
}

#[test]
fn a_backtick_glued_to_a_symbol_pauses_after_it() {
    for (voice, text, samples) in [
        ("ar", "`+I", 22_707),
        ("ar", "`+", 15_133),
        ("en", "`$", 13_035),
    ] {
        assert_eq!(words(voice, text).0, samples, "{voice} {text:?}");
    }
}

#[test]
fn a_backtick_the_language_reads_as_an_apostrophe_pauses_like_one() {
    for (text, samples) in [("`$2", 21_209), ("(`$2", 23_347), ("a`$2", 26_831)] {
        assert_eq!(words("tr", text).0, samples, "{text:?}");
    }
}

#[test]
fn punctuation_inside_a_word_does_not_hold_a_bracket_pause() {
    for (voice, text, samples) in [
        ("en", "(；+I", 21_614),
        ("en", "(…+I", 21_614),
        ("ar", "`；+I", 22_707),
    ] {
        assert_eq!(words(voice, text).0, samples, "{voice} {text:?}");
    }
}

#[test]
fn a_held_bracket_pause_comes_before_a_switched_word() {
    for (text, expected) in [
        ("\u{201c}+\u{562}\u{561}", "pj'u_:_: (hy)b'a(it)\n"),
        ("\u{201c}\u{61f} \u{562}\u{561}", "_:_:(hy)b'a(it)\n"),
    ] {
        assert_eq!(mnemonics_in("it", text), expected, "{text:?}");
    }
}

#[test]
fn a_blank_after_a_full_width_comma_starts_a_new_word() {
    assert_eq!(words("hr", "\u{300b}\u{ff0c} \u{61f}\u{bb}").0, 9_061);
}

#[test]
fn a_blank_and_an_unfinished_command_make_no_word() {
    assert_eq!(words("cs", " \u{1}").0, 154);
}

#[test]
fn a_fraction_stays_out_of_a_grouped_ordinal() {
    let engine = EspeakNg::builder()
        .voice("de")
        .data_dir(data())
        .build()
        .expect("engine");
    let ipa = |text| engine.text_to_phonemes(text).expect("phonemes");
    assert_eq!(ipa("1 234,5 678. mal"), ipa("1234,5 678. mal"));
}

#[test]
fn the_phonemizer_form_keeps_punctuation() {
    let engine = engine();
    let phonemized = |text| engine.text_to_phonemes_phonemizer(text).expect("phonemes");
    assert_eq!(
        phonemized("Hello, world! Are you there?"),
        "həlˈəʊ, wˈɜːld! ɑː juː ðˈeə?"
    );
    assert_eq!(phonemized("wait... what?!"), "wˈeɪt wˈɒt?");
    assert_eq!(phonemized("a; b: c."), "ˈeɪ; bˈiː: sˈiː.");
}

#[test]
fn a_soft_hyphen_is_not_counted_in_the_word() {
    for (voice, samples) in [("en", 23_724), ("pl", 24_914), ("ru", 21_630)] {
        let found = words(voice, "~\u{ad}. Ok");
        assert_eq!(found, (samples, vec![(1, 1), (5, 2)]), "{voice}");
    }
}

#[test]
fn persian_reads_a_non_joiner_as_a_hyphen() {
    let found = words("fa", "می\u{200c}روم سـلام");
    assert_eq!(found, (29_286, vec![(1, 2), (8, 4)]));
}

#[test]
fn next_line_characters_keep_every_word() {
    for (voice, a, b, samples, spans) in [
        ("am", "ሰላም", "ዓለም", 41_449, [(1, 3), (5, 3), (11, 3)]),
        ("ar", "مرحبا", "عالم", 55_506, [(1, 5), (7, 4), (14, 5)]),
        ("hr", "Dobar", "dan", 33_799, [(1, 5), (7, 3), (13, 5)]),
    ] {
        let text = format!("{a}\u{85}{b}.\u{85}\u{85}{a}");
        assert_eq!(words(voice, &text), (samples, spans.to_vec()), "{voice}");
    }
}

/// The word source sits on the `phonSWITCH`, so a number whose phonemes start with `||`
/// starts a second word after it.
#[test]
fn a_switched_number_starts_a_word_at_the_switch_and_after_it() {
    assert_eq!(words("grc", "13"), (19_854, vec![(1, 2), (2, 2)]));
}

/// `MakePhonemeList` moves the `sourceix` of a phoneme the voice replaces by `NULL` to the next.
#[test]
fn a_dropped_h_keeps_the_start_of_its_word() {
    assert_eq!(
        words("en-gb-x-gbcwmd", "@home"),
        (18_855, vec![(1, 1), (2, 4)])
    );
}

/// The Slovak name of `」` has no phonemes, and C still counts it as a word.
#[test]
fn an_announced_mark_with_no_phonemes_keeps_the_final_pause() {
    let mut engine = EspeakNg::builder()
        .voice("sk")
        .data_dir(data())
        .build()
        .expect("engine");
    engine.set_punctuation_list(Some(Vec::new()));
    assert_eq!(engine.synth("」").expect("synth").0.len(), 6_637);
}

/// `LookupCharName` reads the list entry `%` before it applies the rules to any name.
#[test]
fn an_announced_mark_takes_its_list_entry_before_the_rules() {
    let mut engine = EspeakNg::builder()
        .voice("vi")
        .data_dir(data())
        .build()
        .expect("engine");
    engine.set_punctuation_list(Some(vec!['%']));
    assert_eq!(engine.synth("%").expect("synth").0.len(), 16_524);
}

/// A `Y` command makes each piece of text its own tokenizer run.
#[test]
fn a_no_break_space_after_a_say_as_command_does_not_open_the_clause() {
    let engine = EspeakNg::builder()
        .voice("ru")
        .data_dir(data())
        .build()
        .expect("engine");
    let samples = engine.synth("3\u{1}1Y\u{a0}〔").expect("synth").0.len();
    assert_eq!(samples, 12_607);
}

/// The announced name is switched phoneme input, and `MakePhonemeList` turns its `l` before `d`
/// dark as it does in any word.
#[test]
fn an_announced_english_name_takes_the_dark_l() {
    let mut engine = EspeakNg::builder()
        .voice("is")
        .data_dir(data())
        .build()
        .expect("engine");
    engine.set_punctuation_list(Some(vec!['~']));
    assert_eq!(engine.synth("~").expect("synth").0.len(), 16_065);
}

/// The brackets own the pauses in front of `OK`, so its word starts at its own `_!`.
#[test]
fn a_word_behind_brackets_starts_at_its_own_pause() {
    let engine = EspeakNg::builder()
        .voice("nl")
        .data_dir(data())
        .build()
        .expect("engine");
    let (_, _, events) = engine.synth_with_events("()OK").expect("synth");
    let words: Vec<(u32, u64)> = events
        .iter()
        .filter(|event| matches!(event.kind, EventKind::Word(_)))
        .map(|event| (event.text_position, event.sample))
        .collect();
    assert_eq!(words, [(3, 2_424)]);
}

#[test]
fn successive_calls_have_cs_lengths() {
    let used = engine();
    let lengths =
        ["slow", "slow", "fast", "slow"].map(|text| used.synth(text).expect("synth").0.len());
    assert_eq!(lengths, [14_988, 14_986, 15_413, 14_992]);
}

#[test]
fn long_text_without_punctuation_is_complete() {
    let translator = Translator::new("en", Some(data())).expect("translator");
    let lines = translator
        .text_to_ipa_clauses(&"word ".repeat(20_000))
        .expect("ipa");
    assert_eq!(lines.lines().count(), 137);
    assert_eq!(lines.split_whitespace().count(), 20_000);
}

#[test]
fn raw_codes_keep_the_clause_boundaries() {
    let translator = Translator::new("en", Some(data())).expect("translator");
    let marks = |text| -> Vec<char> {
        translator
            .translate_to_codes(text)
            .expect("codes")
            .iter()
            .filter(|c| c.code == 0 && c.is_boundary)
            .filter_map(|c| c.clause_char)
            .collect()
    };
    assert_eq!(marks("Hello? World, now"), ['?', ',']);
    assert_eq!(marks("Yes; no!"), [';', '!']);
    assert_eq!(marks("one\n\ntwo"), ['.']);
}

#[test]
fn raw_codes_close_a_clause_with_the_written_mark_alone() {
    let translator = Translator::new("en", Some(data())).expect("translator");
    let boundaries = |text| -> Vec<Option<char>> {
        let codes = translator.translate_to_codes(text).expect("codes");
        codes
            .iter()
            .filter(|c| c.is_boundary)
            .map(|c| c.clause_char)
            .collect()
    };
    assert_eq!(boundaries("ab."), [Some('.')]);
    assert_eq!(boundaries("a\u{3002}"), [Some('\u{3002}')]);
    assert_eq!(boundaries("a\u{ff0c}"), [Some('\u{ff0c}')]);
    assert_eq!(boundaries("a\u{3002} b"), [Some('\u{3002}')]);
}

#[test]
fn a_word_the_port_generates_has_no_span_in_the_text() {
    let translator = Translator::new("en", None).expect("translator");
    let words = translator.text_to_ipa_words("3-4 dash").expect("words");
    let spans: Vec<(&str, usize, usize)> = words
        .iter()
        .map(|w| (w.word.as_str(), w.offset, w.length))
        .collect();
    assert_eq!(
        spans,
        [("3", 0, 1), ("dash", 1, 0), ("4", 2, 1), ("dash", 4, 4)]
    );
}

/// The tonic C `CalcPitches` adds moves no phoneme into the next word's event.
#[test]
fn a_promoted_tonic_keeps_each_word_event_at_its_sample() {
    let mut engine = engine();
    engine.set_phoneme_input(true);
    let (_, _, events) = engine
        .synth_with_events("[[_^_de a]] [[s]]")
        .expect("synth");
    let words: Vec<(u32, u64)> = events
        .iter()
        .filter(|event| matches!(event.kind, EventKind::Word(_)))
        .map(|event| (event.text_position, event.sample))
        .collect();
    assert_eq!(
        words.iter().map(|w| w.1).collect::<Vec<_>>(),
        [0, 154, 2_192]
    );
    assert_eq!(words.last(), Some(&(15, 2_192)));
}

#[test]
fn a_word_the_port_generates_does_not_claim_a_later_word() {
    assert_eq!(words("en", "8x10 by").1, [(1, 1), (2, 1), (3, 2), (6, 2)]);
    assert_eq!(words("en", "3-4 dash").1, [(1, 1), (2, 1), (3, 1), (5, 4)]);
}

#[test]
fn numbers_with_an_x_a_caret_or_an_s_read_as_c_reads_them() {
    assert_eq!(
        words("en", "2^10 to go"),
        (26_950, vec![(1, 1), (3, 2), (6, 2), (9, 2)])
    );
    assert_eq!(
        words("en", "1980s and nineteen"),
        (52_446, vec![(1, 4), (2, 4), (5, 1), (7, 3), (11, 8)])
    );
    assert_eq!(
        words("en", "8x10 by"),
        (29_617, vec![(1, 1), (2, 1), (3, 2), (6, 2)])
    );
    assert_eq!(
        words("en", "80s go"),
        (21_534, vec![(1, 2), (3, 1), (5, 2)])
    );
}

#[test]
fn a_switched_word_behind_a_command_keeps_its_tonic() {
    let input = "\u{1}3FMr";
    assert_eq!(mnemonics_in("am", input), "_!(en)m'Ist3(am)\n");
    let pcm = wav::wav_samples(&["-v", "am"], &["--", input]);
    assert_eq!(
        (pcm.len(), fnv::fnv1a(&pcm)),
        (31_866, 0x8903_4df8_1b1b_3a8f)
    );
}

#[test]
fn long_clauses_keep_their_events() {
    let (pcm, _, events) = engine()
        .synth_with_events(&"word ".repeat(200))
        .expect("synth");
    assert_eq!(pcm.len(), 1_225_603);
    assert_eq!(
        transcript::transcript(&events, pcm.len()),
        0x4a6f_c166_6d44_40fe
    );
}

#[test]
fn a_curly_apostrophe_word_keeps_its_own_span() {
    let translator = Translator::new("en", Some(data())).expect("translator");
    let words = translator
        .text_to_ipa_words("don\u{2019}t don't")
        .expect("words");
    let spans: Vec<(usize, usize)> = words.iter().map(|w| (w.offset, w.length)).collect();
    assert_eq!(spans, [(0, 7), (8, 5)]);
}
