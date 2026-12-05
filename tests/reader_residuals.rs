// Reader-path differences from C that the parity run on the plain entry points exposed.

#[path = "common/reader_rows.rs"]
mod reader_rows;

use reader_rows::{assert_reader_rows_tuned, Row};

fn rows(rows: &[(&'static str, &'static str, &'static str)]) {
    let rows: Vec<Row> =
        rows.iter().map(|&(voice, input, x)| Row { voice, input, x: Some(x), ..Row::default() }).collect();
    assert_reader_rows_tuned(&rows, |_| {}, |_| {});
}

// C blanks an embedded command before it looks for a `?` between two letters, so the
// command's own letter never makes the `?` an apostrophe.
#[test]
fn a_question_mark_behind_a_command_is_not_a_lost_apostrophe() {
    rows(&[("en", "\u{1}2T?A", "_| 'eI\n"), ("en", "x \u{1}2T?A", "'Eks _| 'eI\n")]);
}

// To C the hyphen behind a command follows a blank: it stays a silent word that carries the
// command, and before a digit it is the minus sign.
#[test]
fn a_hyphen_behind_a_command_is_a_word_of_its_own() {
    rows(&[
        ("en", "\u{1}2T-A", "_| 'eI\n"),
        ("en", "\u{1}2T -A", "_| 'eI\n"),
        ("en", "x \u{1}2T-A", "'Eks _| 'eI\n"),
        ("en", "\u{1}2T-1", "m'aIn@s w'0n\n"),
    ]);
}
