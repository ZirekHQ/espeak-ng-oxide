// `--punct` announces clause punctuation as C does: a non-empty clause ends first, the name is a clause of its own, and a mark that ends the text is lost.

use std::process::Command;

fn spoken(args: &[&str]) -> String {
    let o = Command::new(env!("CARGO_BIN_EXE_espeak_cli"))
        .env("ESPEAK_DATA_PATH", env!("CARGO_MANIFEST_DIR"))
        .arg("-q")
        .args(args)
        .output()
        .expect("spawn");
    assert_eq!(o.status.code(), Some(0));
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn bare_punct_names_every_clause_mark_on_its_own_line() {
    assert_eq!(
        spoken(&["--punct", "-x", "Hello, world."]),
        "h@l'oU\nk'0m@\nw'3:ld\n"
    );
}

#[test]
fn ipa_output_breaks_the_same_way() {
    assert_eq!(
        spoken(&["--punct", "--ipa", "Hello, world."]),
        "həlˈəʊ\nkˈɒmə\nwˈɜːld\n"
    );
}

#[test]
fn a_listed_mark_in_the_middle_of_the_text_is_announced() {
    let want = "h@l'oU\nk'0m@\nw'3:ld\nd'0t\nf'u:\n";
    assert_eq!(spoken(&["--punct=,.", "-x", "Hello, world. Foo"]), want);
}

#[test]
fn only_listed_marks_are_announced() {
    assert_eq!(spoken(&["--punct=,", "-x", "a, b"]), "'eI\nk'0m@\nb'i:\n");
    assert_eq!(
        spoken(&["--punct=", "-x", "hello, world."]),
        "h@l'oU\nw'3:ld\n"
    );
}

#[test]
fn a_period_before_a_lower_case_word_still_ends_the_clause() {
    assert_eq!(spoken(&["--punct", "-x", "one. two"]), "w'0n\nd'0t\nt'u:\n");
}

#[test]
fn other_marks_use_their_own_names() {
    let want = "w'0n\n,Ekskl@m'eIS@n\nt'u:\n";
    assert_eq!(spoken(&["--punct", "-x", "one! two"]), want);
    assert_eq!(
        spoken(&["--punct", "-x", "one; two"]),
        "w'0n\ns,EmIk'oUl@n\nt'u:\n"
    );
}

/// The name of `$` ends in the phoneme `3`, which C reads as the hour before `:12`.
#[test]
fn a_name_that_ends_in_a_digit_joins_the_minutes_like_c() {
    let punct = |text| spoken(&["-m", "--punct=$", "-x", text]);
    assert_eq!(punct("$:12"), "d'0l3 tw'Elv\n");
    assert_eq!(punct("a $ :12"), "a# d'0l3 tw'Elv\n");
    assert_eq!(punct("$:5"), "d'0l3 k'oUl@n f'aIv\n");
}

#[test]
fn a_non_ascii_listed_mark_is_not_named() {
    assert_eq!(
        spoken(&["-v", "ur", "-m", "--punct=\u{2026}", "-x", "\u{2026} a"]),
        "(en)'eI(ur)\n"
    );
}

/// C `TranslateClause` reads `?` between two letters as an apostrophe only outside phoneme text.
#[test]
fn a_question_mark_in_phoneme_text_stays_a_phoneme() {
    assert_eq!(spoken(&["-x", "[[a?a]] don?t"]), "a?a d'oUnt\n");
    assert_eq!(spoken(&["-x", "[[o?o]] [[da?da]]"]), "o?o da?d'a\n");
}

/// C `MakePhonemeList` starts no word at a `sourceix` of 0, which an announced name that is
/// the whole clause has.
#[test]
fn a_name_that_is_the_whole_clause_starts_no_word() {
    let named = |voice, mark| spoken(&["-v", voice, "--punct", "-x", mark]);
    assert_eq!(named("fr", "!"), "pwE~dEksklamasj'O~\n");
    assert_eq!(named("fr", ":"), "d'Ypw'E~\n");
    assert_eq!(named("ru", ","), "zapit'Aja\n");
    assert_eq!(named("ru", "!"), "vV#skl;its'At;ilnyjzn'Ak\n");
}

/// C `MakePhonemeList` starts the clause at the first phoneme with a nonzero `sourceix`. An
/// internal `||` gives the next phoneme `sourceix` 1, so in a run of sourceless symbol names the
/// clause starts after the first `||` inside a name, not at the next name.
#[test]
fn a_symbol_run_starts_the_clause_at_the_first_break_inside_a_name() {
    let named = |voice, text| spoken(&["-v", voice, "--punct", "-x", "--", text]);
    assert_eq!(named("fr", "/:/"), "barobl'ikd'Ypw'E~barobl'ik\n");
    assert_eq!(named("fr", "/;/"), "barobl'ikpwE~virg'ylbarobl'ik\n");
    assert_eq!(
        named("fr", "/:/:/"),
        "barobl'ikd'Ypw'E~barobl'ikd'Y pw'E~barobl'ik\n"
    );
    assert_eq!(named("en", "/:/"), "sl'aSk'oUl@nsl'aS\n");
    assert_eq!(named("en", "a != b"), "a# ,Ekskl@m'eIS@n 'i:kw@Lz b'i:\n");
}

/// C `TranslateWord2` speaks the English fallback of `LookupCharName` as words of its own,
/// each inside a switch to `en`, and `MakePhonemeList` keeps only the last of two adjacent
/// language switches.
#[test]
fn an_english_name_is_switched_to_and_back_as_words_of_their_own() {
    let named = |voice, text| spoken(&["-v", voice, "--punct", "-x", "--", text]);
    assert_eq!(named("fr", "..."), "(en)Il'IpsIs(fr)\n");
    assert_eq!(named("ru", "-"), "(en) h'aIf@n (ru)\n");
    assert_eq!(named("ru", "--"), "(en) h,aIf@n h'aIf@n (ru)\n");
    assert_eq!(named("cmn", "?"), "(en)kw'E55stS@55n(cmn)_|\n");
    assert_eq!(
        named("cmn", "--"),
        "(en)_| h,aI55f@55n_| h,aI55f@55n_| (cmn)_|\n"
    );
}

/// C `MakePhonemeList` keeps a switch that two pauses part from the next one.
#[test]
fn a_switch_stays_across_the_pauses_of_a_name() {
    let out = spoken(&["-v", "ru", "--punct", "-x", "--", "hello -- world"]);
    assert!(out.ends_with("(ru)_:_: (en)w'3:ld(ru)\n"), "{out}");
}

/// C `MakePhonemeList` drops the switch behind a name when a switch to a third table follows.
#[test]
fn a_name_switches_straight_to_the_next_table() {
    let out = spoken(&["-v", "el", "--punct=;:", "-x", "--", ":\u{bae}\u{bbf}"]);
    assert!(out.contains("(en) k'oUl@n (ta)"), "{out}");
    assert!(out.ends_with("m'i(el)\n"), "{out}");
    assert!(!out.contains("(el) (ta)"), "{out}");
}

/// C `CalcPitches` leaves phoneme text unstressed when a word of the text follows it.
#[test]
fn a_word_after_phoneme_text_keeps_the_tonic_off_it() {
    assert!(spoken(&["-x", "[[_^_de a b]] house"]).starts_with("(de) a "));
}

/// C takes the switch's `sourceix` from its own word, not from an empty word before it.
#[test]
fn a_name_after_an_empty_word_starts_no_word() {
    let text = "\u{ff5b}\u{202f}\u{2025}";
    let out = spoken(&["-v", "fi", "--punct", "-m", "-x", "--", text]);
    assert_eq!(out, "(en)t'u:d0ts(fi)\n");
}

/// C translates a `[[ ]]` word apart, so the `$brk` pause after it is not its bracket's.
#[test]
fn a_brk_pause_after_a_phoneme_word_keeps_its_own_break() {
    let text = "\u{2018}\u{ff08}I\u{e31}";
    let out = spoken(&["-v", "cs", "--punct", "-x", "--", text]);
    assert!(out.contains("_:_! i "), "{out}");
}

/// C `TranslateWord2` gives each word of an English name its own `sourceix`, which can be 0.
#[test]
fn a_name_word_without_a_source_starts_no_word() {
    let named = |text| spoken(&["-v", "es", "--punct", "-x", "--", text]);
    assert_eq!(named("\u{1}~"), "(en)t'Ild@(es)\n");
    assert_eq!(named("~~"), "(en)t'Ild@t'Ild@(es)\n");
    assert!(named("\u{2018}~").ends_with("t'Ild@(es)\n"));
}

#[test]
/// Guards against regression; the behaviour already held before the punct fix.
fn without_the_option_marks_are_not_named() {
    assert_eq!(spoken(&["-x", "one, two"]), "w'0n\nt'u:\n");
}
