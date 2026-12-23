// C `TranslateClause` ends the word before a hyphen that stands between a mark and a letter, and
// reads the hyphen as one that joins two words. Values from C at f0fb11a8.

#[path = "common/reader_rows.rs"]
mod reader_rows;
#[path = "common/reader_rows_default.rs"]
mod reader_rows_default;

use reader_rows::Row;
use reader_rows_default::assert_reader_rows;

/// Voice, input, then C's `-x` output, PCM byte count and FNV-1a 64 hash.
type Case = (&'static str, &'static str, &'static str, (usize, u64));

#[rustfmt::skip]
const CASES: &[Case] = &[
    ("en", "b +-a", "b'i: pl'Vs'eI\n", (42802, 0x85f5_8765_398b_a278)),
    ("en", "b \u{1}S(-a", "b'i: _|_:_:'eI\n", (37194, 0x676d_21e2_814b_29c5)),
    ("en", "b \u{1}S「-a", "b'i: _|'eI\n", (30800, 0x6b42_71aa_d294_fbde)),
    ("de", "b +-a", "b'e: pl'Us'A:\n", (44344, 0x6285_2a5a_492b_b343)),
];

#[test]
fn a_hyphen_between_a_mark_and_a_letter_joins_their_words() {
    let rows: Vec<Row> = CASES
        .iter()
        .map(|&(voice, input, x, wav)| Row {
            voice,
            input,
            x: Some(x),
            wav: Some(wav),
            ..Row::default()
        })
        .collect();
    assert_reader_rows(&rows);
}
