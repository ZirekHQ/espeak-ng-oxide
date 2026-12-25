// Values from upstream espeak-ng master (f0fb11a8), `espeak-ng -q -x -v <lang>`.
// C `TranslateWord3` spells a switched one-letter word unless the next word starts with
// a letter of the same alphabet.

fn cli(lang: &str, text: &str) -> String {
    let data = concat!(env!("CARGO_MANIFEST_DIR"), "/espeak-ng-data");
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_espeak_cli"))
        .args(["-q", "-x", "-v", lang, "--", text])
        .env("ESPEAK_DATA_PATH", data)
        .output()
        .expect("run cli");
    assert!(out.status.success(), "{lang} {text:?}: {out:?}");
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .replace('\n', "|")
}

fn cases(rows: &[(&str, &str, &str)]) {
    let failures: Vec<String> = rows
        .iter()
        .filter_map(|(lang, text, want)| {
            let got = cli(lang, text);
            (got != *want).then(|| format!("{lang} {text:?}: got {got:?}, C says {want:?}"))
        })
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_letter_before_a_word_of_its_alphabet_is_read_as_a_word() {
    cases(&[
        ("mn", "a a", "(en)a#_| 'eI(mn)_|"),
        ("mn", "a b", "(en)a#_| b'i:(mn)_|"),
        ("mn", "A B", "(en)a#_| b'i:(mn)_|"),
        ("mn", "cat a cat", "(en)k'at_| a#_| k'at(mn)_|"),
        ("yue", "a a", "(en)a#1_| 'eI1(yue)_|"),
        ("cmn", "a b c", "(en)a#55_| b'i:55_| s'i:55(cmn)_|"),
        ("ka", "a b", "(en)a# b'i:(ka)"),
        ("hi", "a b", "(en)a# b'i:(hi)"),
    ]);
}

#[test]
fn a_letter_before_a_hyphen_is_spelled() {
    cases(&[
        ("ru", "a-bbb", "(en)'eIb,i:b,i:b'i:(ru)"),
        ("el", "A-Team", "(en)'eIt'i:m(el)"),
        ("he", "a-b", "(en)'eIb'i:(he)"),
        ("cmn", "a-the", "(en)'eI55D@55(cmn)_|"),
    ]);
}

#[test]
fn letters_of_a_split_word_are_spelled() {
    cases(&[(
        "he",
        "ﬁab",
        "l'et@_|'ef_|b'i:_|'efes_|aX'at_: (en)'eI b'i:(he)",
    )]);
}

#[test]
fn a_letter_before_anything_else_is_spelled() {
    cases(&[
        ("mn", "a", "(en)'eI(mn)_|"),
        ("mn", "a 1", "(en)'eI(mn)_| n'eg_|"),
        ("mn", "a сайн", "(en)'eI(mn)_| s'aIN_|"),
        ("mn", "a, b", "(en)'eI(mn)_||(en)b'i:(mn)_|"),
    ]);
}

#[test]
fn a_letter_after_a_devanagari_digit_the_voice_does_not_read_is_spelled() {
    cases(&[
        ("ko", ".१a x", "(en)'eI 'Eks(ko)"),
        ("ko", "0.१a x", "j'@N_! (en)'eI 'Eks(ko)"),
        ("bn", "0.,५a x", "S'unjO (en)'eI 'Eks(bn)"),
        ("bn", ",,१a x", "(en)'eI 'Eks(bn)"),
        ("ru", ".१ a x", "(en)'eI 'Eks(ru)"),
        ("ko", "5 a x", "'o_! (en)a# 'Eks(ko)"),
    ]);
}

#[test]
fn a_dropped_dot_hides_the_digit_from_the_next_word() {
    cases(&[
        ("ko", ".१. a x", "(en)a# 'Eks(ko)"),
        ("ko", "0.१. a x", "j'@N_! (en)a# 'Eks(ko)"),
        ("bn", "0.,५. a x", "S'unjO (en)a# 'Eks(bn)"),
        ("ru", ".१. a x", "(en)a 'Eks(ru)"),
        ("te", "५.५. am", "(en)'am(te)"),
        ("te", "५.५ am", "(en),eI'Em(te)"),
    ]);
}
