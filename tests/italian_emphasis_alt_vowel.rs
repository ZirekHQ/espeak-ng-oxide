// C `TranslateWord3` gives an emphasized word stress level 6 before `ApplySpecialAttribute2`,
// which looks for primary stress, so `<emphasis>somma</emphasis>` keeps the `O` the rules chose.
// Values: sample count and FNV-1a 64 of the PCM from C f0fb11a8 `espeak-ng -m -v it -w <file> <text>`.

mod repo_data;

#[path = "common/pcm_cases.rs"]
mod pcm_cases;

#[test]
fn an_emphasized_word_keeps_the_vowel_before_alt2() {
    pcm_cases::check(&[
        (
            &["-m", "-v", "it"],
            "<speak><emphasis>somma</emphasis> è bella</speak>",
            26642,
            0xb627_5433_a079_87f4,
        ),
        (
            &["-m", "-v", "it"],
            "<speak>la <emphasis>somma</emphasis></speak>",
            19903,
            0x0d3c_5037_96ea_7234,
        ),
        (
            &["-m", "-v", "it"],
            "<speak>somma è bella</speak>",
            25524,
            0x9039_a491_4a54_c3e9,
        ),
        (
            &["-m", "-v", "it"],
            "<speak>la somma del</speak>",
            25038,
            0x327b_7a16_8733_2bad,
        ),
        (
            &["-m", "-v", "pt"],
            "<speak><emphasis>sobre</emphasis> o povo</speak>",
            24433,
            0xd926_9430_dbbc_da2e,
        ),
    ]);
}

#[test]
fn a_word_before_an_abbreviation_takes_the_alt2_vowel() {
    pcm_cases::check(&[(
        &["-v", "pt"],
        "a boca dr. Silva",
        34384,
        0xd94f_5dd7_c0a7_8d69,
    )]);
}
