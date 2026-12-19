// tests/hu_teen_before_scale.rs
//
// Hungarian 11-19 are `_1X` plus a unit.  Before "ezer", "millió" or "száz" the unit takes its
// `_<n>a` form (`_2a` = "két"), as in C `LookupNum2` (numbers.c, `_%da`); a bare 12 keeps `_2`.
// Expected values are what C espeak-ng master (f0fb11a8) produces: `-q -x`, `-q --ipa` and the
// PCM of `-w` (byte count and FNV-1a 64 hash).

mod repo_data;

#[path = "common/ssml_rows.rs"]
mod ssml_rows;

use ssml_rows::{assert_rows, Row};

const ROWS: &[Row] = &[
    (
        "hu",
        "12000",
        false,
        "t'izEnke:t EzER2",
        "tˈizɛnkeːt ɛzɛr",
        53518,
        0x4497c1165f4a05fb,
        0x0,
        false,
    ),
    (
        "hu",
        "12001",
        false,
        "t'izEnke:t EzER2_! _! 'EJ",
        "tˈizɛnkeːt ɛzɛr  ˈɛɟ",
        62870,
        0xccc98a745c41314a,
        0x0,
        false,
    ),
    (
        "hu",
        "112000",
        false,
        "s'a:z tizEnke:t EzER2",
        "sˈaːz tizɛnkeːt ɛzɛr",
        67716,
        0x11f28bdb4956c284,
        0x0,
        false,
    ),
    (
        "hu",
        "12000000",
        false,
        "t'izEnke:t milli;o:",
        "tˈizɛnkeːt millioː",
        59560,
        0x4e131cdd09825a93,
        0x0,
        false,
    ),
    (
        "hu",
        "12100",
        false,
        "t'izEnke:t EzER2_! s'a:z",
        "tˈizɛnkeːt ɛzɛr sˈaːz",
        68498,
        0xaeb76cd532da0730,
        0x0,
        false,
    ),
    (
        "hu",
        "12 345. b",
        false,
        "t'izEnke:t EzER2_! h'a:R2omsa:z nEJvEnYtYdik b'e:",
        "tˈizɛnkeːt ɛzɛr hˈaːromsaːz nɛɟvɛnøtødik bˈeː",
        127646,
        0x5c49a51312216ea2,
        0x0,
        false,
    ),
    (
        "hu",
        "12",
        false,
        "t'izEnkEt:Y:",
        "tˈizɛnkɛtːøː",
        49024,
        0xa7fdb99b149b410e,
        0x0,
        false,
    ),
];

#[test]
fn teen_before_scale_word_matches_c() {
    assert_rows(ROWS, |_, _, _| false);
}
