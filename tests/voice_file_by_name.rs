// C's `LoadVoice` reads the file that `-v chr` names, `lang/iro/chr`, though that file declares
// the language `chr-US-Qaaa-x-west`; its `words 2 1` puts a pause after every word.

#[path = "common/reader_rows.rs"]
mod reader_rows;
#[path = "common/reader_rows_default.rs"]
mod reader_rows_default;

use reader_rows::Row;
use reader_rows_default::assert_reader_rows;

#[rustfmt::skip]
const CASES: &[(&str, &str, &str)] = &[
    ("chr", "a", "'0~43_\n"),
    ("chr", "a a", "'0~43_ '0~43_\n"),
    ("chr", "` a", "_:_:_'0~43_\n"),
    ("chr", "osiyo dohiju", "'o:s'i:j'o~43_ d'o:h'i:dZ'u~43_\n"),
    ("chr", "s s", "s_ s_\n"),
    ("chr", "x y z", "_:(en)'Eks(chr)_ j_ _:(en)z'Ed(chr)_\n"),
];

/// PCM byte count and FNV-1a 64 hash of what C renders.
#[rustfmt::skip]
const AUDIO: &[(&str, &str, (usize, u64))] = &[
    ("chr", "s", (19098, 0xc23b_28fb_4704_9605)),
    ("chr", "s s", (24922, 0xdeb4_ec9a_7ceb_b19d)),
    ("chr", "x y z", (47790, 0xd2a1_9785_194e_0ff8)),
];

#[test]
fn a_voice_named_by_its_file_keeps_its_word_gap() {
    for &(voice, input, x) in CASES {
        assert_reader_rows(&[Row {
            voice,
            input,
            x: Some(x),
            ..Row::default()
        }]);
    }
}

#[test]
fn a_voice_named_by_its_file_renders_its_word_gap_as_c_does() {
    for &(voice, input, wav) in AUDIO {
        assert_reader_rows(&[Row {
            voice,
            input,
            wav: Some(wav),
            ..Row::default()
        }]);
    }
}
