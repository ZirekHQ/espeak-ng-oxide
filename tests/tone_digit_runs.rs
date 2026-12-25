// Values from upstream espeak-ng master (f0fb11a8), `espeak-ng -q -x -v <lang>`.

fn cli(lang: &str, text: &str) -> String {
    let data = concat!(env!("CARGO_MANIFEST_DIR"), "/espeak-ng-data");
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_espeak_cli"))
        .args(["-q", "-x", "-v", lang, "--", text])
        .env("ESPEAK_DATA_PATH", data)
        .output()
        .expect("run cli");
    assert!(out.status.success(), "{lang} {text:?}: cli failed");
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .replace('\n', "|")
}

fn cases(lang: &str, rows: &[(&str, &str)]) {
    for (text, want) in rows {
        assert_eq!(&cli(lang, text), want, "{lang} {text:?}");
    }
}

#[test]
fn a_digit_run_after_letters_is_a_number_in_cmn() {
    cases(
        "zh",
        &[
            ("B12", "(en)b'i:55(cmn)_| s.i.35_|'@r51_|"),
            ("ab12", "(en)'a55b(cmn)_| s.i.35_|'@r51_|"),
            (
                "abc123def",
                "(en),eI55b,i:55s'i:55(cmn)_| j,i55pai21_|_| ,@r51s.i.35_|s'a55n_| (en)dE22f(cmn)_|",
            ),
            (
                "\\x01B",
                "(en)b'a55ksla55S_| 'E55ks(cmn)_| li35N_| j'i55_| (en)bi:22(cmn)_|",
            ),
            (
                "a1234",
                "(en)'eI55(cmn)_| ji55_| tS;h'iE55n_|_| @r51pai21_|_| s'a55ns.i.35_|s,i[51_|",
            ),
        ],
    );
}

#[test]
fn a_digit_run_after_letters_is_a_number_in_yue() {
    cases(
        "yue",
        &[
            ("B12", "(en)b'i:1(yue)_| sa6p_| j'i6_|"),
            (
                "abc123def",
                "(en),eI1b,i:1s'i:1(yue)_| j,a1t_| baa3k_| j,i6sa6p_| s'aa7m_| (en)d'E1f(yue)_|",
            ),
        ],
    );
}

#[test]
fn a_single_digit_after_letters_stays_a_tone() {
    cases(
        "zh",
        &[
            ("ni3hao3", "ni35X'Au214_|"),
            ("a1 b", "'A55_| (en)bi:22(cmn)_|"),
        ],
    );
}
