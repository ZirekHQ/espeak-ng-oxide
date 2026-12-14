//! C's `MakePhonemeList` puts the `words` gap before every word after the list's leading pause,
//! including a first word that follows silent marks. Expected values come from C `espeak-ng`
//! f0fb11a8.

use espeak_ng::Translator;

#[path = "common/reader_rows.rs"]
mod reader_rows;

use reader_rows::{assert_reader_rows_tuned, Row};

fn row<'a>(voice: &'a str, input: &'a str, x: &'a str, wav: (usize, u64)) -> Row<'a> {
    Row {
        voice,
        input,
        x: Some(x),
        wav: Some(wav),
        ..Row::default()
    }
}

#[test]
fn a_clause_that_opens_with_silent_marks_gets_the_word_gap() {
    let rows = [
        row("yue", "`0", "_:_:_|l'ing4_|\n", (28896, 0xb40b47b3d0a2807e)),
        row(
            "yue",
            "0. (0)",
            "l'ing4_|\n_:_:_|l'ing4_|\n",
            (52998, 0x6ee790e8e663e91),
        ),
        row("yue", "`\u{1}0B〕", "_:_:_|\n", (18430, 0xae5123f702543b9d)),
        row(
            "yue",
            "`\u{1} 0B〕",
            "_:_:_|l'ing4_| (en)b'i:1(yue)_|\n",
            (37014, 0x578912eadeefa6e0),
        ),
        row(
            "cmn",
            "` ` 0",
            "_:_:_:_:_|l'i35N_|\n",
            (39478, 0x3357cdae9587c95),
        ),
        row(
            "yue",
            "` a",
            "_:_:_|(en)'eI1(yue)_|\n",
            (26992, 0xcd5b6d0f7f3ac296),
        ),
        row("vi", "[z", "_:_:_|z'E3t_|\n", (32670, 0x8823d8d365fd4279)),
        Row {
            voice: "mn",
            input: "` a",
            x: Some("_:_:_|(en)'eI(mn)_|\n"),
            ..Row::default()
        },
    ];
    assert_reader_rows_tuned(&rows, |_: &mut Translator| {}, |_| {});
}
