// tests/phoneme_span_edges.rs
//
// Inputs from issue #244 where `[[ ]]` phoneme input, an emphasis command, a `--punct` name or a
// format character met another rule in C's `TranslateClause` and `TranslateWord2`. Expected values
// are what C espeak-ng master (f0fb11a8) produces: `-q -x`, `-q --ipa` and the PCM of `-w` (byte
// count and FNV-1a 64 hash). The cached C probe has no `evflat` mode, so events are not checked.

mod repo_data;

#[path = "common/mask_rows.rs"]
mod mask_rows;

use mask_rows::c_fields::{differing_fields, Expected};
use mask_rows::{assert_rows, Row, IPA, WAV, X};

const ROWS: &[Row] = &[
    (
        "en",
        "\u{1}4F dog-[[kat]]",
        "_!d'0g- kat",
        "dˈɒɡ- kat",
        38586,
        0x7c09401c7eb81318,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "dog-[[kat]]",
        "d'0g- kat",
        "dˈɒɡ- kat",
        37050,
        0x081c55bad2bc2045,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "5-[[kat]]",
        "f'aIv- kat",
        "fˈaɪv- kat",
        40812,
        0xf37a735a35440227,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "hello-[[kat]]",
        "h@l'oU kat",
        "h\u{259}l\u{2c8}\u{259}\u{28a} kat",
        39064,
        0x042e6cf70bf6b7fd,
        0,
        X | IPA,
    ),
    (
        "en",
        "\u{1}4F Hello-[[kat]]",
        "_!h@l'oU kat",
        "h\u{259}l\u{2c8}\u{259}\u{28a} kat",
        40474,
        0xcafa8a2ae02f2881,
        0,
        X | IPA,
    ),
    (
        "en",
        "\u{1}4F ([[kat]])",
        "_|_!",
        "",
        14684,
        0x7d0bb6448828cad5,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "\u{1}50A ([[kat]]x)",
        "_| 'Eks",
        " ˈɛks",
        27780,
        0x6bbd3bda167b24c1,
        0,
        X | WAV,
    ),
    (
        "en",
        "a [[kat]]",
        "a# k'at",
        "ɐ kˈat",
        30250,
        0x18403b10bc59a7b1,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "cat.\u{fff9}dog",
        "k'at d'0g",
        "kˈat dˈɒɡ",
        39092,
        0x482786db4c4b2000,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "cat.@dog",
        "k'at d'0t_at_ d'0g",
        "k\u{2c8}at d\u{2c8}\u{252}tat d\u{2c8}\u{252}\u{261}",
        57304,
        0x41cf3bd5dbb1c5d5,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "cat.\u{20ac}dog",
        "k'at d0tj'U@roUz d'0g",
        "k\u{2c8}at d\u{252}tj\u{2c8}\u{28a}\u{259}\u{279}\u{259}\u{28a}z d\u{2c8}\u{252}\u{261}",
        61890,
        0x0619d00deb7e0974,
        0,
        X | IPA | WAV,
    ),
    (
        "de",
        "a.\u{2192}",
        "_!'A:",
        "\u{2c8}\u{251}\u{2d0}",
        26302,
        0x6ab3ac31ef5d176b,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "cat\u{200c}dog",
        "k'atd0g",
        "k\u{2c8}atd\u{252}\u{261}",
        36684,
        0xcdff412908ecd279,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "cat\u{ad}dog",
        "k'atd0g",
        "k\u{2c8}atd\u{252}\u{261}",
        36684,
        0xcdff412908ecd279,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "cat.\u{200c}dog",
        "k'at d'0t d'0g",
        "k\u{2c8}at d\u{2c8}\u{252}t d\u{2c8}\u{252}\u{261}",
        49114,
        0xc03bf368d36c1eed,
        0,
        X | IPA | WAV,
    ),
    (
        "cy",
        "\u{1}3F[[_^_en kat _^_cy]] a",
        "(en) kat (cy)_! 'a",
        "(en) kat (cy) ˈa",
        34794,
        0x5f7aefcc359df6ba,
        0,
        X | IPA | WAV,
    ),
    (
        "fa",
        "\u{200d}~",
        "(en)t'Ild@(fa)",
        "(en)tˈɪldə(fa)",
        32572,
        0xa5d87838a728d38d,
        0,
        X | IPA | WAV,
    ),
    (
        "fa",
        "cat\u{200d}\u{200d}dog",
        "(en)k'at(fa) t'aq1simbaRt'aq1simb,aR (en)d'0g(fa)",
        "(en)kˈat(fa) tˈaq1simbartˈaq1simbˌar (en)dˈɒɡ(fa)",
        96632,
        0xa7f913b511c0bda7,
        0,
        X | IPA,
    ),
    (
        "fa",
        "cat.\u{200d}dog",
        "(en)k'at(fa) n,oq1te:t'aq1simb,aR (en)d'0g(fa)",
        "(en)kˈat(fa) nˌoq1teːtˈaq1simbˌar (en)dˈɒɡ(fa)",
        84162,
        0xae82b7164d80d7f1,
        0,
        X | IPA,
    ),
];

#[test]
fn phoneme_span_edges_match_c() {
    assert_rows(ROWS, |row| row.7);
}

/// `--punct` names `$` after the article `a`, which C reads as a word (`a#`), and Welsh names the
/// brackets and `$` in English through `LookupCharName`.
#[test]
fn punct_names_after_article_and_in_switched_language_match_c() {
    if repo_data::load(|dir| std::fs::metadata(dir.join("en_dict"))).is_none() {
        return;
    }
    let cases = [
        (
            "en",
            "a$",
            Expected {
                x: Some("a#d'0l3"),
                ipa: Some("ɐdˈɒlə"),
                wav: Some((30312, 0xb463c5808e025a6d)),
                events: None,
            },
        ),
        (
            "cy",
            "(\u{1}3F$)",
            Expected {
                x: Some("(en) l'Eftpa#r,En _: d'0l3 r'aItpa#r,En (cy)_!"),
                ipa: Some("(en) lˈɛftpɐɹˌɛn  dˈɒlə ɹˈaɪtpɐɹˌɛn (cy)"),
                wav: Some((76762, 0x4edbf766082569fc)),
                events: None,
            },
        ),
    ];
    let differing: Vec<String> = cases
        .iter()
        .flat_map(|(voice, input, want)| {
            differing_fields(&["-v", voice, "--punct"], voice, input, want)
                .into_iter()
                .map(move |field| format!("{voice} {field} {input:?}"))
        })
        .collect();
    assert!(differing.is_empty(), "differs from C: {differing:?}");
}
