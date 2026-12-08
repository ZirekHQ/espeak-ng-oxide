// tests/dot_before_symbol.rs
//
// C keeps a `.` that follows a blank or the clause start in the word buffer with
// the symbols after it (`TranslateClause`, translate.c).  The run is then read by
// the list entry or the characters' own readings, so `.´` is silent in Hindi instead of
// falling back to the English name "dot".
//
// Expectations are from upstream espeak-ng master (f0fb11a8), `-q --ipa`.  The checks are
// skipped when the espeak-ng data is absent.

mod repo_data;

use espeak_ng::Translator;

fn ipa(lang: &str, text: &str) -> Option<String> {
    let t = repo_data::load(|dir| Translator::new(lang, Some(dir)))?;
    Some(t.text_to_ipa(text).unwrap())
}

macro_rules! check {
    ($lang:expr, $text:expr, $want:expr) => {
        if let Some(got) = ipa($lang, $text) {
            assert_eq!(got, $want, "{} {:?}", $lang, $text);
        }
    };
}

#[test]
fn a_dot_before_a_silent_symbol_is_silent() {
    check!("hi", ".´", "");
    check!("hi", ".〈", "");
    check!("hi", ".¶", "");
    check!("mr", ".〈", "");
}

#[test]
fn a_dot_before_a_named_symbol_reads_the_run() {
    check!("hi", ".$", "dˈɔlɾ");
    check!("hi", ".#", "(en)dˈɒthaʃ(hi)");
}

#[test]
fn a_dot_after_a_word_and_blank_does_not_read_dot() {
    check!("hi", "a .〈", "(en)ˈeɪ(hi)");
}

#[test]
fn english_still_names_the_dot() {
    check!("en", ".〈", "dˈɒt");
}
