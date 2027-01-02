// tests/c_switch_edges.rs
//
// Switches that C reuses or replaces, marks and pauses without a sound, stress that a mark leaves
// pending or a symbol takes, and the word that an unknown `_^_name` switch repeats. Each line of
// `fixtures/c_switch_edges.tsv` holds a group, voice, `-g`, input, `-x` output, PCM byte count and
// FNV-1a 64 hash, as C espeak-ng at f0fb11a8 produces them for `-m`. A `?` for the `-x` output
// marks a row whose text still differs from C.

#[path = "common/c_fields.rs"]
mod c_fields;

use c_fields::{differing_fields, Expected};

const ROWS: &str = include_str!("fixtures/c_switch_edges.tsv");

fn assert_group(group: &str) {
    let rows: Vec<&str> = ROWS
        .lines()
        .filter_map(|line| line.strip_prefix(group)?.strip_prefix('\t'))
        .collect();
    assert!(!rows.is_empty(), "no rows for {group}");
    let differing: Vec<String> = rows.into_iter().flat_map(differences).collect();
    assert!(differing.is_empty(), "differs from C: {differing:#?}");
}

fn differences(row: &str) -> Vec<String> {
    let fields: Vec<&str> = row.split('\t').collect();
    let [voice, gap, input, x, bytes, hash] = fields[..] else {
        panic!("malformed row {row:?}");
    };
    let x = x.replace("\\n", "\n");
    let want = Expected {
        x: Some(x.as_str()).filter(|&x| x != "?"),
        ipa: None,
        wav: Some((
            bytes.parse().expect("byte count"),
            u64::from_str_radix(hash, 16).expect("hash"),
        )),
        events: None,
    };
    differing_fields(&["-v", voice, "-m", "-g", gap], voice, input, &want)
        .into_iter()
        .map(|field| format!("{field} {voice} -g {gap} {input:?}"))
        .collect()
}

#[test]
fn an_unknown_switch_repeats_the_last_digit_group_like_c() {
    assert_group("last_word_of_numbers");
}

#[test]
fn a_silent_mark_clears_or_keeps_the_last_word_like_c() {
    assert_group("last_word_of_marks");
}

#[test]
fn a_switched_word_reuses_a_dropped_switch_like_c() {
    assert_group("reused_dropped_switch");
}

#[test]
fn a_switched_word_reuses_a_typed_switch_like_c() {
    assert_group("reused_typed_switch");
}

#[test]
fn a_reused_switch_to_the_table_in_force_is_dropped_like_c() {
    assert_group("repeated_reused_switch");
}

#[test]
fn a_later_typed_switch_replaces_the_one_before_like_c() {
    assert_group("replaced_typed_switch");
}

#[test]
fn a_length_mark_on_a_bracket_pause_starts_no_word_like_c() {
    assert_group("length_mark_on_a_bracket_pause");
}

#[test]
fn a_hyphen_passes_a_command_that_waits_for_a_word_like_c() {
    assert_group("hyphen_before_a_waiting_command");
}

#[test]
fn a_syllabic_mark_that_opens_a_word_unstresses_the_consonant_like_c() {
    assert_group("unstressed_syllabic_behind_a_break");
}

#[test]
fn a_hyphen_between_blanks_and_tags_is_no_word_like_c() {
    assert_group("hyphens_between_blanks_and_tags");
}

#[test]
fn a_mark_behind_a_dropped_switch_keeps_its_place_like_c() {
    assert_group("stress_marks_behind_dropped_switches");
}

#[test]
fn a_foreign_word_hyphened_to_a_typed_switch_ends_like_c() {
    assert_group("foreign_words_hyphened_to_typed_switches");
}

#[test]
fn hyphens_between_empty_switches_pause_like_c() {
    assert_group("pauses_of_empty_switches");
}

#[test]
fn marks_behind_a_deleted_sound_read_like_c() {
    assert_group("deleted_sounds");
}

#[test]
fn a_stressed_syllabic_mark_at_a_switch_reads_like_c() {
    assert_group("syllabic_marks_at_a_switch");
}

#[test]
fn a_stressed_syllabic_mark_without_a_sound_takes_the_tonic_like_c() {
    assert_group("syllabic_marks_without_a_sound");
}

#[test]
fn a_hyphen_behind_a_spaced_hyphen_takes_the_word_gap_like_c() {
    assert_group("hyphens_with_a_gap");
}

#[test]
fn a_switched_word_joined_to_a_silent_ordinal_ending_takes_no_gap_like_c() {
    assert_group("switched_word_joined_to_a_silent_ordinal_ending");
}

#[test]
fn a_word_joined_by_a_hyphen_takes_no_dictionary_pause_like_c() {
    assert_group("word_joined_by_a_hyphen_takes_no_dictionary_pause");
}

#[test]
fn a_pause_behind_an_empty_joined_input_follows_the_last_sound_like_c() {
    assert_group("pause_behind_an_empty_joined_input");
}

#[test]
fn a_typed_input_before_a_paused_letter_name_keeps_its_pause_like_c() {
    assert_group("switch_closes_before_a_paused_name");
}

#[test]
fn a_spelled_word_behind_a_hyphen_loses_its_opening_pause_like_c() {
    assert_group("spelled_word_behind_a_hyphen");
}

#[test]
fn marks_behind_a_switch_before_another_do_not_keep_it_like_c() {
    assert_group("marks_behind_a_switch_before_another");
}

#[test]
fn a_length_mark_stays_on_a_switch_to_a_third_language_like_c() {
    assert_group("length_mark_on_a_switch_to_a_third_language");
}

#[test]
fn marks_on_a_switch_that_undoes_the_one_before_go_with_it_like_c() {
    assert_group("marks_on_a_switch_that_undoes_the_one_before");
}

#[test]
fn a_length_mark_repeated_behind_a_syllabic_mark_counts_once_like_c() {
    assert_group("length_mark_repeated_behind_a_syllabic_mark");
}

#[test]
fn marks_behind_a_typed_switch_back_do_not_keep_it_like_c() {
    assert_group("marks_behind_a_typed_switch_back");
}

#[test]
fn a_switched_word_in_capitals_pauses_before_its_switch_like_c() {
    assert_group("caps_emphasis_at_a_switch");
}

#[test]
fn a_syllabic_mark_takes_the_pending_stress_like_c() {
    assert_group("syllabic_marks_that_take_stress");
}

#[test]
fn a_stress_mark_crosses_a_break_like_c() {
    assert_group("stress_marks_behind_a_break");
}

#[test]
fn an_unknown_switch_repeats_the_word_of_an_ordinal_like_c() {
    assert_group("last_word_of_ordinals");
}

#[test]
fn marks_behind_an_ordinal_read_like_c() {
    assert_group("marks_behind_ordinals");
}

#[test]
fn an_empty_phoneme_span_reads_like_c() {
    assert_group("empty_phoneme_spans");
}

#[test]
fn a_lengthened_consonant_doubles_like_c() {
    assert_group("lengthened_consonants");
}

#[test]
fn a_typed_pause_that_opens_a_clause_reads_like_c() {
    assert_group("pauses_that_open_a_clause");
}

#[test]
fn a_typed_switch_before_a_spelled_character_is_dropped_like_c() {
    assert_group("switches_before_a_spelled_character");
}

#[test]
fn a_silent_symbol_behind_a_bracket_starts_no_word_like_c() {
    assert_group("silent_symbols_behind_a_bracket");
}

#[test]
fn a_length_mark_leaves_the_waiting_stress_like_c() {
    assert_group("length_marks_behind_a_waiting_stress");
}

#[test]
fn a_phrase_of_another_language_leaves_no_last_word_like_c() {
    assert_group("last_word_of_switched_phrases");
}

#[test]
fn an_abbreviation_of_another_language_leaves_no_last_word_like_c() {
    assert_group("last_word_of_switched_abbreviations");
}

#[test]
fn a_symbol_at_a_clause_end_takes_full_stress_like_c() {
    assert_group("stress_of_symbols_at_a_clause_end");
}

#[test]
fn phoneme_input_behind_a_word_decides_its_clause_end_stress_like_c() {
    assert_group("stress_before_phoneme_input");
}

#[test]
fn brackets_glued_to_a_word_are_no_word_behind_it_like_c() {
    assert_group("brackets_glued_to_the_last_word");
}

#[test]
fn an_odd_run_of_hyphens_empties_the_last_word_like_c() {
    assert_group("odd_hyphen_runs_empty_the_last_word");
}

#[test]
fn marks_behind_a_silent_ordinal_ending_start_no_word_like_c() {
    assert_group("marks_behind_a_silent_ordinal_ending");
}

#[test]
fn the_possessive_ending_of_an_abbreviation_repeats_like_c() {
    assert_group("possessive_ending_of_an_abbreviation_repeats");
}

#[test]
fn text_behind_a_table_name_makes_no_switch_like_c() {
    assert_group("text_behind_a_table_name_is_no_switch");
}

#[test]
fn marks_behind_a_dropped_closing_switch_read_like_c() {
    assert_group("marks_behind_a_dropped_closing_switch");
}

#[test]
fn silent_input_keeps_the_pause_of_an_open_quote_like_c() {
    assert_group("open_quote_pause_behind_silent_input");
}

#[test]
fn a_syllabic_mark_behind_a_changed_sound_has_no_effect_like_c() {
    assert_group("syllabic_mark_behind_a_changed_sound");
}

#[test]
fn a_syllabic_consonant_of_mandarin_takes_a_tone_like_c() {
    assert_group("syllabic_consonants_of_mandarin");
}

#[test]
fn a_stress_mark_before_a_syllabic_consonant_keeps_devoicing_like_c() {
    assert_group("stress_mark_before_a_syllabic_consonant");
}

#[test]
fn a_bracket_behind_silent_input_pauses_like_c() {
    assert_group("bracket_pause_behind_silent_input");
}

#[test]
fn a_bracket_behind_a_typed_pause_starts_a_word_like_c() {
    assert_group("bracket_pause_behind_a_typed_pause");
}

#[test]
fn a_symbol_leaves_its_name_as_the_last_word_like_c() {
    assert_group("last_word_of_symbols");
}

#[test]
fn a_symbol_named_in_capitals_leaves_its_last_word_like_c() {
    assert_group("last_word_of_symbol_names");
}

#[test]
fn a_no_break_space_stays_inside_a_phoneme_word_like_c() {
    assert_group("last_word_of_no_break_spaces");
}

#[test]
fn phoneme_input_ends_at_the_blanks_that_c_knows() {
    assert_group("blanks_of_phoneme_input");
}

#[test]
fn the_word_gap_applies_in_another_voice_like_c() {
    assert_group("word_gap_in_another_voice");
}

#[test]
fn a_word_gap_has_no_space_before_it_like_c() {
    assert_group("word_gap_without_a_word");
}

#[test]
fn the_pause_of_a_bracket_stands_before_the_word_gap_like_c() {
    assert_group("pauses_around_a_word_gap");
}

#[test]
fn marks_before_a_clause_mark_keep_their_place_like_c() {
    assert_group("marks_before_a_word_gap");
}

#[test]
fn a_hyphen_keeps_the_late_stress_of_its_first_word_like_c() {
    assert_group("late_stress_of_joined_words");
}

#[test]
fn a_silent_phoneme_span_behind_a_french_word_reads_like_c() {
    assert_group("silent_spans_behind_a_french_word");
}

#[test]
fn a_phoneme_span_joined_to_a_word_reads_like_c() {
    assert_group("phoneme_spans_joined_to_a_word");
}

#[test]
fn a_typed_tone_next_to_a_syllabic_mark_reads_like_c() {
    assert_group("tones_behind_a_syllabic_mark");
}

#[test]
fn a_deleted_sound_at_a_word_start_takes_the_word_gap_like_c() {
    assert_group("deleted_sounds_at_a_word_start");
}

#[test]
fn a_typed_short_pause_behind_a_bracket_reads_like_c() {
    assert_group("typed_short_pause_behind_a_bracket");
}

#[test]
fn a_silent_mark_behind_a_hyphen_joined_word_reads_like_c() {
    assert_group("silent_marks_behind_a_joined_word");
}

#[test]
fn a_syllabic_mark_behind_a_number_keeps_its_last_vowel_like_c() {
    assert_group("syllabic_mark_behind_a_number");
}

#[test]
fn a_vowel_that_becomes_a_glide_loses_its_stress_mark_like_c() {
    assert_group("stress_mark_on_a_vowel_that_becomes_a_glide");
}

#[test]
fn a_word_joined_to_a_number_by_a_silent_mark_reads_like_c() {
    assert_group("joined_word_behind_a_number");
}

#[test]
fn a_typed_switch_beside_a_break_or_a_pause_reads_like_c() {
    assert_group("switch_beside_a_break_or_a_pause");
}

#[test]
fn initials_of_two_alphabets_read_like_c() {
    assert_group("mixed_alphabet_initials");
}

#[test]
fn a_word_hyphened_to_phoneme_input_keeps_its_end_stress_like_c() {
    assert_group("end_stress_before_joined_phoneme_input");
}

#[test]
fn a_syllabic_mark_behind_a_word_keeps_its_vowel_reduction_like_c() {
    assert_group("vowel_reduction_before_a_syllabic_mark");
}

#[test]
fn silent_symbols_before_a_joining_hyphen_start_no_word_like_c() {
    assert_group("silent_symbols_before_a_joining_hyphen");
}

#[test]
fn silent_markup_between_clauses_clears_the_last_word_like_c() {
    assert_group("last_word_behind_silent_markup");
}

#[test]
fn a_spoken_mark_before_a_switched_letter_keeps_one_switch_like_c() {
    let rows = [
        (
            "ga",
            "--punct",
            "=п",
            "(en) 'i:kw@Lz _:sI2r'IlIk_:p'E:(ga)",
            70812,
            0xe344bd5e80930566,
        ),
        (
            "ga",
            "--punct",
            "= п",
            "(en) 'i:kw@Lz _:sI2r'IlIk_:p'E:(ga)",
            70812,
            0xe344bd5e80930566,
        ),
        (
            "sv",
            "--punct",
            ",中",
            "(en) k'0m@ _:tS'aIni:z(sv)b'u:kstavE-n",
            46474,
            0xd657e12525a45879,
        ),
        (
            "ja",
            "--punct=;:",
            ":р",
            "(en) k'oUl@n _:sI2r'IlIk_:'Er(ja)",
            61164,
            0x6d0ee0e33445ae22,
        ),
        (
            "my",
            "--punct=;:",
            ";I",
            "(en) s,EmIk'oUl@n _:'aI(my)",
            56460,
            0xf37a604e98e24417,
        ),
        (
            "my",
            "--punct",
            "–r",
            "(en) d'aS _:'A@(my)",
            38662,
            0x1e815e8bfcab7f64,
        ),
        (
            "ga",
            "--punct",
            "\\\\п",
            "(en) b'akslaS b'akslaS _:sI2r'IlIk_:p'E:(ga)",
            92630,
            0x1e2440839d7791ab,
        ),
        (
            "nl",
            "--punct",
            "‥ด",
            "(en) t'u:d0ts _:t'aI(nl)l'Et@r_|'e:_|'e:n_|v'ir_:",
            93016,
            0x05af78d7ed758db3,
        ),
        (
            "ko",
            "--punct=*",
            ".п",
            "_:(en)sI2r'IlIk_:p'E:(ko)",
            50428,
            0x0fba7bceec28d54d,
        ),
        (
            "ja",
            "--punct=*",
            "/w",
            "(en)sl'aS _:d'Vb@Lj,u:(ja)",
            50820,
            0xd6691f30fba7778c,
        ),
    ];
    for (voice, punct, input, x, bytes, hash) in rows {
        let want = Expected {
            x: Some(x),
            ipa: None,
            wav: Some((bytes, hash)),
            events: None,
        };
        let differing = differing_fields(&["-v", voice, punct], voice, input, &want);
        assert!(
            differing.is_empty(),
            "{differing:?} {voice} {punct} {input:?}"
        );
    }
}

#[test]
fn a_word_right_behind_a_gap_keeps_its_space_in_ipa_like_c() {
    let rows = [
        (
            "de",
            "1",
            "--punct=.",
            "a\n\n\x01T {.ßß",
            "ˈɑː\n pˈʊŋkt ˌɛstsɛtˈɛstsɛt",
            Some((108992, 0x518a8b9611a383c2)),
        ),
        (
            "hi",
            "1",
            "--punct",
            "{T",
            "(en) lˈɛftbɹeɪs  tˈiː(hi)",
            Some((53432, 0xf48d29184b38dcfa)),
        ),
        (
            "hi",
            "3",
            "--punct",
            "'ß",
            "(en) tˈɪk  ʃˌɑːpˈɛs(hi)",
            Some((55220, 0xa4508dca8dbd4964)),
        ),
        (
            "ru",
            "1",
            "--punct=.",
            "1st,क",
            "ʌdʲˈin  (en)hˈɪndi(ru)kˈə",
            None,
        ),
        (
            "yue",
            "6",
            "--punct=.",
            "(1stक",
            "jˈa1t  (en)hˈɪ1ndii(yue)kˈə1",
            None,
        ),
    ];
    assert_ipa_rows(&rows);
}

#[test]
fn a_bracket_pause_behind_a_gap_adds_no_second_space_in_ipa_like_c() {
    let rows = [
        (
            "ru",
            "1",
            "--punct=.",
            "1st (क",
            "ʌdʲˈin (en)hˈɪndi(ru)kˈə",
            Some((57104, 0x3215f7e95ad122ce)),
        ),
        (
            "en",
            "3",
            "--punct=.",
            "2 (a)",
            "tˈuː ɐ",
            Some((39258, 0x7d2b164120e8d422)),
        ),
        (
            "ru",
            "1",
            "--punct=.",
            "1st 'T",
            "ʌdʲˈin (en)tˈiː(ru)",
            Some((42804, 0x2289caba60a88c29)),
        ),
        (
            "es",
            "3",
            "--punct=.",
            "12 [[-]]<voice name=\"yue\">,</voice>",
            "dˈoθe bˈoɪθe nˈame iɣwˈal ʝwˈe",
            Some((92764, 0x6339d6433f9a4d1f)),
        ),
    ];
    assert_ipa_rows(&rows);
}

/// Voice, `-g`, `--punct` flag, input, trimmed `--ipa` output, and PCM byte count with FNV-1a 64 hash
/// unless the audio still differs from C.
type IpaRow<'a> = (
    &'a str,
    &'a str,
    &'a str,
    &'a str,
    &'a str,
    Option<(usize, u64)>,
);

fn assert_ipa_rows(rows: &[IpaRow<'_>]) {
    for &(voice, gap, punct, input, ipa, wav) in rows {
        let want = Expected {
            x: None,
            ipa: Some(ipa),
            wav,
            events: None,
        };
        let args = ["-m", "-v", voice, "-g", gap, punct];
        let differing = differing_fields(&args, voice, input, &want);
        assert!(
            differing.is_empty(),
            "{differing:?} {voice} -g {gap} {punct} {input:?}"
        );
    }
}
