// tests/marked_word_events.rs
//
// Word events around a typed `-` or `:` that C keeps on the word before it, with SSML on. The
// values come from `espeak_Synth` of the reference C library f0fb11a8 with `espeakENDPAUSE`.

mod repo_data;

use espeak_ng::{EspeakNg, EventKind, Parameter};

/// Text position, length and sample of a word event.
type Word = (u32, u32, usize);

/// Voice, input, C's word events and C's sample count.
const ROWS: &[(&str, &str, &[Word], usize)] = &[
    (
        "de",
        "cat-[[]] <emphasis>x</emphasis>",
        &[(1, 3, 0), (20, 1, 6119)],
        20309,
    ),
    (
        "fr",
        "la-[[]] <emphasis>x</emphasis>",
        &[(1, 2, 0), (19, 1, 3089)],
        17193,
    ),
    (
        "ja",
        "100-[[]] <emphasis>x</emphasis>",
        &[(1, 3, 0), (20, 1, 15219)],
        30516,
    ),
    (
        "ru",
        r#"cat [[-]] <say-as interpret-as="characters">ab</say-as>"#,
        &[(1, 3, 0), (45, 2, 13239)],
        32906,
    ),
    (
        "en",
        r#"[[_^_fr]] [[-]] <say-as interpret-as="characters">ab</say-as>"#,
        &[(3, 5, 0), (51, 2, 6833)],
        20901,
    ),
    (
        "en",
        r#"[[_^_de]] <say-as interpret-as="characters">ab</say-as>"#,
        &[(3, 5, 0), (45, 2, 2732)],
        19219,
    ),
    (
        "uk",
        "100-[[-]] <emphasis>x</emphasis>",
        &[(1, 3, 0), (21, 1, 6668)],
        25421,
    ),
    (
        "ru",
        "cat [[-]]-[[||-]] <emphasis>x</emphasis>",
        &[(1, 3, 0), (29, 1, 11366)],
        25559,
    ),
    ("de", "cat-[[]] (x)", &[(1, 3, 0), (11, 1, 8965)], 22753),
    ("ru", "ю [[-]] (x)", &[(1, 1, 0), (10, 1, 5381)], 19424),
    ("en", "a [[-]] (x)", &[(1, 1, 0), (10, 1, 5381)], 19123),
    ("en", "[['a]]-[[]] (x)", &[(4, 1, 0), (14, 1, 4696)], 18434),
    (
        "en",
        "[[t,--]]-[[]] (x)",
        &[(3, 4, 0), (16, 1, 3422)],
        17158,
    ),
    (
        "en",
        "[[t,-]] [[,-]] [[-]] (x)",
        &[(3, 3, 0), (23, 1, 3422)],
        17158,
    ),
    (
        "en",
        "x [[_:]] [[,-]] (x)",
        &[(1, 1, 0), (5, 2, 6014), (18, 1, 12693)],
        26441,
    ),
    ("de", "[[t,-]]-[[]] (x)", &[(3, 3, 0), (15, 1, 3422)], 17208),
    (
        "el",
        r#"[[t,-]]-[[]] <prosody rate="fast">(x)</prosody>"#,
        &[(3, 3, 0), (36, 0, 450), (36, 1, 2036)],
        14563,
    ),
    (
        "fr",
        "cat-[[,a]] dog",
        &[(1, 3, 0), (4, 1, 3367), (12, 3, 5223)],
        19077,
    ),
    (
        "he",
        "la-[[_]] [[-]] [[_:a]]",
        &[(1, 2, 0), (3, 1, 9654), (18, 3, 13909)],
        24665,
    ),
    (
        "en",
        "cat-[[,a]] [[,-]] [[-]] dog",
        &[(1, 3, 0), (4, 1, 5082), (25, 3, 6746)],
        20667,
    ),
    ("fr", "cat - [[_^_fr]] x", &[(1, 3, 0), (5, 1, 6517)], 20229),
    ("de", "[[_^_de]] x", &[(3, 5, 0)], 13786),
    (
        "en",
        "[[a _^_fr]] the cat",
        &[(3, 1, 0), (5, 5, 2272), (13, 3, 2426), (17, 3, 6339)],
        20040,
    ),
    (
        "en",
        "[[_: _^_fr]] (x",
        &[(3, 2, 0), (6, 5, 1212), (15, 1, 3790)],
        17176,
    ),
    (
        "en",
        "[[_^_fr a _^_de]] (x",
        &[(3, 5, 0), (9, 1, 154), (11, 5, 2653), (20, 1, 5231)],
        19692,
    ),
    (
        "en",
        r#"x[[-]] <prosody rate="fast">(x)</prosody>"#,
        &[(1, 1, 0), (30, 0, 6014), (30, 1, 7600)],
        19914,
    ),
    ("en", "x-[[:_:]]", &[(1, 1, 0), (2, 1, 8335)], 16184),
    ("it", "x-[[_:]]", &[(1, 1, 0), (2, 1, 6716)], 14565),
    (
        "en",
        "x [[- _:]] (x)",
        &[(1, 1, 0), (7, 2, 6014), (13, 1, 9650)],
        23398,
    ),
    (
        "en",
        r#"[[: _^_fr -]]-"x""#,
        &[(5, 5, 0), (16, 1, 6679)],
        20065,
    ),
    (
        "en",
        "([[a]]hello cat [[]]",
        &[(7, 5, 0), (13, 3, 6391)],
        20219,
    ),
    (
        "en",
        "the cat ([[a]]hello) and [[]] dog",
        &[
            (1, 3, 0),
            (5, 3, 3068),
            (15, 5, 9131),
            (22, 3, 19344),
            (31, 3, 23551),
        ],
        36821,
    ),
    (
        "fr",
        r#"[[_:]] <sub alias="monde Health">WHO</sub>"#,
        &[(3, 2, 0)],
        21010,
    ),
];

fn words_and_samples(voice: &str, gap: i32, input: &str) -> Option<(Vec<Word>, usize)> {
    let mut engine = repo_data::load(|dir| EspeakNg::builder().voice(voice).data_dir(dir).build())?;
    engine.set_parameter(Parameter::WordGap, gap);
    engine.set_markup(true);
    engine.set_phoneme_input(true);
    let (pcm, _rate, events) = engine.synth_with_events(input).expect("synth");
    let words = events
        .iter()
        .filter(|e| matches!(e.kind, EventKind::Word(_)))
        .map(|e| (e.text_position, e.length, e.sample as usize))
        .collect();
    Some((words, pcm.len()))
}

#[test]
fn words_around_a_moved_mark_report_events_like_c() {
    let mut differing = Vec::new();
    for &(voice, input, words, samples) in ROWS {
        let Some(got) = words_and_samples(voice, 0, input) else {
            return;
        };
        if got != (words.to_vec(), samples) {
            differing.push(format!("{voice} {input:?}: {got:?}"));
        }
    }
    assert!(differing.is_empty(), "differs from C: {differing:#?}");
}

#[test]
fn an_alias_behind_a_typed_pause_reports_no_word_like_c() {
    let input = r#"[[_:]] <sub alias="World Health">WHO</sub>"#;
    if let Some(got) = words_and_samples("fr", 5, input) {
        assert_eq!(got, (vec![(3, 2, 0)], 23098));
    }
}
