//! C's `SpeakIndividualLetters` respelling of a word the other language abandons: where the
//! word end falls around each letter's pause.  Expected values come from C `espeak-ng` f0fb11a8.

#[path = "common/cli.rs"]
mod cli;

const SPELLED: &str = "_:(en)bENg'A:li(lv)'akar_: (en)A@m'i:ni@n(lv)'a:";

fn lv_x(input: &str) -> String {
    let out = cli::espeak_cli()
        .args(["-q", "-x", "-v", "lv", "--", input])
        .output()
        .expect("run espeak_cli");
    assert!(out.status.success(), "{input:?}: {}", out.status);
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn the_first_letter_has_no_word_end_after_its_pause() {
    assert_eq!(lv_x("াա"), format!("{SPELLED}\n"));
    assert_eq!(lv_x("ab াա"), format!("'ab {SPELLED}\n"));
}

#[test]
fn a_second_spelled_word_has_the_word_end_after_its_pause() {
    let second = SPELLED.replacen("_:(en)", "_: (en)", 1);
    assert_eq!(lv_x("াա াա"), format!("{SPELLED}{second}\n"));
}
