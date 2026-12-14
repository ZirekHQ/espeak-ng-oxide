//! Word events of letters spelled from one word of plain text, compared with C `TranslateClause`.

use std::path::Path;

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
    let (_, _, events) = engine.synth_with_events(input).expect("synth");
    events
        .iter()
        .filter(|ev| matches!(ev.kind, EventKind::Word(_)))
        .map(|ev| (ev.text_position, ev.length))
        .collect()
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
    // An empty list announces every mark.
    assert_eq!(
        words("am", Some(""), "привет%）").get(..6),
        Some(&[(1, 6); 6][..])
    );
}

/// The first event is the announced mark, which C gives the length of the word after it.
#[test]
fn spelled_letters_after_an_announced_mark_report_the_whole_word() {
    let events = words("en", Some("?!"), "?สวัสดี");
    assert_eq!(events.first().map(|&(at, _)| at), Some(2));
    assert_eq!(events.get(1..), Some(&[(2, 6); 6][..]));
}
