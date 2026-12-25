// tests/symbol_reading.rs
//
// Reading technical symbols by name (# $ % & * + / = @ ~).
//
// eSpeak NG speaks these symbols as words by default (without `--punct`),
// while ordinary punctuation (. , ; : ! ? ' " ( ) …) is silent.  The exact
// IPA values below were confirmed byte-identical to the C oracle
// (`espeak-ng -q --ipa -v en "x <sym> y"`), except `@` which inherits a
// pre-existing final-/t/ rendering quirk in the word "at".

mod repo_data;

#[path = "common/mask_rows.rs"]
mod mask_rows;

use espeak_ng::Translator;
use mask_rows::{assert_rows, Row, IPA, WAV, X};

fn tr(lang: &str) -> Option<Translator> {
    repo_data::load(|dir| Translator::new(lang, Some(dir)))
}

fn en() -> Option<Translator> {
    tr("en")
}

#[test]
fn technical_symbols_are_spoken_by_name() {
    let Some(t) = en() else {
        return;
    };
    let cases = [
        ("x # y", "ˈɛks hˈaʃ wˈaɪ"),
        ("x $ y", "ˈɛks dˈɒlə wˈaɪ"),
        ("x % y", "ˈɛks pəsˈɛnt wˈaɪ"),
        ("x & y", "ˈɛks and wˈaɪ"),
        ("x * y", "ˈɛks ˈastəɹˌɪsk wˈaɪ"),
        ("x + y", "ˈɛks plˈʌs wˈaɪ"),
        ("x / y", "ˈɛks slˈaʃ wˈaɪ"),
        ("x = y", "ˈɛks ˈiːkwəlz wˈaɪ"),
        ("x ~ y", "ˈɛks tˈɪldə wˈaɪ"),
    ];
    for (input, want) in cases {
        assert_eq!(t.text_to_ipa(input).unwrap(), want, "input {input:?}");
    }
}

#[test]
fn math_and_degree_symbols_are_spoken() {
    let Some(t) = en() else {
        return;
    };
    // Previously these Unicode symbols were dropped entirely.
    let times = t.text_to_ipa("2×3").unwrap();
    assert!(times.contains("tˈaɪmz"), "× → times: {times}");
    let div = t.text_to_ipa("10÷2").unwrap();
    assert!(
        div.contains("dɪvˈaɪdɪd") && div.contains("baɪ"),
        "÷ → divided by: {div}"
    );
    let deg = t.text_to_ipa("50°").unwrap();
    assert!(deg.contains("dɪɡɹˈiːz"), "° → degrees: {deg}");
    // U+2212 MINUS SIGN → "minus" (a negative amount reads correctly).
    let minus = t.text_to_ipa("−5").unwrap();
    assert!(minus.contains("mˈaɪnəs"), "− → minus: {minus}");
    let sect = t.text_to_ipa("§5").unwrap();
    assert!(sect.contains("sˈɛkʃən"), "§ → section: {sect}");
    // Math relation/operator symbols (previously dropped).
    assert!(
        t.text_to_ipa("∞").unwrap().contains("ɪnfˈɪnɪti"),
        "∞ → infinity"
    );
    assert!(
        t.text_to_ipa("√4").unwrap().contains("skwˈeə ɹˈuːt"),
        "√ → square root"
    );
    assert!(
        t.text_to_ipa("3≠4").unwrap().contains("nˌɒt ˈiːkwəl"),
        "≠ → not equal to"
    );
    // "or" links into the following vowel with the English linking r
    // (`IfNextVowelAppend(r-)` in the phoneme's own program), as upstream does.
    assert!(
        t.text_to_ipa("x≤5").unwrap().contains("ɔːɹ ˈiːkwəl"),
        "≤ → less than or equal"
    );
    // The one-character temperature signs name nothing in espeak-ng master
    // (f0fb11a8): only the number is spoken.
    assert_eq!(t.text_to_ipa("20℃").unwrap(), "twˈɛnti");
    assert_eq!(t.text_to_ipa("72℉").unwrap(), "sˈɛvənti tˈuː");
    // The two-character forms °C / °F say "degrees" and the letter, as upstream does.
    assert_eq!(t.text_to_ipa("20°C").unwrap(), "twˈɛnti dɪɡɹˈiːz sˈiː");
    assert_eq!(t.text_to_ipa("72°F").unwrap(), "sˈɛvənti tˈuː dɪɡɹˈiːz ˈɛf");
    // A bare degree (an angle) stays just "degrees".
    let ang = t.text_to_ipa("90°").unwrap();
    assert!(
        ang.contains("dɪɡɹˈiːz") && !ang.contains("sˈɛlsɪəs"),
        "90° stays degrees: {ang}"
    );
    // Trademark / copyright signs (previously dropped).
    // "trade mark", which is what `en_emoji` names U+2122 and what upstream
    // speaks; it was "trademark" while the reading came from a hardcoded table.
    assert_eq!(
        t.text_to_ipa("™").unwrap(),
        t.text_to_ipa("trade mark").unwrap(),
        "™ → trade mark"
    );
    assert_eq!(
        t.text_to_ipa("©").unwrap(),
        t.text_to_ipa("copyright").unwrap(),
        "© → copyright"
    );
    assert!(
        t.text_to_ipa("Windows®").unwrap().contains("ɹˈɛdʒɪstəd"),
        "® → registered"
    );
    // Per-mille / per-ten-thousand (previously dropped).
    // C reads neither: English has no word entry for them (C master output).
    assert_eq!(t.text_to_ipa("5‰").unwrap(), "fˈaɪv", "‰");
    assert_eq!(t.text_to_ipa("50‱").unwrap(), "fˈɪfti", "‱");
}

#[test]
fn arithmetic_and_degree_symbols_read_in_other_languages() {
    // Previously `+ − °` fell to the dictionary character-name spell-out for
    // non-English voices, which produced garbage letters (German `+` →
    // "ˈɪːɜˌaʊɐ", `°` → "r.ˈʊʑç").  Now they read the proper word — the one the
    // language's own `*_emoji` data gives, so all but the `es ×` case below
    // (upstream drops that one) are byte-identical to upstream.
    let cases: &[(&str, &str, &str)] = &[
        ("de", "5+3", "plˈʊs"),          // plus
        ("de", "5−2", "mˈiːnʊs"),        // minus
        ("de", "20°", "ɡɾˈɑːt"),         // grad
        ("fr", "5+3", "plˈys"),          // plus
        ("fr", "20°", "dəɡʁ"),           // degrés
        ("es", "5+3", "mˈas"),           // más
        ("es", "20°", "ɣɾˈaðos"),        // grados
        ("it", "20°", "ɡrˈaːdɪ"),        // gradi (the dictionary's own reading)
        ("nl", "20°", "ɣrˈaːdən"),       // graden (long vowel: the plural restores it)
        ("de", "5×3", "mˈɑːl"),          // mal (times)
        ("fr", "5×3", "myltipliˈepˈaʁ"), // multiplié par (fr_emoji; "fois" was the hardcoded table)
        ("es", "5×3", "θˈinko tɾˈes"),   // C is silent for ×
        ("de", "6÷2", "ɡətˈaɪlt"),       // geteilt durch
        ("fr", "6÷2", "divizˈe"),        // divisé par
        ("ru", "50%", "prʌtsˈɛnt"),      // процент (was garbage "f")
        ("bg", "50%", "protsˈent"),
    ];
    for (lang, text, want) in cases {
        let Some(t) = tr(lang) else {
            return;
        };
        let ipa = t.text_to_ipa(text).unwrap();
        assert!(
            ipa.contains(want),
            "{lang} {text:?} → want {want:?}, got {ipa:?}"
        );
    }
}

#[test]
fn non_english_currency_symbols_are_spoken() {
    // C reads the symbol's name where it is written and never pluralises it;
    // expected strings are C espeak-ng master output.
    let cases: &[(&str, &str, &str)] = &[
        ("de", "5€", "fˈʏnf ˈɔøroː"),
        ("de", "€5", "ˈɔøroː fˈʏnf"),
        ("nl", "€5", "ˈøːroː vˈɛɪf"),
        ("nl", "5€", "vˈɛɪf ˈøːroː"),
        ("fr", "5€", "sˈɛ̃k øʁˈo"),
        ("es", "5€", "θˈinko ˈeʊɾo"),
        ("it", "5€", "tʃˈinkwe sˈimbolo dˈɛl ˈɛʊro"),
        ("pt", "5€", "sˈiŋku ˈeʊɾʊ"),
        ("de", "5$", "fˈʏnf dɔlˈɑː"),
        ("fr", "5£", "sˈɛ̃k lˈivʁ"),
        ("de", "1€", "ˈaɪns ˈɔøroː"),
        ("es", "1€", "ˈuno ˈeʊɾo"),
        ("en", "$5", "dˈɒlə fˈaɪv"),
        ("en", "$12.99", "dˈɒlə twˈɛlv pɔɪnt nˈaɪn nˈaɪn"),
    ];
    for (lang, text, expected) in cases {
        let Some(t) = tr(lang) else {
            return;
        };
        assert_eq!(&t.text_to_ipa(text).unwrap(), expected, "{lang} {text}");
    }
}

#[test]
fn stylized_letters_normalize_to_ascii() {
    let Some(t) = en() else {
        return;
    };
    let ipa = |s: &str| t.text_to_ipa(s).unwrap();
    let hello = ipa("Hello");
    // Every mathematical / circled style of "Hello" reads the same as plain ASCII.
    for styled in ["𝐇𝐞𝐥𝐥𝐨", "𝐻𝑒𝑙𝑙𝑜", "𝓗𝓮𝓵𝓵𝓸", "𝕳𝖊𝖑𝖑𝖔", "𝙷𝚎𝚕𝚕𝚘", "Ⓗⓔⓛⓛⓞ"]
    {
        assert_eq!(ipa(styled), hello, "{styled} should read as Hello");
    }
    // Stylized digits normalise too.
    assert_eq!(ipa("𝟏𝟐𝟑"), ipa("123"), "bold digits → 123");
}

#[test]
fn no_abbreviation_is_the_word_no() {
    let Some(t) = en() else {
        return;
    };
    let ipa = |s: &str| t.text_to_ipa(s).unwrap();
    // espeak-ng reads "No." before a number as the word "no" and ends the clause.
    assert_eq!(ipa("No. 5"), "nˈəʊ\nfˈaɪv");
    assert_eq!(ipa("issue No. 42"), "ˈɪʃuː nˈəʊ\nfˈɔːti tˈuː");
    // The word "no" is left alone when no number follows.
    assert!(ipa("No way").contains("nˈəʊ"), "No way stays 'no'");
    assert!(
        ipa("No. I refuse").contains("nˈəʊ"),
        "No. I refuse stays 'no'"
    );
}

#[test]
fn an_x_or_a_caret_between_numbers_reads_as_in_c() {
    let Some(t) = en() else {
        return;
    };
    let cases: &[(&str, &str)] = &[
        ("8x10", "ˈeɪt ˈɛks tˈɛn"),
        ("2x4", "tˈuː ˈɛks fˈɔː"),
        ("5 x 7", "fˈaɪv ˈɛks sˈɛvən"),
        (
            "1920x1080",
            "nˈaɪntiːnhˈʌndɹɪdən twˈɛnti ˈɛks wˈɒn θˈaʊzənd ən ˈeɪti",
        ),
        ("2x=4", "tˈuː ˈɛks ˈiːkwəlz fˈɔː"),
        ("3x faster", "θɹˈiː ˈɛks fˈastə"),
        ("0x1F", "zˈiəɹəʊ ˈɛks wˈɒn ˈɛf"),
        ("2^10", "tˈuː tˈɛn"),
        ("x^2", "ˈɛks tˈuː"),
    ];
    for (input, want) in cases {
        assert_eq!(t.text_to_ipa(input).unwrap(), *want, "{input}");
    }
}

#[test]
fn abbreviations_follow_the_dictionary() {
    let Some(t) = en() else {
        return;
    };
    let ipa = |s: &str| t.text_to_ipa(s).unwrap();
    // Upstream master has no expansion for these: they read as listed or spelled.
    let cases: &[(&str, &str)] = &[
        ("vs", "vˌiːˈɛs"),
        ("govt", "ɡˈɒvt"),
        ("Sgt", "ˌɛsdʒˌiːtˈiː"),
        ("Rd", "ˌɑːdˈiː"),
        ("Prof", "pɹˈɒf"),
        ("approx", "ɐpɹˈɒks"),
    ];
    for (abbr, want) in cases {
        assert_eq!(&ipa(abbr), want, "{abbr}");
    }
    assert!(
        ipa("3rd").contains("θˈɜːd"),
        "3rd stays third: {}",
        ipa("3rd")
    );
    assert!(ipa("road").contains("ɹˈəʊd"), "road unchanged");
}

#[test]
fn unit_abbreviations_are_spelled_out() {
    let Some(t) = en() else {
        return;
    };
    let ipa = |s: &str| t.text_to_ipa(s).unwrap();
    // C does not expand units: the abbreviation is spelled letter by letter
    // (C output for each case below).
    let cases: &[(&str, &str)] = &[
        ("5km", "fˈaɪv kˌeɪˈɛm"),
        ("1km", "wˈɒn kˌeɪˈɛm"),
        ("10 kg", "tˈɛn kˌeɪdʒˈiː"),
        ("500ml", "fˈaɪvhˈʌndɹɪd ˌɛmˈɛl"),
        ("20MB", "twˈɛnti ˌɛmbˈiː"),
        ("100Hz", "wˈɒnhˈʌndɹɪd ˌeɪtʃzˈɛd"),
        ("2.5km", "tˈuː pɔɪnt fˈaɪv kˌeɪˈɛm"),
    ];
    for (abbr, want) in cases {
        assert_eq!(ipa(abbr), *want, "{abbr}");
    }
    // A non-unit word after a number, or a unit with no number, is untouched.
    assert!(ipa("5 cats").contains("kˈats"), "5 cats unchanged");
    // A bare "km" has no vowel, so it is spelled out ("kay em") — upstream reads
    // it the same way.
    assert_eq!(ipa("km"), "kˌeɪˈɛm", "bare km is spelled");
}

#[test]
fn units_in_other_languages() {
    // C spells the abbreviation by letters except where the language's own
    // dictionary lists it (fr km, kg); the values are C's output.
    let cases: &[(&str, &str, &str)] = &[
        ("de", "5km", "fˈʏnf kˌɑːˈɛm"),
        ("de", "10kg", "tsˈeːn kˌɑːɡˈeː"),
        ("fr", "5km", "sˈɛ̃k kilomˈɛtʁ"),
        ("fr", "1km", "ˈœ̃ kilomˈɛtʁ"),
        ("es", "5km", "θˈinko kˌaˈɛme"),
        ("it", "5km", "tʃˈinkwe kˌapːaˈɛmme"),
    ];
    for (lang, abbr, want) in cases {
        let Some(t) = tr(lang) else {
            return;
        };
        assert_eq!(t.text_to_ipa(abbr).unwrap(), *want, "{lang} {abbr}");
    }
}

#[test]
fn an_s_after_a_number_reads_as_in_c() {
    let Some(t) = en() else {
        return;
    };
    let cases: &[(&str, &str)] = &[
        ("1980s", "nˈaɪntiːnhˈʌndɹɪdən ˈeɪti z"),
        ("1900s", "nˈaɪntiːnhˈʌndɹɪd z"),
        ("80s", "ˈeɪti z"),
        ("1980's", "nˈaɪntiːnhˈʌndɹɪdən ˈeɪti z"),
        ("'90s", "nˈaɪnti z"),
        ("2010s", "tˈuː θˈaʊzənd ən tˈɛn z"),
        ("5s", "fˈaɪv z"),
        ("2000s", "tˈuː θˈaʊzənd z"),
    ];
    for (input, want) in cases {
        assert_eq!(t.text_to_ipa(input).unwrap(), *want, "{input}");
    }
}

#[test]
fn ordinary_punctuation_is_silent() {
    let Some(t) = en() else {
        return;
    };
    // None of these add a spoken word between "x" and "y".
    for input in [
        "x ! y", "x ( y", "x ) y", "x < y", "x > y", "x ? y", "x ; y",
    ] {
        let ipa = t.text_to_ipa(input).unwrap().replace('\n', " ");
        let words: Vec<&str> = ipa.split_whitespace().collect();
        assert_eq!(words.len(), 2, "punctuation {input:?} was spoken: {ipa:?}");
    }
}

#[test]
fn punct_announces_punctuation_by_name() {
    let Some(mut t) = en() else {
        return;
    };
    // Baseline: ordinary punctuation is silent (two spoken words).
    let base = t.text_to_ipa("a, b.").unwrap().replace('\n', " ");
    assert_eq!(base.split_whitespace().count(), 2, "baseline {base:?}");

    // `--punct` (all): the comma is announced by name, on its own line; a
    // period that ends the text is lost, as in C.
    t.options.punct = Some(Vec::new());
    assert_eq!(t.text_to_ipa("a, b.").unwrap(), "ˈeɪ\nkˈɒmə\nbˈiː");

    // `--punct=","` (only comma): the period stays silent.
    t.options.punct = Some(vec![',']);
    let only_comma = t.text_to_ipa("a, b.").unwrap();
    assert!(
        only_comma.contains("kˈɒmə"),
        "comma should be announced: {only_comma:?}"
    );
    assert!(
        !only_comma.contains("dˈɒt"),
        "period should stay silent: {only_comma:?}"
    );
}

#[test]
fn punct_reaches_the_code_stream() {
    // The `-x` / synthesis path (`translate_to_codes`) must also emit punct names.
    let Some(mut t) = en() else { return };
    let count = |t: &Translator, s: &str| {
        t.translate_to_codes(s)
            .unwrap()
            .iter()
            .filter(|c| !c.is_boundary && c.marker.is_none())
            .count()
    };
    let plain = count(&t, "a, b.");
    t.options.punct = Some(Vec::new());
    let punct = count(&t, "a, b.");
    assert!(
        punct > plain,
        "--punct added no codes to -x path: {punct} vs {plain}"
    );
}

#[test]
fn spoken_symbols_reach_the_code_stream() {
    let Some(t) = en() else {
        return;
    };
    // Regression: `translate_to_codes` (the `-x` / synthesis path) dropped
    // spoken symbols even though `--ipa` (`text_to_ipa`) rendered them — the
    // emission match had no `Token::Punctuation` arm.  `&` → "and" must now emit.
    // Pauses don't count as speech: a bracket is silent but still pauses
    // (`LOPT_BRACKET_PAUSE`), so `a (b) c` gains two pauses per bracket.
    let n = |s: &str| {
        t.translate_to_codes(s)
            .expect("codes")
            .iter()
            .filter(|c| {
                !c.is_boundary && c.marker.is_none() && c.code != espeak_ng::phoneme::PHON_PAUSE
            })
            .count()
    };
    assert!(n("a & b") > n("a b"), "spoken '&' added no codes");
    assert!(n("5 % x") > n("5 x"), "spoken '%' added no codes");
    // Non-spoken punctuation stays silent (no extra spoken codes vs plain text).
    assert_eq!(n("a (b) c"), n("a b c"), "parentheses should be silent");
    // …and the pause is there.
    let pauses = |s: &str| {
        t.translate_to_codes(s)
            .expect("codes")
            .iter()
            .filter(|c| c.code == espeak_ng::phoneme::PHON_PAUSE)
            .count()
    };
    assert_eq!(
        pauses("a (b) c"),
        pauses("a b c") + 4,
        "brackets should pause"
    );
}

#[test]
fn ampersand_reads_and_not_ampersand() {
    let Some(t) = en() else {
        return;
    };
    // Confirmed identical to the oracle.
    assert_eq!(t.text_to_ipa("Tom & Jerry").unwrap(), "tˈɒm and dʒˈɛɹi");
}

#[test]
fn percent_after_number() {
    let Some(t) = en() else {
        return;
    };
    let ipa = t.text_to_ipa("50 % off").unwrap();
    assert!(ipa.contains("pəsˈɛnt"), "expected 'percent' in {ipa:?}");
}

#[test]
fn numero_sign_reads_number_word() {
    // № is read as each language's own "numero" word, but only where espeak-ng
    // defines one.  In these languages the sign is spoken, so "№5" differs from
    // a bare "5".  (Values follow the C oracle.)
    for lang in ["en", "de", "it", "pt", "nl", "ru", "bg", "cs"] {
        let Some(t) = tr(lang) else {
            return;
        };
        let n = t.text_to_ipa("№5").unwrap();
        let bare = t.text_to_ipa("5").unwrap();
        assert!(
            !n.is_empty() && n != bare,
            "{lang} №5 dropped the numero sign: {n:?} (bare {bare:?})"
        );
    }
    // English reads "numero" (matching espeak-ng), not "number".
    if let Some(t) = en() {
        assert!(
            t.text_to_ipa("№5").unwrap().contains("njˈuːmə"),
            "en №5 = numero five"
        );
    }
    // Other languages have no numero word of their own, and C's switch to
    // English finds no listed word for it, so the sign is silent (C master:
    // `-v fr №5` is `sˈɛ̃k`, `-v es` `θˈinko`, `-v uk` `pjˈat`, `-v pl` `pʲˈɛɲtɕ`).
    for lang in ["fr", "es", "uk", "pl"] {
        let Some(t) = tr(lang) else {
            return;
        };
        let got = t.text_to_ipa("№5").unwrap();
        assert_eq!(got, t.text_to_ipa("5").unwrap(), "{lang} №5: {got}");
    }
}

#[test]
fn multiply_and_divide_read_across_languages() {
    // C reads × and ÷ only where the language's own data names them (pl
    // "razy", cs "krát", sv "gånger", pt "dividido por"); elsewhere it is
    // silent.  Expected values are C master output.
    let cases: &[(&str, &str, &str)] = &[
        ("pt", "2×3", "dˈoɪʒ vˈezɨʃ tɹˈeʃ"),
        ("pl", "2×3", "dvˈa rˈazɨ tʃˈɨ"),
        ("cs", "2×3", "dvˈa krˈaːt tr̝̊ˈi"),
        ("ro", "2×3", "dˈoɪ trˈeɪ"),
        ("sv", "2×3", "tvˈoː ɡˈɔŋər trˈeː"),
        ("da", "2×3", "tˈo ɡˈaŋe tʁˈʔe"),
        ("nb", "2×3", "tˈuː trˈeː"),
        ("tr", "2×3", "icˈi ˈytʃ"),
        ("ru", "2×3", "dvˈɑ trʲˈi"),
        ("uk", "2×3", "dβˈa trˈɪ"),
        ("bg", "2×3", "dvˈe trˈi"),
        ("pt", "10÷2", "dˈɛʒ dˌividˈidʊpˈor dˈoɪʃ"),
        ("pl", "10÷2", "dʑˈɛɕɛɲdʑ dʑɛlˈɛɲʲɛ dvˈa"),
        ("sv", "10÷2", "tˈiːuː dˈeːlat meːd tvˈoː"),
        ("ru", "10÷2", "dʲˈesʲɪtʲ dvˈɑ"),
    ];
    for (lang, text, want) in cases {
        let Some(t) = tr(lang) else {
            return;
        };
        assert_eq!(&t.text_to_ipa(text).unwrap(), want, "{lang} {text:?}");
    }
}

#[test]
fn plus_minus_sign_reads_across_languages() {
    // Languages with an own `±` entry read it; the rest switch to English
    // ("plus or minus").  Expected values are C master output.
    let cases: &[(&str, &str)] = &[
        ("es", "(en)plˈʌs ɔː mˈaɪnəs(es) θˈinko"),
        ("it", "(en)plˈʌs ɔː mˈaɪnəs(it) tʃˈinkwe"),
        ("pt", "(en)plˈʌs ɔː mˈaɪnəs(pt-pt) sˈiŋku"),
        ("pl", "plusmˈinus pʲˈɛɲtɕ"),
        ("cs", "plˈus nˌebo mˈiːnus pjˈet"),
        ("sv", "plˈʉːs ˌɛlər mˈiːnʉːs fˈɛm"),
        ("ru", "(en)plˈʌs ɔː mˈaɪnəs(ru) pʲˈɑtʲ"),
        ("uk", "(en)plˈʌs ɔː mˈaɪnəs(uk) pjˈat"),
    ];
    for (lang, want) in cases {
        let Some(t) = tr(lang) else {
            return;
        };
        assert_eq!(&t.text_to_ipa("±5").unwrap(), want, "{lang} ±5");
    }
}

#[test]
fn hebrew_and_ukrainian_operators() {
    // Hebrew: + − × ÷ ° were dropped; now read (via niqqud-pointed words that
    // espeak-Hebrew can pronounce).  Ukrainian: ° was dropped.
    if let Some(he) = tr("he") {
        assert_eq!(
            he.text_to_ipa("2+3").unwrap(),
            "ʃtˈajim (en)plˈʌs(he) ʃalˈoʃ"
        );
        assert_eq!(he.text_to_ipa("10÷2").unwrap(), "ˈeser ʃtˈajim");
        // A leading `-` before a number is an *operator*: it is read from the
        // language's own rules or list, and Hebrew's data has neither, so the
        // sign is dropped — as it is in C.
        assert_eq!(
            he.text_to_ipa("-5").unwrap(),
            he.text_to_ipa("5").unwrap(),
            "he -5"
        );
        // The sign written literally still reads by its dictionary name.
        assert_eq!(he.text_to_ipa("−").unwrap(), "sˈimnə mˈinvs");
        assert_eq!(he.text_to_ipa("20°").unwrap(), "esrˈim");
    }
    if let Some(uk) = tr("uk") {
        assert_eq!(uk.text_to_ipa("20°").unwrap(), "dvˈatsjat");
        assert_eq!(uk.text_to_ipa("2×3").unwrap(), "dβˈa trˈɪ");
    }
}

#[test]
fn degree_sign_reads_across_languages() {
    // C master output: sv reads "grader", da/nb/ru/bg/uk are silent for `°`.
    let cases: &[(&str, &str, &str)] = &[
        ("sv", "20°", "ɕˈʉːɡɔ ɡrˈadər"),
        ("da", "20°", "tˈyːʔu"),
        ("nb", "20°", "ʂˈʉːa"),
        ("ru", "20°", "dvˈɑtsʌtʲ"),
        ("bg", "20°", "dvˈadesˌet"),
        ("sv", "-40°", "mˈiːnɵs fˈœʈɪ ɡrˈadər"),
        ("nb", "-40°", "mˈiːnʉːs fˈøːrtiː"),
    ];
    for (lang, text, want) in cases {
        let Some(t) = tr(lang) else {
            return;
        };
        assert_eq!(&t.text_to_ipa(text).unwrap(), want, "{lang} {text:?}");
    }
}

// Values from C f0fb11a8: the Japanese name of each symbol starts with kanji that has no rule.
// C splits Korean syllables only while it reads the text, so the list entry for the name of `🔢` never matches.
const SILENT_NAME_ROWS: &[Row] = &[
    (
        "ko",
        "🔢",
        "",
        "",
        13274,
        0xc3bc_f1d6_f6c0_0dcd,
        0,
        X | IPA | WAV,
    ),
    (
        "ko",
        "5 🔢",
        "'o_!",
        "ˈo",
        24802,
        0x1d71_c2ab_9397_0f59,
        0,
        X | IPA | WAV,
    ),
    (
        "ja",
        "😀",
        "",
        "",
        13274,
        0xc3bc_f1d6_f6c0_0dcd,
        0,
        X | IPA | WAV,
    ),
    (
        "ja",
        "😀 かな",
        "k'ana",
        "kˈänä",
        29896,
        0xc368_428d_2468_dab2,
        0,
        X | IPA | WAV,
    ),
    (
        "ja",
        "かな ❄.",
        "k'ana",
        "kˈänä",
        29896,
        0xc368_428d_2468_dab2,
        0,
        X | IPA | WAV,
    ),
];

#[test]
fn a_symbol_name_without_a_sound_is_silent_like_c() {
    assert_rows(SILENT_NAME_ROWS, |row| row.7);
}

// Values from C f0fb11a8: `TranslateWord2` gives the replacement text, not the symbol, to the language it names.
const SWITCHED_NAME_ROWS: &[Row] = &[
    (
        "ms",
        "€",
        "(en)j'U@roU(id)",
        "(en)jˈʊəɹəʊ(id)",
        28814,
        0x9257_249b_b03b_f7e5,
        0,
        X | IPA | WAV,
    ),
    (
        "ms",
        "5€",
        "l'im@ (en)j'U@roU(id)",
        "lˈimə (en)jˈʊəɹəʊ(id)",
        40518,
        0x0b1d_e3b1_5748_f813,
        0,
        X | IPA | WAV,
    ),
    (
        "ms",
        "a € b",
        "'e: (en)j'U@roU(id) b'i:",
        "ˈeː (en)jˈʊəɹəʊ(id) bˈiː",
        48376,
        0x1893_b6c1_6f8a_cd15,
        0,
        X | IPA | WAV,
    ),
    (
        "vi",
        "a € b",
        "'a:1_| (en)j'U@1roU1(vi)_| b'e7_|",
        "ˈaː1 (en)jˈʊə1ɹəʊəʊ(vi) bˈe7",
        46844,
        0xe054_c095_55ec_de1f,
        0,
        X | IPA | WAV,
    ),
    (
        "vi",
        "a ₿ b",
        "'a:1_| (en)b'I1tkOI1n(vi)_| b'e7_|",
        "ˈaː1 (en)bˈɪ1tkɔɪ1n(vi) bˈe7",
        55594,
        0xb3c9_aff6_81bf_690e,
        0,
        X | IPA | WAV,
    ),
    (
        "de",
        "a © b",
        "_!'A: b'e:",
        "ˈɑː bˈeː",
        34950,
        0x56c3_9092_3c58_ef70,
        0,
        X | IPA | WAV,
    ),
    (
        "be",
        "📀",
        "(en)d,i:v,i:d'i:(be)",
        "(en)dˌiːvˌiːdˈiː(be)",
        34576,
        0x67bc_3ecf_9a64_201d,
        0,
        X | IPA | WAV,
    ),
    (
        "be",
        "x 📀 y",
        "(en)'Eks d,i:v,i:d'i: w'aI(be)",
        "(en)ˈɛks dˌiːvˌiːdˈiː wˈaɪ(be)",
        55666,
        0x58b0_090b_6566_bc44,
        0,
        X | IPA | WAV,
    ),
    (
        "kk",
        "5📀",
        "b'es (en)d,i:v,i:d'i:(kk)",
        "bˈes (en)dˌiːvˌiːdˈiː(kk)",
        46866,
        0x3ea2_91a6_1a7b_e19a,
        0,
        X | IPA | WAV,
    ),
    (
        "ko",
        "x 🧬 y",
        "(en)'Eks d,i:;,En'eI w'aI(ko)",
        "(en)ˈɛks dˌiːˌɛnˈeɪ wˈaɪ(ko)",
        57316,
        0x3026_c861_9c30_78ab,
        0,
        X | IPA | WAV,
    ),
    (
        "de",
        "🛹",
        "(en)'Esk'eItbo@d(de)",
        "(en)ˈɛskˈeɪtbɔːd(de)",
        45412,
        0x3daa_1de9_d4c8_3b98,
        0,
        X | IPA | WAV,
    ),
    (
        "de",
        "🏙",
        "(en)'Esk'aIlaIn(de)",
        "(en)ˈɛskˈaɪlaɪn(de)",
        40576,
        0x2a44_a99f_32ce_7e3f,
        0,
        X | IPA | WAV,
    ),
    (
        "de",
        "🏂",
        "(en)'Esn'oUbo@d3r-,In(de)",
        "(en)ˈɛsnˈəʊbɔːdəɹˌɪn(de)",
        48252,
        0x348e_8436_e018_3979,
        0,
        X | IPA | WAV,
    ),
    (
        "de",
        "das 🛹 ist",
        "das (en)'Esk'eItbo@d(de) _|Ist",
        "das (en)ˈɛskˈeɪtbɔːd(de) ɪst",
        61638,
        0xaec9_e87a_fefd_748f,
        0,
        X | IPA | WAV,
    ),
];

#[test]
fn a_symbol_name_in_another_language_is_read_there_like_c() {
    assert_rows(SWITCHED_NAME_ROWS, |row| row.7);
}

// Values from C f0fb11a8: `TranslateWord` joins the words of a name before `TranslateWord2` reads
// the language from its first one, so more words leave no language that C can load.
const SWITCHED_FIRST_WORD_ROWS: &[Row] = &[
    (
        "fr",
        "🌭",
        "",
        "",
        13274,
        0xc3bc_f1d6_f6c0_0dcd,
        0,
        X | IPA | WAV,
    ),
    (
        "fr",
        "🏈",
        "",
        "",
        13274,
        0xc3bc_f1d6_f6c0_0dcd,
        0,
        X | IPA | WAV,
    ),
    (
        "fr",
        "🏓",
        "",
        "",
        13274,
        0xc3bc_f1d6_f6c0_0dcd,
        0,
        X | IPA | WAV,
    ),
    (
        "fr",
        "la 🏈 la",
        "la- l'a-",
        "la- lˈa-",
        25834,
        0x467e_098f_bd70_974c,
        0,
        X | IPA | WAV,
    ),
    (
        "el",
        "💜",
        "",
        "",
        13274,
        0xc3bc_f1d6_f6c0_0dcd,
        0,
        X | IPA | WAV,
    ),
    (
        "uk",
        "💯",
        "",
        "",
        19006,
        0xbfc2_3187_61c0_809d,
        0,
        X | IPA | WAV,
    ),
    (
        "da",
        "👌",
        "",
        "",
        13274,
        0xc3bc_f1d6_f6c0_0dcd,
        0,
        X | IPA | WAV,
    ),
    (
        "af",
        "🆎",
        "",
        "",
        13274,
        0xc3bc_f1d6_f6c0_0dcd,
        0,
        X | IPA | WAV,
    ),
];

#[test]
fn a_longer_name_that_opens_in_another_language_is_silent_like_c() {
    assert_rows(SWITCHED_FIRST_WORD_ROWS, |row| row.7);
}

// Values from C f0fb11a8: a word of a symbol's name can be a number, or have replacement text too.
const NESTED_NAME_ROWS: &[Row] = &[
    (
        "cs",
        "🔞",
        "z'a:kaz fst'upu 'osoba:m ml'atSi:m 'osumna:tst l'et",
        "zˈaːkaz fstˈupu ˈosobaːm mlˈatʃiːm ˈosumnaːtst lˈet",
        127946,
        0xe91e_d690_dcb6_2b86,
        0,
        X | IPA | WAV,
    ),
    (
        "es",
        "🕐",
        "'uno 'em p'unto",
        "ˈuno ˈem pˈunto",
        46518,
        0x57e0_783b_4c58_fffd,
        0,
        X | IPA | WAV,
    ),
    (
        "cmn",
        "☀",
        "th'ai51_| j'iA35N_|",
        "thˈai5 jˈiɑɜŋ",
        40106,
        0x33b6_532d_598d_ad7b,
        0,
        X | IPA | WAV,
    ),
    (
        "cmn",
        "☀☁",
        "th'ai51_| j'iA35N_| j'y@35n_|",
        "thˈai5 jˈiɑɜŋ jˈyəɜn",
        51664,
        0xa82b_5842_b8e8_3f1e,
        0,
        X | IPA | WAV,
    ),
    (
        "cmn",
        "⏭",
        "S;'iA51_| ji51s.'ou214_|",
        "ɕˈiɑ5 ji5s.ˈou2",
        47254,
        0x46ba_ab21_d370_ec6c,
        0,
        X | IPA | WAV,
    ),
    (
        "de",
        "🔟",
        "t'aste: ts'e:n",
        "tˈasteː tsˈeːn",
        48076,
        0x50b2_642b_b960_ae7c,
        0,
        X | IPA | WAV,
    ),
    (
        "de",
        "🕙",
        "ts'e:n _!'u:r",
        "tsˈeːn ˈuːɾ",
        41814,
        0x4310_27cc_275a_2bde,
        0,
        X | IPA | WAV,
    ),
    (
        "et",
        "🔞",
        "'alla k'aheks,ateist k'e:latud",
        "ˈalla kˈaheksˌateist kˈeːlatud",
        96062,
        0x42f4_504f_f252_69d3,
        0,
        X | IPA | WAV,
    ),
    (
        "el",
        "🥇",
        "met'al^o 'ena T'esis",
        "metˈaʎo ˈena θˈesis",
        62856,
        0xdd32_9057_105c_b57c,
        0,
        X | IPA | WAV,
    ),
    (
        "cmn",
        "💯",
        "ji51p'ai21_| f'@55n_|",
        "ji5pˈai2 fˈə5n",
        43874,
        0x55f4_eaa0_5056_f286,
        0,
        X | IPA | WAV,
    ),
    (
        "ja",
        "🕙",
        "d_z'u_!",
        "dzˈɯᵝ",
        28836,
        0x6354_22d6_0c08_3d9e,
        0,
        X | IPA | WAV,
    ),
    (
        "ja",
        "💯",
        ",it_si_!C'aku",
        "ˌitsiçˈäkɯᵝ",
        43982,
        0x29ed_21e3_8e49_1e65,
        0,
        X | IPA | WAV,
    ),
    (
        "ja",
        "🔞",
        "d_zu_!h'at_si_!",
        "dzɯᵝhˈätsi",
        42422,
        0xd43b_30b3_9670_1114,
        0,
        X | IPA | WAV,
    ),
    (
        "ti",
        "♉",
        "X'ademit'i",
        "χˈademitˈi",
        47202,
        0x20fe_e16a_95a9_7fa1,
        0,
        X | IPA | WAV,
    ),
    (
        "sd",
        "🕢",
        "s'at:a",
        "sˈatːa",
        33198,
        0x4e58_90c3_7ede_da7d,
        0,
        X | IPA | WAV,
    ),
    (
        "quc",
        "☀",
        "q 'ih",
        "q ˈih",
        26270,
        0xba51_6aa1_a5f3_2b69,
        0,
        X | IPA | WAV,
    ),
    (
        "quc",
        "😀",
        "kts'e n p,alah'ah",
        "ktsˈe n pˌalahˈah",
        56072,
        0xd80a_2a13_ff6e_a35a,
        0,
        X | IPA | WAV,
    ),
    (
        "el",
        "🇸🇲",
        "sim'e 'ajos mar'inos",
        "simˈe ˈajos marˈinos",
        59684,
        0x5f79_8f39_8472_1b8f,
        0,
        X | IPA | WAV,
    ),
    (
        "el",
        "🇳🇫",
        "sim'ea n'isos n'orfolk",
        "simˈea nˈisos nˈorfolk",
        67748,
        0x4adc_0aee_3d3f_a412,
        0,
        X | IPA | WAV,
    ),
    (
        "it",
        "🆙",
        "pUls'ante",
        "pʊlsˈante",
        39212,
        0x9f56_11b0_4033_b5a9,
        0,
        X | IPA | WAV,
    ),
    (
        "da",
        "🆒",
        "s,e,o,o'El kn'Ap",
        "sˌeˌoˌoˈɛl knˈɑp",
        46730,
        0xb84d_8b0e_05df_60ad,
        0,
        X | IPA | WAV,
    ),
    (
        "tr",
        "🆔",
        ",@d'E dy:mes'I",
        "ˌɯdˈɛ dyːmesˈɪ",
        50936,
        0x2a56_5a00_1685_8566,
        0,
        X | IPA | WAV,
    ),
    (
        "qu",
        "🆒",
        "ts,a:,o:,o:l'a: n^it'ina",
        "tsˌaːˌoːˌoːlˈaː ɲitˈina",
        66836,
        0x49fa_1794_9a27_723f,
        0,
        X | IPA | WAV,
    ),
    (
        "ca",
        "©",
        "d**'Edz D'e @wt'o2",
        "dɾˈɛdz ðˈe əwtˈo",
        48508,
        0x8dd0_9544_1ace_33e4,
        0,
        X | IPA | WAV,
    ),
    (
        "pap",
        "😀",
        "k'aRa d'i sm'ile",
        "kˈara dˈi smˈile",
        49342,
        0xf0d5_a0d0_fcbf_37cc,
        0,
        X | IPA | WAV,
    ),
    (
        "ia",
        "😀",
        "vis'aZe k'on gR'ande suR'iso",
        "visˈaʒe kˈon ɡrˈande surˈiso",
        80922,
        0xab55_e9cc_c846_fc72,
        0,
        X | IPA | WAV,
    ),
    (
        "lij",
        "😀",
        "muR'iN k u Rj'e f'O:Rte",
        "murˈiŋ k u rjˈe fˈɔːrte",
        70876,
        0x7af4_f63a_20b7_c5b7,
        0,
        X | IPA | WAV,
    ),
];

#[test]
fn a_word_of_a_name_is_read_like_any_other_word() {
    assert_rows(NESTED_NAME_ROWS, |row| row.7);
}

// Values from C f0fb11a8: the name opens in another language and goes on, so C reads each
// character of the symbol by its own name.
const SPLIT_SYMBOL_ROWS: &[Row] = &[
    (
        "ps",
        "🇸🇦",
        "l'et@_|j'aw_|'ef_|j'aw_|'ef_|'at@_: l'et@_|j'aw_|'ef_|j'aw_|'i:_|Sp'aQ_:",
        "lˈetəjˈawˈefjˈawˈefˈatə lˈetəjˈawˈefjˈawˈiːʃpˈaʁ",
        161858,
        0xba38_bade_a5dd_3494,
        0,
        X | IPA | WAV,
    ),
    (
        "ps",
        "👨‍🍳",
        "s,ar.a'i: p@Xla'i:",
        "sˌaɽaˈiː pəχlaˈiː",
        68272,
        0x2fc9_d589_e282_94e9,
        0,
        X | IPA | WAV,
    ),
    (
        "ps",
        "a 👨‍🍳 b",
        "_:(en)'eI(ps) s,ar.a'i: p@Xla'i: _:(en)b'i:(ps)",
        "(en)ˈeɪ(ps) sˌaɽaˈiː pəχlaˈiː (en)bˈiː(ps)",
        96472,
        0x3c43_279b_11b0_1670,
        0,
        X | IPA | WAV,
    ),
    (
        "nl",
        "dag 🇱🇨 dag",
        "d'Ax s'imbo:l_|'e:n_|'Ef_|'e:n_|'Ef_|'e:n_: s'imbo:l_|'e:n_|'Ef_|'e:n_|'e:_|'Axt_: d'Ax",
        "dˈɑx sˈimboːlˈeːnˈɛfˈeːnˈɛfˈeːn sˈimboːlˈeːnˈɛfˈeːnˈeːˈɑxt dˈɑx",
        154478,
        0x857c_0c4f_36ce_e81a,
        0,
        X | IPA | WAV,
    ),
    (
        "ga",
        "🧟‍♀",
        "(en)z'0mbaI(ga) l'et@_|@d['o:_|@n'A:idZ_|@n'A:idZ_|d'i:_: k'o:@rh@ bu1'In;a#n",
        "(en)zˈɒmbaɪ(ga) lˈetəəd̪ˈoːənˈɑːi̯dʒənˈɑːi̯dʒdˈiː kˈoːərhə bŭˈɪnʲɐn",
        137576,
        0xbe5c_b0b8_3cba_daa3,
        0,
        X | IPA | WAV,
    ),
];

#[test]
fn a_symbol_whose_name_opens_in_another_language_is_read_by_character() {
    assert_rows(SPLIT_SYMBOL_ROWS, |row| row.7);
}

// Values from C f0fb11a8: these voices borrow the English name, and C reads only its first word.
const BORROWED_NAME_ROWS: &[Row] = &[
    (
        "tn",
        "🔟",
        "_:(en)k'i:kap(tn)",
        "(en)kˈiːkap(tn)",
        39716,
        0x8927_c4b4_a5e7_2122,
        0,
        X | IPA | WAV,
    ),
    (
        "tn",
        "🟡",
        "_:(en)j'EloU(tn)",
        "(en)jˈɛləʊ(tn)",
        32324,
        0x1073_b437_070a_d25a,
        0,
        X | IPA | WAV,
    ),
    (
        "ug",
        "x 🥰 y",
        "X _:(en)sm'aIlIN(ug) j",
        "χ (en)smˈaɪlɪŋ(ug) j",
        46682,
        0xec42_2cc7_e4ba_f4ff,
        0,
        X | IPA | WAV,
    ),
];

#[test]
fn a_borrowed_name_is_read_up_to_its_first_word() {
    assert_rows(BORROWED_NAME_ROWS, |row| row.7);
}

// Values from C f0fb11a8: a symbol with a soundless name is still a word, so a bracket before it pauses.
const PAUSE_BEFORE_SILENT_NAME_ROWS: &[Row] = &[
    (
        "ja",
        ")☃",
        "_:_:",
        "",
        18122,
        0x1498_f3e9_9b16_0e8d,
        0,
        X | IPA | WAV,
    ),
    (
        "ja",
        "a )☃",
        "_:(en)'eI(ja)_:_:",
        "(en)ˈeɪ(ja)",
        31768,
        0x3598_df16_8cbc_ead8,
        0,
        X | IPA | WAV,
    ),
    (
        "ja",
        "a ) ☃",
        "_:(en)'eI(ja)_:_:",
        "(en)ˈeɪ(ja)",
        31768,
        0x3598_df16_8cbc_ead8,
        0,
        X | IPA | WAV,
    ),
    (
        "ja",
        "a - ☃",
        "_:(en)'eI(ja)_:_:",
        "(en)ˈeɪ(ja)",
        31768,
        0x3598_df16_8cbc_ead8,
        0,
        X | IPA | WAV,
    ),
    (
        "ja",
        "a '☃",
        "_:(en)'eI(ja)_:_:",
        "(en)ˈeɪ(ja)",
        31768,
        0x3598_df16_8cbc_ead8,
        0,
        X | IPA | WAV,
    ),
    (
        "ja",
        "[[]] )☃",
        "_:_:",
        "",
        18122,
        0x1498_f3e9_9b16_0e8d,
        0,
        X | IPA | WAV,
    ),
    (
        "ja",
        "[[t]] )☃",
        "t_:_:",
        "t",
        21604,
        0x4940_958d_a1de_41ac,
        0,
        X | IPA | WAV,
    ),
    (
        "ja",
        "[[]] ) ☃",
        "",
        "",
        13274,
        0xc3bc_f1d6_f6c0_0dcd,
        0,
        X | IPA | WAV,
    ),
    (
        "ja",
        "[[t]] )©",
        "t",
        "t",
        16756,
        0xf08d_f290_0acb_bcac,
        0,
        X | IPA | WAV,
    ),
    (
        "ja",
        "a ☃",
        "_:(en)'eI(ja)",
        "(en)ˈeɪ(ja)",
        26920,
        0xef5d_7ce2_3e2b_c0d8,
        0,
        X | IPA | WAV,
    ),
];

#[test]
fn a_bracket_before_a_silent_symbol_name_pauses_like_c() {
    assert_rows(PAUSE_BEFORE_SILENT_NAME_ROWS, |row| row.7);
}

const HYPHENATED_BRACKET_ROWS: &[Row] = &[
    (
        "en",
        "(a)-(b)",
        "_:_:a#_:_: b'i:",
        "ɐ bˈiː",
        38672,
        0xa54b_bc51_cf43_e3ca,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "\"a\"-\"b\"",
        "_:_:a#_:_: b'i:",
        "ɐ bˈiː",
        38672,
        0xa54b_bc51_cf43_e3ca,
        0,
        X | IPA | WAV,
    ),
    (
        "es",
        "a)-(b",
        "a_:_: b'e",
        "a bˈe",
        31144,
        0x7ab7_4c57_a15e_1941,
        0,
        X | IPA | WAV,
    ),
    (
        "es",
        "b )-(-)a",
        "b'e_:_: 'a",
        "bˈe ˈa",
        31904,
        0x07a4_80a0_14da_6245,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "b (-(‘a",
        "b'i:_:_: 'eI",
        "bˈiː ˈeɪ",
        37194,
        0x676d_21e2_814b_29c5,
        0,
        X | IPA | WAV,
    ),
    (
        "es",
        "[[]] )-(a",
        "_:_:'a",
        "ˈa",
        26116,
        0x443b_40d8_4998_139e,
        0,
        X | IPA | WAV,
    ),
];

#[test]
fn brackets_with_a_hyphen_between_them_share_one_pause_like_c() {
    assert_rows(HYPHENATED_BRACKET_ROWS, |row| row.7);
}

const CLAUSE_MARK_BETWEEN_BRACKETS_ROWS: &[Row] = &[
    (
        "es",
        "(,(a",
        "_:_:'a",
        "ˈa",
        26116,
        0x443b_40d8_4998_139e,
        0,
        X | IPA | WAV,
    ),
    (
        "es",
        "(!(a",
        "_:_:'a",
        "ˈa",
        26116,
        0x443b_40d8_4998_139e,
        0,
        X | IPA | WAV,
    ),
    (
        "es",
        "(…(a",
        "_:_:'a",
        "ˈa",
        26116,
        0x443b_40d8_4998_139e,
        0,
        X | IPA | WAV,
    ),
    (
        "es",
        "(;-(a",
        "_:_:'a",
        "ˈa",
        26116,
        0x443b_40d8_4998_139e,
        0,
        X | IPA | WAV,
    ),
    (
        "es",
        "(,) a",
        "_:_:'a",
        "ˈa",
        26116,
        0x443b_40d8_4998_139e,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "(:)-(a",
        "k'oUl@n_:_: 'eI",
        "kˈəʊlən ˈeɪ",
        46110,
        0xe722_2be5_e4b6_8fb3,
        0,
        X | IPA | WAV,
    ),
    (
        "es",
        "(.(a",
        "_:_:_:_:'a",
        "ˈa",
        30964,
        0xd0e4_cf27_a638_56de,
        0,
        X | IPA | WAV,
    ),
    (
        "es",
        "(!, (a",
        "_:_:_:_:'a",
        "ˈa",
        30964,
        0xd0e4_cf27_a638_56de,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "—’ a",
        "_:_:'eI",
        "ˈeɪ",
        28530,
        0x0791_f834_5682_bcfc,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "—) a",
        "_:_:'eI",
        "ˈeɪ",
        28530,
        0x0791_f834_5682_bcfc,
        0,
        X | IPA | WAV,
    ),
    (
        "en",
        "—-(a",
        "_:_:'eI",
        "ˈeɪ",
        28530,
        0x0791_f834_5682_bcfc,
        0,
        X | IPA | WAV,
    ),
];

#[test]
fn brackets_with_a_clause_mark_between_them_before_any_word_share_one_pause_like_c() {
    assert_rows(CLAUSE_MARK_BETWEEN_BRACKETS_ROWS, |row| row.7);
}
