// C's `TranslateClause` gives a bracket's pause to the word after the bracket's own, which keeps
// every glued symbol, and `TranslateWord2` lets that pause take a silent word's embedded flag.

#[path = "common/cli.rs"]
mod cli;
#[path = "common/reader_rows.rs"]
mod reader_rows;
#[path = "common/reader_rows_default.rs"]
mod reader_rows_default;
#[path = "common/scratch.rs"]
mod scratch;

use reader_rows::Row;
use reader_rows_default::assert_reader_rows;

/// Voice, input, then C's `-x` output, PCM byte count and FNV-1a 64 hash.
type Case = (&'static str, &'static str, &'static str, (usize, u64));

#[rustfmt::skip]
const GLUED: &[Case] = &[
    ("en", "\"+a", "pl'Vs_:_: 'eI\n", (42252, 0x8620_aef8_12d3_854b)),
    ("en", "x \"+a", "'Eks pl'Vs_:_: 'eI\n", (53022, 0x7738_e4b9_3d1f_e019)),
    ("en", "x (+a", "'Eks pl'Vs_:_: 'eI\n", (53022, 0x7738_e4b9_3d1f_e019)),
    ("en", "x )+a", "'Eks pl'Vs_:_: 'eI\n", (53022, 0x7738_e4b9_3d1f_e019)),
    ("en", "x (+) b", "'Eks pl'Vs_:_: b'i:\n", (53762, 0x251e_073a_54cd_e696)),
    ("en", "x \"%\" b", "'Eks p3s'Ent_:_: b'i:\n", (59598, 0x6df3_9be6_f752_9300)),
    ("en", "x (++ b", "'Eks pl'Vspl'Vs_:_: b'i:\n", (64118, 0xda0f_e42d_8728_b902)),
    ("en", "\u{2014} %", "_:_:p3s'Ent\n", (40388, 0x17e9_6216_b446_0bef)),
    ("en", "\u{2014} % b", "_:_:p3s'Ent b'i:\n", (50868, 0x9acd_27dd_6fd2_99f3)),
    ("en", "( \u{2014} % b", "_:_:_:_:p3s'Ent b'i:\n", (55716, 0x84f5_e45b_6f60_e9b3)),
    ("de", "x e.g.<\u{2014} $", "_!'Iks _!,e:g'e:\n_:_:dOl'A:\n", (78820, 0xfff2_bc7b_0f85_cf2e)),
    ("en", "x (+'+ b", "'Eks pl'Vs_:_: pl'Vs b'i:\n", (67518, 0x4923_fc19_f307_899f)),
    ("en", "x (+_+ b", "'Eks pl'Vs_:_: pl'Vs b'i:\n", (67518, 0x4923_fc19_f307_899f)),
    ("en", "x ( + b", "'Eks_:_: pl'Vs b'i:\n", (55532, 0xe67e_ea1a_3a35_6cda)),
    ("en", "x (+", "'Eks pl'Vs\n", (40022, 0x46e3_e781_acb7_1e8f)),
];

#[rustfmt::skip]
const EMBEDDED: &[Case] = &[
    ("en", "x (\u{1}2T\u{2022}b", "'Eks_:_: b'i:\n", (42428, 0x11c2_a1a7_38ba_d693)),
    ("en", "x ' \u{1}2T\u{2022} b", "'Eks_:_: b'i:\n", (42428, 0x11c2_a1a7_38ba_d693)),
    ("en", "x - \u{1}2T\u{2022} b", "'Eks_:_: b'i:\n", (42428, 0x11c2_a1a7_38ba_d693)),
    ("en", "x (\u{1}2T-b", "'Eks_:_: b'i:\n", (42428, 0x11c2_a1a7_38ba_d693)),
    ("en", "x (\u{1}2T-(b", "'Eks_:_:_:_: b'i:\n", (47276, 0xf760_8f3d_5d6b_9313)),
    ("en", "x (\u{1}2T-\u{1}2T-b", "'Eks_:_: _| b'i:\n", (44146, 0x215d_8548_bfbc_6343)),
    ("en", "x '-\u{1}2T\u{2022}b", "'Eks_:_: _| b'i:\n", (43838, 0xc7d3_cc40_2d86_35a3)),
    ("en", "x (\u{1}2T\u{2022}\u{1}2T\u{2022}b", "'Eks_:_: _| b'i:\n", (44146, 0x215d_8548_bfbc_6343)),
    ("de", "x -['\u{1}2T-\u{1}2T_)", "_!'Iks_:_: _|\n", (32564, 0x8cc7_914a_b6c1_3153)),
    ("en", "x \u{1}2T)", "'Eks _|\n", (26744, 0xc3b9_e1e1_e94b_148f)),
    ("en", "x \u{1}2T\u{2014}_", "'Eks _|\n", (26744, 0xc3b9_e1e1_e94b_148f)),
    ("en", "x \u{1}2T_\u{2022}b", "'Eks _| b'i:\n", (38990, 0xef75_f5dc_91b5_e723)),
];

#[rustfmt::skip]
const SWITCHED: &[Case] = &[
    ("ar", "\"\\ 10", "(en)b'akslaS(ar)_:_: 'A-'aSar,a\n", (65266, 0x7c2f_f085_d65a_9793)),
    ("ar", "km'\"\\ 10", "(en)k,eI'Em(ar)_:_: (en)b'akslaS(ar)_:_: 'A-'aSar,a\n", (88168, 0x2769_53d9_ec6f_339d)),
    ("ar", "\"\\ w 10", "(en)b'akslaS(ar)_:_: (en)d'Vb@Lj,u:(ar) 'A-'aSar,a\n", (85728, 0x1066_7245_02c1_2dda)),
];

// C's `TranslateWord2` gives a bracket's pause to the next word even when that word is a silent
// bracket. A lone apostrophe or underscore is a blank, not a word, so it takes no pause.
#[rustfmt::skip]
const SILENT_BRACKET_WORD: &[Case] = &[
    ("en", "[ [", "_:_:\n", (18122, 0x1498_f3e9_9b16_0e8d)),
    ("en", "a ( )", "'a#_:_:\n", (26308, 0xc0c4_77a6_c52c_0763)),
    ("en", "a (b) (", "a#_:_: b'i:_:_:\n", (38672, 0x765a_1b07_af9e_8e34)),
    ("en", "a - (", "'a#_:_:\n", (26308, 0xc0c4_77a6_c52c_0763)),
    ("en", "a \" (", "'a#_:_:\n", (26308, 0xc0c4_77a6_c52c_0763)),
    ("en", "a ( ( (", "'a#_:_:_:_:\n", (31156, 0xa44f_db7b_f681_7aa3)),
    ("en", "( ( a ( (", "_:_:_:_:'a#_:_:\n", (36004, 0x5be4_a23e_35c1_dde3)),
    ("en", "a ( \u{ab}", "'a#_:_:\n", (26308, 0xc0c4_77a6_c52c_0763)),
    ("en", "a ( -(", "'a#_:_:\n", (26308, 0xc0c4_77a6_c52c_0763)),
    ("en", "a ((", "'a#\n", (21460, 0x0472_95be_f0f3_0246)),
    ("en", "a ( '", "'a#\n", (21460, 0x0472_95be_f0f3_0246)),
    ("en", "a ( _", "'a#\n", (21460, 0x0472_95be_f0f3_0246)),
];

// C's `TranslateClause` keeps a dash glued to a word in the next bracket's word, and gives the
// word after it the longer of that bracket's pause and the apostrophe's.
#[rustfmt::skip]
const DASH_BRACKET_WORD: &[Case] = &[
    ("en", "a-\u{ab} '\u{ff5b}", "'eI_:_:\n", (28530, 0x6449_1850_622b_5c1d)),
    ("en", "a-( '(", "'eI_:_:\n", (28530, 0x6449_1850_622b_5c1d)),
    ("ru", "a-\u{ab} '\u{ff5b}", "(en)'eI(ru)_:_:\n", (29118, 0x4050_fac9_a8dd_d76e)),
    ("ru", "a-\u{ab} '\u{ff5b} b", "(en)'eI(ru)_:_: (en)b'i:(ru)\n", (40206, 0xb02b_b553_def0_6154)),
];

#[test]
fn a_bracket_glued_to_a_dash_shares_its_pause_with_an_apostrophe() {
    assert_cases(DASH_BRACKET_WORD);
}

// C's `TranslateClause` reads `_` as a blank, so `pre_pause` still holds the earlier mark's pause.
#[rustfmt::skip]
const UNDERSCORE_BEFORE_QUOTE: &[Case] = &[
    ("en", "b - _'\u{ab}", "b'i:_:_:\n", (29840, 0x0852_680d_2853_570f)),
    ("en", "b - _'(", "b'i:_:_:\n", (29840, 0x0852_680d_2853_570f)),
    ("en", "b - _'b", "b'i:_:_: b'i:\n", (37940, 0xc692_9f97_35de_8a99)),
    ("en", "b '_'b", "b'i:_:_: b'i:\n", (37940, 0xc692_9f97_35de_8a99)),
    ("en", "b -- _ 'b", "b'i:_:_: b'i:\n", (37940, 0xc692_9f97_35de_8a99)),
];

#[test]
fn an_underscore_keeps_the_pauses_around_it_from_adding_up() {
    assert_cases(UNDERSCORE_BEFORE_QUOTE);
}

#[test]
fn a_brackets_pause_goes_to_a_silent_bracket_word_after_it() {
    assert_cases(SILENT_BRACKET_WORD);
}

// C's `espeak_Synth` audio with `espeakENDPAUSE` and without `espeakPHONEMES`, where `[[` is text.
#[test]
fn a_bracket_word_after_a_bracket_pauses_without_phoneme_input() {
    assert_reader_rows(&[Row {
        voice: "en",
        input: ".[ [[[,",
        wav: Some((18122, 0x1498_f3e9_9b16_0e8d)),
        ..Row::default()
    }]);
}

#[test]
fn a_brackets_pause_follows_the_switch_back_of_a_glued_symbol() {
    assert_cases(SWITCHED);
}

// `espeak-ng -v am --punct -m -w` leaves the switch open across an announced bracket.
#[test]
fn an_announced_brackets_pause_leaves_the_switch_open() {
    let dir = scratch::Scratch::new();
    let path = dir.join("out.wav");
    let status = cli::espeak_cli()
        .args(["-v", "am", "--punct", "-m", "-w"])
        .arg(&path)
        .arg("\u{201e}\u{c}U")
        .status()
        .expect("run");
    assert!(status.success());
    let wav = std::fs::read(&path).expect("wav");
    let pcm = &wav[44..];
    assert_eq!(
        (pcm.len(), reader_rows::fnv1a(pcm)),
        (52642, 0xf6ea_a053_4c76_b014)
    );
}

fn assert_cases(cases: &[Case]) {
    let rows: Vec<Row> = cases
        .iter()
        .map(|&(voice, input, x, wav)| Row {
            voice,
            input,
            x: Some(x),
            wav: Some(wav),
            ..Row::default()
        })
        .collect();
    assert_reader_rows(&rows);
}

// C's `GetTranslatedPhonemeString` writes nothing for a very short pause that ends its clause.
/// Voice, input, then C's `-x` and `--ipa` output.
const LONE_PAUSE: &[(&str, &str, &str, &str)] = &[
    (
        "en",
        "\u{b7}\u{1}Y\u{bb}\n...e",
        "_|\n'i:\n",
        "\n\u{2c8}i\u{2d0}\n",
    ),
    (
        "en",
        "\u{1}Y\u{3011}\n...e",
        "_|\n'i:\n",
        "\n\u{2c8}i\u{2d0}\n",
    ),
    ("en", ".\n-\u{1}P\u{201d}.", "\n_|\n", "\n\n"),
    ("en", ".\n-\u{1}P\u{3011}.", "\n_|\n", "\n\n"),
];

#[test]
fn a_clause_that_is_only_a_carrying_pause_prints_an_empty_ipa_line() {
    let rows: Vec<Row> = LONE_PAUSE
        .iter()
        .map(|&(voice, input, x, ipa)| Row {
            voice,
            input,
            x: Some(x),
            ipa: Some(ipa),
            ..Row::default()
        })
        .collect();
    assert_reader_rows(&rows);
}

// C's `TranslateClause` keeps a mark and a bracket in one word across a no-break space.
#[test]
fn a_no_break_space_keeps_a_mark_and_a_bracket_in_one_word() {
    let inputs: [(&str, &str, &[&str]); 6] = [
        ("da", "\u{2014}\u{202f}\u{ff5b}", &["--punct=()"]),
        ("da", "\u{2014}\u{202f}\u{200b}\u{ff5b}", &["--punct=()"]),
        ("en", "\u{201d}\u{3015}\u{202f}>", &[]),
        ("nb", "\u{201a}(\u{202f}\u{bb}", &[]),
        ("da", "\u{ff1b}\u{201c}\u{a0}\u{300b}", &[]),
        ("ur", "]\u{a0}\u{3008}`", &[]),
    ];
    let dir = scratch::Scratch::new();
    let path = dir.join("out.wav");
    for (voice, input, args) in inputs {
        let status = cli::espeak_cli()
            .args(["-v", voice])
            .args(args)
            .arg("-w")
            .arg(&path)
            .arg(input)
            .status()
            .expect("run");
        assert!(status.success());
        let wav = std::fs::read(&path).expect("wav");
        let pcm = &wav[44..];
        assert_eq!(
            (pcm.len(), reader_rows::fnv1a(pcm)),
            (13274, 0xc3bc_f1d6_f6c0_0dcd),
            "{voice} {input:?}"
        );
    }
}

// An apostrophe after a no-break space stays a word of its own, as it does after a blank.
#[test]
fn a_no_break_space_before_an_apostrophe_separates_words() {
    let output = cli::espeak_cli()
        .args(["-v", "en", "-s", "319", "-q", "-x"])
        .arg("\u{300a}\u{202f}\u{b4}\u{ba4}")
        .output()
        .expect("run");
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "_:_:_:t'amI2l(ta)t'V(en)"
    );
}

// C keeps marks around a no-break space in one word after letters too. `tr` reads a backtick
// as an apostrophe, which separates them.
#[test]
fn a_no_break_space_joins_marks_that_follow_a_word() {
    for (voice, input, want) in [
        ("en", "a(\u{202f}\u{bb}", "'a#"),
        ("en", "a`\u{202f}\u{300a}", "'a#"),
        ("tr", "a(\u{202f}\u{bb}", "'a"),
        ("tr", "a`\u{202f}\u{300a}", "'a_:_:"),
    ] {
        let output = cli::espeak_cli()
            .args(["-v", voice, "-q", "-x"])
            .arg(input)
            .output()
            .expect("run");
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            want,
            "{voice} {input:?}"
        );
    }
}

#[test]
fn a_brackets_pause_follows_the_symbols_glued_to_it() {
    assert_cases(GLUED);
}

#[test]
fn a_pre_paused_silent_word_adds_no_carrying_pause() {
    assert_cases(EMBEDDED);
}

// C's `TranslateRules` reads a run of Devanagari digits one by one, with a pause after every second.
const UNREAD_DIGITS: &[Case] = &[
    ("de", "१२-x", "_!'Iks\n", (27572, 0x9ba7_fd03_0a52_b8c6)),
    ("nl", "१२-x", "_!'Iks\n", (28078, 0x0d5f_0b1d_4e2c_9dd3)),
    ("fr", "१२-x", "_!'iks\n", (27410, 0xcc23_9445_a931_97e1)),
    (
        "de",
        "a १२-x",
        "_!'A: _!'Iks\n",
        (38264, 0xf2f2_a2bc_38f2_42ee),
    ),
    ("de", "१२", "_!\n", (14376, 0xffc6_0e88_534a_bc45)),
    ("en", "१२ b", "_! b'i:\n", (25742, 0xa608_369c_445f_31e5)),
    ("it", "१२३-b", "_!b'i\n", (24824, 0xbc01_093d_56fa_3ba2)),
    ("fr", "a १२ b", "a _! b'e\n", (26500, 0xa2bb_7826_271d_fe3f)),
    ("de", "१२३४", "_!_!\n", (15478, 0x2797_e908_628b_e3fd)),
    ("en", "१२-12", "_! tw'Elv\n", (34612, 0xee3a_b467_24dd_665b)),
    (
        "de",
        "x-१२-y",
        "_!'Iks _!'ypsIl,On\n",
        (49944, 0x833c_ffb3_8443_bb84),
    ),
    ("en", "१२%", "_!p3s'Ent\n", (36642, 0xc4de_6c35_3485_0167)),
    (
        "en",
        "१२+a x",
        "_!pl'Vs a# 'Eks\n",
        (43774, 0x4a9a_30cc_5b6b_1fb0),
    ),
    (
        "en",
        "१२-a x",
        "_!'eI 'Eks\n",
        (33960, 0x1725_6eb8_0d71_f83b),
    ),
    (
        "en",
        "१२,a x",
        "_! a# 'Eks\n",
        (31260, 0x5396_82b0_70e4_5c7e),
    ),
    ("de", "٣٤-x", "'Iks\n", (26470, 0x9bdd_0d8c_1874_a24e)),
];

#[test]
fn a_run_of_unread_devanagari_digits_keeps_its_pauses() {
    assert_cases(UNREAD_DIGITS);
}

#[rustfmt::skip]
const UNREAD_DIGIT_NEIGHBOURS: &[Case] = &[
    ("de", "१२&", "_!'Unt\n", (26506, 0xc5d9_d671_ec18_3927)),
    ("de", "१२३४&", "_!_!'Unt\n", (27608, 0xd07e_2a67_770d_68ff)),
    ("de", "१२-&", "_!'Unt\n", (26506, 0xc5d9_d671_ec18_3927)),
    ("de", "१२,&", "_!'Unt\n", (26506, 0xc5d9_d671_ec18_3927)),
    ("de", "१२&a", "_!'Unt _!'A:\n", (38094, 0x53cb_fe75_1c74_6818)),
    ("de", "१२-st", "_!,Est'e:\n", (31998, 0x2252_83c2_6c2f_e3fb)),
    ("de", "१२३४-x", "_!_!'Iks\n", (28674, 0x6ea6_4cc2_cb9e_36fe)),
    ("de", "१२ , st", "_!\n_!,Est'e:\n", (39714, 0x128b_25da_1fbb_36eb)),
    ("de", "१२-,st", "_! _!,Est'e:\n", (33100, 0xd4bc_3b41_f2a4_04b3)),
    ("de", "१२st", "_! _!,Est'e:\n", (33100, 0xd4bc_3b41_f2a4_04b3)),
    ("en", "१२-१२", "_!_!\n", (15478, 0x2797_e908_628b_e3fd)),
    ("en", "१२,१२", "_!_!\n", (15478, 0x2797_e908_628b_e3fd)),
];

#[test]
fn a_word_next_to_an_unread_digit_run_pauses_like_c() {
    assert_cases(UNREAD_DIGIT_NEIGHBOURS);
}
