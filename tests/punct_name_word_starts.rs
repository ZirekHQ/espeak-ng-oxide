// Issue #245: punctuation names from `AnnouncePunctuation` and `LookupCharName` have no
// `sourceix`, so `MakePhonemeList`, `isWordEnd`, `nextPhW` and `TranslateWord2` start no word
// at them. Expected values come from C at f0fb11a8: `-x`, `--ipa`, and `-w` PCM bytes and hash.

mod repo_data;

#[path = "common/mask_rows.rs"]
mod mask_rows;

use mask_rows::c_fields::{differing_fields, Expected};
use mask_rows::{assert_rows, Row, IPA, WAV, X};

/// (voice, input, `-x`, `--ipa`, PCM bytes and hash)
type PunctRow = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    (usize, u64),
);

const PUNCT: &[PunctRow] = &[
    (
        "cmn",
        "-|",
        "(en)_| h,aI55f@55n_| (cmn)_|_|",
        "(en) hˌaɪ5fə5n (cmn)",
        (32252, 0xb0f10b0f20a05b4e),
    ),
    (
        "sw",
        "(+",
        "(en) l'Eftpa#r,En (sw)_:",
        "(en) lˈɛftpɐɹˌɛn (sw)",
        (44782, 0xb6908c77a748c982),
    ),
    (
        "cmn",
        "(+",
        "(en)_| l'E55ftpa#55r,E55n_| (cmn)_:_|",
        "(en) lˈɛ5ftpɐɐɹˌɛ5n (cmn)",
        (41738, 0x3354aca268846169),
    ),
    (
        "en",
        "_&",
        "'Vnd3sk,o@r'amp@s,and",
        "ˈʌndəskˌɔːɹˈampəsˌand",
        (62802, 0xaf1a7b202b20ae76),
    ),
    (
        "es",
        "$#",
        "d'ola**,almoaD'iJ^a",
        "dˈolaɾˌalmoaðˈiʝa",
        (55070, 0xa7bb9be82db733fe),
    ),
    (
        "sw",
        "-$",
        "(en) h,aIf@n (sw)d'ola",
        "(en) hˌaɪfən (sw)dˈola",
        (48456, 0x0499d4a35a49cb22),
    ),
    (
        "sw",
        "(-$",
        "(en) l'Eftpa#r,En _: h,aIf@n (sw)d'ola",
        "(en) lˈɛftpɐɹˌɛn  hˌaɪfən (sw)dˈola",
        (76942, 0x85b902634bd128c1),
    ),
    (
        "en",
        "100%",
        "w'0nh'VndrI2dp3s'Ent",
        "wˈɒnhˈʌndɹɪdpəsˈɛnt",
        (62488, 0xd639c1c93ccea275),
    ),
    (
        "de",
        "5%",
        "f'ynfpro:ts'Ent",
        "fˈʏnfpɾoːtsˈɛnt",
        (51238, 0xba9c5407a9deb7fb),
    ),
    (
        "ru",
        "´",
        "(en)akj'u:taks,Ent(ru)",
        "(en)akjˈuːtaksˌɛnt(ru)",
        (51718, 0x8f1cc185d1c2d361),
    ),
    (
        "ru",
        "\u{1}S´",
        "(en)a#kj'u:taks,Ent(ru)",
        "(en)ɐkjˈuːtaksˌɛnt(ru)",
        (51714, 0x4296306ba81b03bf),
    ),
];

/// An announced mark, then a Greek word. Only a hyphen that touches the word joins it.
const MARK_BEFORE_A_SWITCHED_WORD: &[PunctRow] = &[
    (
        "sv",
        "a-αβ",
        "'A: (en) h,aIf@n (el)'av(sv)",
        "ˈɑː (en) hˌaɪfən (el)ˈav(sv)",
        (28596, 0xa1e6b8d77642085f),
    ),
    (
        "sv",
        "a- αβ",
        "'A: (en) h,aIf@n (el) 'av(sv)",
        "ˈɑː (en) hˌaɪfən (el) ˈav(sv)",
        (28596, 0xa1e6b8d77642085f),
    ),
    (
        "sv",
        "a_αβ",
        "'A: (en) 'Vnd3sk,o@ (el) 'av(sv)",
        "ˈɑː (en) ˈʌndəskˌɔː (el) ˈav(sv)",
        (32214, 0x2531912af0cff038),
    ),
    (
        "sv",
        "中-αβ",
        "_:(en)tS'aIni:z(sv)b'u:kstavE-n (en) h,aIf@n (el)'av(sv)",
        "(en)tʃˈaɪniːz(sv)bˈuːkstavən (en) hˌaɪfən (el)ˈav(sv)",
        (55600, 0xf2e02415b0cb7306),
    ),
    (
        "ru",
        "ε-αβ2",
        "(el)'epsil,on (en) h,aIf@n (el)'av(ru) dv'A",
        "(el)ˈepsilˌon (en) hˌaɪfən (el)ˈav(ru) dvˈɑ",
        (74030, 0x722d2a97541135ff),
    ),
];

/// The name joins the word before it, across the language switch. Its audio is not checked: the
/// port gives the name a longer sound than C after a word.
#[test]
fn a_name_in_another_language_joins_the_stress_of_the_word_before_it() {
    if repo_data::load(|dir| std::fs::metadata(dir.join("en_dict"))).is_none() {
        return;
    }
    let want = Expected {
        x: Some("a#(en)a#kj'u:taks,Ent(ru)"),
        ipa: Some("a(en)ɐkjˈuːtaksˌɛnt(ru)"),
        wav: None,
        events: None,
    };
    let differs = differing(&["--punct"], "ru", "а ´", &want);
    assert!(differs.is_empty(), "differs from C: {differs:?}");
}

const ROWS: &[Row] = &[(
    "el",
    "[[_^_en a _^_el]] மி",
    "(en) a (ta) m'i(el)",
    "(en) a (ta) mˈi(el)",
    28210,
    0x62d528122e8563f8,
    0,
    X | IPA | WAV,
)];

/// A Japanese voice reads a Latin letter after a pause of its own. With the pause of the bracket
/// before it, two pauses part the switches, and C `MakePhonemeList` keeps both.
const BRACKET_NAMES_BEFORE_LETTERS: &[PunctRow] = &[
    (
        "ja",
        "„ a",
        "(en) l'oUkwoUts (ja)_: _:(en)'eI(ja)",
        "(en) lˈəʊkwəʊts (ja) (en)ˈeɪ(ja)",
        (57534, 0x5e7fd704d18a6f2a),
    ),
    (
        "ja",
        "( a",
        "(en) l'Eftpa#r,En (ja)_: _:(en)'eI(ja)",
        "(en) lˈɛftpɐɹˌɛn (ja) (en)ˈeɪ(ja)",
        (56596, 0x5da983e087163db5),
    ),
    (
        "ja",
        "(„ a",
        "(en) l'Eftpa#r,En _: l'oUkwoUts (ja)_: _:(en)'eI(ja)",
        "(en) lˈɛftpɐɹˌɛn  lˈəʊkwəʊts (ja) (en)ˈeɪ(ja)",
        (86946, 0xc646ed2fd1ea14b1),
    ),
    (
        "ja",
        "„ dog",
        "(en) l'oUkwoUts _:d'i: _:'oU _:dZ'i:(ja)",
        "(en) lˈəʊkwəʊts dˈiː ˈəʊ dʒˈiː(ja)",
        (75342, 0xc7cb6b4534b5ecc5),
    ),
    (
        "ru",
        "dog „ a",
        "(en)d'0g l'oUkwoUts _: 'eI(ru)",
        "(en)dˈɒɡ lˈəʊkwəʊts  ˈeɪ(ru)",
        (62984, 0xad06dd19bc83c67f),
    ),
];

fn differing(args: &[&str], voice: &str, input: &str, want: &Expected<'_>) -> Vec<String> {
    let args = [&["-v", voice][..], args].concat();
    differing_fields(&args, voice, input, want)
        .into_iter()
        .map(|field| format!("{voice} {field} {input:?}"))
        .collect()
}

/// Punctuation names glue into one word where C gives them no `sourceix`, and a word starts
/// at a `_^_` switch word or at a word with its own source.
#[test]
fn punct_names_start_words_where_c_does() {
    assert_punct_rows(PUNCT);
}

#[test]
fn a_hyphen_joins_the_switched_word_it_touches() {
    assert_punct_rows(MARK_BEFORE_A_SWITCHED_WORD);
}

#[test]
fn a_bracket_pause_before_a_paused_letter_keeps_both_switches() {
    assert_punct_rows(BRACKET_NAMES_BEFORE_LETTERS);
}

fn assert_punct_rows(rows: &[PunctRow]) {
    if repo_data::load(|dir| std::fs::metadata(dir.join("en_dict"))).is_none() {
        return;
    }
    let differs: Vec<String> = rows
        .iter()
        .flat_map(|&(voice, input, x, ipa, wav)| {
            let want = Expected {
                x: Some(x),
                ipa: Some(ipa),
                wav: Some(wav),
                events: None,
            };
            differing(&["--punct"], voice, input, &want)
        })
        .collect();
    assert!(differs.is_empty(), "differs from C: {differs:?}");
}

/// A bracket's pause follows an announced name, so the retargeted switch adds no word start.
#[test]
fn a_pre_pause_after_an_announced_name_adds_no_second_word_start() {
    if repo_data::load(|dir| std::fs::metadata(dir.join("en_dict"))).is_none() {
        return;
    }
    let want = Expected {
        x: Some("(en) r'aItbrakI2t _: (ar)s'all(si)"),
        ipa: Some("(en) ɹˈaɪtbɹakɪt  (ar)sˈall(si)"),
        wav: Some((58348, 0x564b39305b1b9731)),
        events: None,
    };
    let differs = differing(&["--punct"], "si", "]\u{633}\u{644}", &want);
    assert!(differs.is_empty(), "differs from C: {differs:?}");
}

/// A Greek voice announces `:` as English `colon`, then reads `மி` in Tamil. The `_^_` switch
/// closing the English name is retargeted to Tamil and keeps its word start.
#[test]
fn retargeted_switch_word_keeps_its_word_start() {
    if repo_data::load(|dir| std::fs::metadata(dir.join("en_dict"))).is_none() {
        return;
    }
    let want = Expected {
        x: Some("(en) k'oUl@n (ta) m'i(el)"),
        ipa: Some("(en) kˈəʊlən (ta) mˈi(el)"),
        wav: Some((42108, 0xc61205ed6af4d8be)),
        events: None,
    };
    let differs = differing(&["--punct=;:"], "el", ":மி", &want);
    assert!(differs.is_empty(), "differs from C: {differs:?}");
    assert_rows(ROWS, |row| row.7);
}
