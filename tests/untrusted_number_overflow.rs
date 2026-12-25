// Huge numbers in untrusted text or markup must not overflow (debug builds panic on it).

#[test]
fn long_zero_led_grouped_number_does_not_overflow() {
    let text = format!("0{}", ",000".repeat(12));
    assert!(!espeak_ng::text_to_ipa("en", &text)
        .expect("translate")
        .is_empty());
}

/// C `TranslateNumber_1` returns 0 for a group above `INT_MAX`, which then reads digit by digit.
/// Expected values were recorded from C espeak-ng `f0fb11a8`.
#[test]
fn a_leading_group_above_int_max_reads_digit_by_digit() {
    for (text, expected) in [
        (
            "21474836480000",
            "jˌi6 ja1t sˌeiɜ ca1t sˌeiɜ baaɜt sˌaa7m lu6k seiɜ bˈaaɜt",
        ),
        (
            "30000000000000",
            "sˌaa7m linɡ4 lˌinɡ4 linɡ4 lˌinɡ4 linɡ4 lˌinɡ4 linɡ4 linɡ4 lˈinɡ4",
        ),
    ] {
        let ipa = espeak_ng::text_to_ipa("yue", text).expect("translate");
        assert_eq!(ipa.trim(), expected, "{text}");
    }
}

/// Read as one word, these digits hold more vowels than `set_word_stress` can count.
#[test]
fn a_long_decimal_part_does_not_panic() {
    for lang in ["ar", "om"] {
        let text = format!("3.{}", "4".repeat(71));
        let ipa = espeak_ng::text_to_ipa(lang, &text).expect("translate");
        assert!(!ipa.trim().is_empty(), "{lang}");
    }
}

#[test]
fn huge_signed_prosody_rate_does_not_overflow() {
    let engine = espeak_ng::EspeakNg::new("en").expect("engine");
    let ssml = format!(
        r#"<speak><prosody rate="+{}">hello</prosody></speak>"#,
        "9".repeat(20)
    );
    assert!(engine.synth_markup_clauses(&ssml, None).is_ok());
}

#[test]
fn break_after_huge_prosody_rate_does_not_overflow() {
    let engine = espeak_ng::EspeakNg::new("en").expect("engine");
    let ssml = format!(
        r#"<speak><prosody rate="+{}">one<break time="1s"/>two</prosody></speak>"#,
        "9".repeat(20)
    );
    assert!(engine.synth_markup_clauses(&ssml, None).is_ok());
}
