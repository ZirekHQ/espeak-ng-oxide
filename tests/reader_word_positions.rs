// Word events on the clause reader path, compared with C `TranslateClause` and `TranslateWord2`.

use std::path::Path;

use espeak_ng::translate::start::StartAt;
use espeak_ng::{EspeakNg, EventKind};

/// The position and length of every word event.
fn words(voice: &str, punct: Option<&str>, input: &str) -> Vec<(u32, u32)> {
    let data = Path::new("espeak-ng-data");
    let mut engine = EspeakNg::builder()
        .voice(voice)
        .data_dir(data)
        .build()
        .expect("engine");
    engine.set_punctuation_list(punct.map(|list| list.chars().collect()));
    let synthesis = engine
        .synth_clauses_from(input, &StartAt::Character(0), None)
        .expect("synth");
    synthesis
        .events
        .iter()
        .filter(|ev| matches!(ev.kind, EventKind::Word(_)))
        .map(|ev| (ev.text_position, ev.length))
        .collect()
}

/// C `SubstituteChar` rewrites `дом` as `dom` before the clause is cut.
#[test]
fn a_replaced_letter_is_cut_by_the_alphabet_it_becomes() {
    assert_eq!(words("hr", None, "домनमस्ते"), [(1, 3), (4, 6)]);
    assert_eq!(words("hr", None, "ДОМनमस्ते"), [(1, 3), (4, 6)]);
}

/// C `IsSpace` counts U+0085 as a space, so it ends a word.
#[test]
fn a_next_line_character_ends_a_word() {
    assert_eq!(words("el", None, "*\u{85}~؛"), [(1, 1), (3, 2), (3, 2), (4, 2)]);
    assert_eq!(words("ur", None, "~：』\u{85};z"), [(1, 3), (5, 1), (6, 1)]);
}

#[test]
fn every_spelled_letter_reports_the_whole_word() {
    assert_eq!(words("en", None, "你好"), [(1, 2); 2]);
    assert_eq!(words("en", None, "(你好)"), [(2, 2); 2]);
    assert_eq!(words("en", None, "(你好吗)"), [(2, 3); 3]);
    assert_eq!(words("de", None, "你好吗"), [(1, 3); 3]);
}

#[test]
fn spelled_letters_before_a_closing_mark_report_the_whole_word() {
    assert_eq!(words("de", Some("?!"), "你好}"), [(1, 2); 2]);
}

/// The first event is the announced mark, which C gives the length of the word after it.
#[test]
fn spelled_letters_after_an_announced_mark_report_the_whole_word() {
    let events = words("en", Some("?!"), "?สวัสดี");
    assert_eq!(events.first().map(|&(at, _)| at), Some(2));
    assert_eq!(events.get(1..), Some(&[(2, 6); 6][..]));
}
