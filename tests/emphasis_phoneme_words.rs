// C's `TranslateWord2` does not translate a word written as phonemes (`FLAG_PHONEMES`), so it
// gets no emphasis. Expected strings are C `espeak-ng` f0fb11a8 output.

use std::process::Command;

fn spoken(args: &[&str]) -> String {
    let o = Command::new(env!("CARGO_BIN_EXE_espeak_cli"))
        .env("ESPEAK_DATA_PATH", env!("CARGO_MANIFEST_DIR"))
        .args(["-v", "en", "-q", "-x"])
        .args(args)
        .output()
        .expect("spawn");
    assert_eq!(o.status.code(), Some(0));
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn an_announced_name_gets_no_emphasis_pause() {
    assert_eq!(spoken(&["--punct", "\u{1}3F$"]), "d'0l3\n");
}

#[test]
fn a_format_character_under_punct_keeps_the_emphasis_pause() {
    assert_eq!(spoken(&["--punct", "\u{1}3F\u{200b}~"]), "_!t'Ild@\n");
    assert_eq!(spoken(&["--punct", "\u{1}3F\u{200d}~"]), "_!t'Ild@\n");
}

#[test]
fn inline_phonemes_get_no_emphasis() {
    assert_eq!(spoken(&["\u{1}4F [[k'at]]"]), "k'at\n");
    assert_eq!(spoken(&["[[k'at]] \u{1}4F [[d'0g]]"]), "k'at d'0g\n");
    assert_eq!(spoken(&["dog \u{1}4F [[k@t]]"]), "d'0g k@t\n");
}

#[test]
fn a_text_word_after_the_command_keeps_the_emphasis_pause() {
    assert_eq!(spoken(&["\u{1}3F dog"]), "_!d'0g\n");
}
