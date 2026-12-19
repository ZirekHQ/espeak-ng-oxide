// C's `iswpunct` leaves out format characters (`Cf`), and a zero width joiner is not a letter,
// so it ends a word. Expected strings are C `espeak-ng` f0fb11a8 output.

use std::process::Command;

fn spoken(voice: &str, args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_espeak_cli"))
        .env("ESPEAK_DATA_PATH", env!("CARGO_MANIFEST_DIR"))
        .args(["-v", voice, "-q", "-x"])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn a_zero_width_joiner_splits_a_word() {
    assert_eq!(spoken("en", &["cat\u{200d}dog"]), "k'at d'0g\n");
    assert_eq!(spoken("en", &["--punct", "cat\u{200d}dog"]), "k'at d'0g\n");
    assert_eq!(spoken("hi", &["क\u{94d}\u{200d}या"]), "k j'a:\n");
}

#[test]
fn a_format_character_is_not_announced() {
    assert_eq!(spoken("en", &["--punct", "cat\u{200b}dog"]), "k'at d'0g\n");
    assert_eq!(
        spoken("en", &["--punct", "cat \u{200e} dog"]),
        "k'at d'0g\n"
    );
    assert_eq!(spoken("en", &["--punct", "cat\u{fff9}dog"]), "k'at d'0g\n");
    assert_eq!(spoken("en", &["--punct", "\u{200b}"]), "\n");
    assert_eq!(spoken("en", &["--punct", "a\u{200e}."]), "'a#\n");
    assert_eq!(spoken("en", &["--punct", "\u{1}3F\u{200e}"]), "_!\n");
}

#[test]
fn an_interlinear_annotation_mark_is_an_ordinary_space() {
    let text = "cat \u{1}50P\u{fff9}dog";
    assert_eq!(spoken("en", &[text]), "k'at d'0g\n");
}

#[test]
fn malayalam_virama_before_a_joiner_is_a_chillu() {
    assert_eq!(spoken("ml", &["ന\u{d4d}\u{200d}"]), "_'in\n");
    assert_eq!(spoken("ml", &["ന\u{d4d}\u{200d} വന്നു"]), "_'in v'annu\n");
}
