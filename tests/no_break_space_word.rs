// C's `TranslateClause` splits words at `iswspace`, which leaves out U+00A0, U+2007 and U+202F,
// so one of them is a word of its own and a quote or dash behind it keeps its pause.

#[path = "common/reader_rows.rs"]
mod reader_rows;
#[path = "common/reader_rows_default.rs"]
mod reader_rows_default;

use reader_rows::{assert_reader_rows_tuned, Row};
use reader_rows_default::assert_reader_rows;

#[rustfmt::skip]
const CASES: &[(&str, &str, &str)] = &[
    ("en", "\u{a0}'c", "_:_:s'i:\n"),
    ("en", "\u{2007}'c", "_:_:s'i:\n"),
    ("en", "\u{202f}'c", "_:_:s'i:\n"),
    ("ka", "\u{202f}'c", "_:_:(en)s'i:(ka)\n"),
    ("en", " \u{a0}'c", "_:_:s'i:\n"),
    ("en", "\u{a0}\u{2019}c", "_:_:s'i:\n"),
    ("en", "\u{a0} - c", "_:_:s'i:\n"),
    ("en", "\u{a0}-- c", "_:_:s'i:\n"),
    ("en", "\u{a0}-c", "s'i:\n"),
    ("en", "\u{a0}c", "s'i:\n"),
    ("en", "hello. \u{a0}'world", "h@l'oU\n_:_:w'3:ld\n"),
    ("en", "Hello. \u{a0}'world", "h@l'oU\n_:_:w'3:ld\n"),
    ("en", "a. \u{a0}'c", "'eI\n_:_:s'i:\n"),
    ("en", "hello, \u{a0}'world", "h@l'oU\n_:_:w'3:ld\n"),
    ("en", "a. \u{a0} - c", "'eI\n_:_:s'i:\n"),
    ("en", "\u{a0}hello. 'world", "h@l'oU\nw'3:ld\n"),
    ("en", "\u{a0}hello, 'world", "h@l'oU\nw'3:ld\n"),
    ("en", "\u{a0}(c). 'd", "_:_:s'i:\nd'i:\n"),
    ("en", "a\u{a0}", "'a#\n"),
    ("en", "a\u{a0}.b", "a# d'0t b'i:\n"),
    ("de", "1\u{a0}000", "_'aIns n'Uln'Ul n'Ul\n"),
    ("fr", "1\u{2007}000", "'W~ zerozero zer'o\n"),
    ("el", "x--5", "(en)'Eks(el)_:_: p'ente\n"),
    ("el", "\u{2063}--5", "_:_:p'ente\n"),
    ("de", "it's\u{a0}ok", "_!'i:ts_:_: _|o:k'e:\n"),
    ("de", "it's\u{2063}ok", "_!'i:ts_:_: _|o:k'e:\n"),
    ("pl", "it's\u{202f}", "'its_:_:\n"),
    ("bg", "e.g\u{a0}", "(en)f,O@rEgz'aamp@L(bg)\n"),
    ("ca", "$\u{2019}\u{a0}>", "dul'aR_:_:\n"),
    ("en", "0'\u{202f}(", "z'i@roU_:_:\n"),
    ("sk", "\u{5dd}\u{a0}\u{633}", "_:(en)h'i:bru:_:(he)m'em_: (en)'ar@bIk(sk)s'i:n\n"),
];

/// PCM byte count and FNV-1a 64 hash of what C renders.
#[rustfmt::skip]
const AUDIO: &[(&str, &str, (usize, u64))] = &[
    ("en", "\u{a0}'c", (30744, 0xcc14_65c1_87a8_e421)),
    ("ka", "\u{202f}'c", (29908, 0xed2b_4f70_5010_4690)),
    ("en", "\u{a0} - c", (30744, 0xcc14_65c1_87a8_e421)),
    ("en", "\u{1}100S\u{a0}'c", (66986, 0x6216_99af_4e3a_8bdf)),
];

#[test]
fn the_kept_pause_is_rendered_as_c_renders_it() {
    for &(voice, input, wav) in AUDIO {
        assert_reader_rows(&[Row {
            voice,
            input,
            x: None,
            ipa: None,
            wav: Some(wav),
            events: None,
        }]);
    }
}

#[test]
fn a_no_break_space_is_not_announced_as_punctuation() {
    let row = Row {
        voice: "si",
        input: "\u{202f}",
        x: Some("\n"),
        ..Row::default()
    };
    assert_reader_rows_tuned(&[row], |t| t.options.punct = Some(Vec::new()), |_| {});
}

#[test]
fn a_no_break_space_is_a_word_as_in_translate_clause() {
    for &(voice, input, x) in CASES {
        assert_reader_rows(&[Row {
            voice,
            input,
            x: Some(x),
            ipa: None,
            wav: None,
            events: None,
        }]);
    }
}
