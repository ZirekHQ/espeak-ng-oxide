// `-g` word gaps and lengtheners around a `_^_` switch inside `[[ ]]` input, and the pause of a
// no-break space after an embedded command. Expected values are C (f0fb11a8) `espeak-ng -q -x`
// output: C `MakePhonemeList` puts the gap before the end-word code, and a leading lengthener in
// a span with no sound of its own (here after a redundant switch) lengthens the earlier sound.

#[path = "common/cli.rs"]
mod cli;
mod repo_data;

fn run(args: &[&str], text: &str) -> String {
    let out = cli::espeak_cli()
        .args(args)
        .arg(text)
        .output()
        .expect("run");
    assert!(out.status.success());
    String::from_utf8(out.stdout)
        .expect("utf8")
        .trim()
        .to_string()
}

fn has_data() -> bool {
    repo_data::load(|dir| std::fs::metadata(dir.join("de_dict"))).is_some()
}

#[test]
fn a_word_gap_follows_each_word_after_a_switch() {
    if !has_data() {
        return;
    }
    let x = |t| run(&["-g", "10", "-q", "-x"], t);
    assert_eq!(x("[[ _^_de h a ]]"), "(de)_ h_ 'a_");
    assert_eq!(x("[[ _^_en h ]]"), "h_");
    assert_eq!(x("[[ _^_de h ]]"), "(de)_ h_");
    assert_eq!(x("[[ _^_en a : b ]]"), "'a:_ b_");
}

#[test]
fn a_lengthener_after_a_redundant_switch_lengthens_the_earlier_sound() {
    assert_eq!(run(&["-q", "-x"], "[[ a ]] [[ : _^_en b ]]"), "'a: b");
}

#[test]
fn a_later_span_is_decoded_under_the_table_a_switch_left_in_force() {
    if !has_data() {
        return;
    }
    let x = |t| run(&["-v", "en", "-q", "-x"], t);
    assert_eq!(x("[[ _^_fr a ]] [[ i: ]]"), "(fr) a 'i:");
    assert_eq!(x("[[ _^_fr a ]] [[ _^_en i: ]]"), "(fr) a (en) 'i:");
    assert_eq!(x("[[ _^_fr a ]] [[ _^_fr i: ]]"), "(fr) a 'i:");
}

#[test]
fn a_span_after_text_in_the_voice_table_switches_back_to_the_carried_table() {
    if !has_data() {
        return;
    }
    let x = |t| run(&["-v", "de", "-q", "-x"], t);
    assert_eq!(x("[[ _^_fr a ]] Hallo [[ i: ]]"), "(fr) a h'alO i:");
    assert_eq!(x("[[ _^_fr a ]] x [[ i: ]]"), "(fr) a _!'yks i:");
}

#[test]
fn a_no_break_space_after_a_command_keeps_its_pause() {
    assert_eq!(
        run(&["-q", "-x"], "hello\u{1}175S\u{a0} world\u{1}0Y"),
        "h@l'oU _| w'3:ld"
    );
}
