# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- `Translator` remembers the last word it translated from one text to the next, as C's `word_phonemes` does. `Translator::last_word` returns it as the new type `translate::LastWord`, and `Translator::set_last_word` hands it to another translator or clears it with `LastWord::default()` (#249).

### Changed

- The docs menu puts the pages on parity and releases in their own group and links
  the contribution guide. The install and library pages no longer say that the
  crates are not on crates.io.
- Releases log in to crates.io with Trusted Publishing instead of a stored
  token (#73).
- `release.yaml` publishes to crates.io in one job instead of up to five chained
  ones (#75).
- The publish job of `release.yaml` no longer builds the crates, so no build
  script runs beside the crates.io login. The package check before it builds
  them, and both jobs use the same Rust version (#341).
- **Breaking:** the second field of `translate::Token::InlinePhonemes` is a `translate::PhonemeText` instead of a `bool`: `Input` for typed `[[ ]]` input, `Word` for a word of the text that C reads as phoneme input, `SpelledInput` for a word spelled by `<say-as>` that C reads as that input, and `Name` for the text-mark form of an announced name. `translate::Token` gains the variant `EmptyWordsFollow`, which an exhaustive `match` must handle (#249).
- **Breaking:** `synthesize::cgen::phlist::ClauseCodes` gains the public field `last_word`: use `None` for a clause built from bare phoneme codes. `translate::CodeMarker` gains the variants `ClauseStart` and `StressedSyllabic`, which an exhaustive `match` must handle. Its variant `SyllabicAfterVowel` now has the named fields `held` and `onset`. `translate::PhonemeCode` gains the public field `opens_joined`: `false` unless a hyphen joins the word to the one before it (#249).
- **Breaking:** `translate::NumberGrammar` loses the public field `caps_plural` and gains `after_thousands`, and its field `ideographs` is a `translate::IdeographSplit` instead of a `bool`: replace `true` with `IdeographSplit::Always` and `false` with `IdeographSplit::Never` (#249).

### Fixed

- `scripts/publish.sh package` packages all unpublished crates in one call. It
  failed for a new version, because the library needs data crates that are not
  on crates.io yet (#341).
- `scripts/publish.sh package` stops when a preflight check fails. It reported
  the failure and still exited 0 (#341).
- `capi/scripts/package.sh` on macOS: the library header has room for the
  install name of a long prefix.
- The words after `]]` are cut as in C's `TranslateClause`: word starts, pauses, dots, hyphens and apostrophes around a word that is still phoneme input follow C. `1[[]] 'AB cat` reads `w'0n_:_: ab k'at` (#249).
- Empty brackets `[[]]` glued to a letter, digit, underscore, apostrophe or other phoneme text leave the next word as phoneme input: `b[[]] 12` reads `b'i: 1`. While the next word is phoneme input, a dash pauses only between two spaces or as a `--` pair, so `[[]] --- %5` reads `p3s'Ent f'aIv` (#249).
- A rule after an unread digit run sees its digit, also when `[[ ]]` input or a tag stands between them: `[[]] १२ A cat` reads `A` by its letter name (#249).
- A run of Devanagari digits in a voice without them gives a short pause after every second digit when blanks or the text's ends stand on both sides: `de` `१२` reads `_!`. A run glued to other text can still lack the pause, as in `१२-x` (#249).
- A word that a hyphen joins to the text before it takes no pause from its dictionary entry, as in C: `the big-and small` reads `D@ b'Igand sm'O:l` (#249).
- A spelled word that a hyphen joins to a letter or to phoneme input loses its opening pause, as in C: `ja` `a-x` reads `_:(en)'eI'Eks(ja)`, not `_:(en)'eI_:'Eks(ja)` (#249).
- A length mark that repeats behind a typed `-` counts once, as in C: `[[a-:-:]]` reads `'a:`, not `'a::` (#249).
- A typed `-` or `:` behind a typed switch to the language of the word before it goes with that switch, as in C: `ru` `the [[_^_en :]]` with `-g 3` reads `(en)D'@_`, not `(en)D'@:_` (#249).
- The pause of a dictionary entry stands directly behind the last sound when a typed syllabic or length mark ends the text before it, as in C: `sk` `x y [[-]] a b` reads `'iks 'ipsilon-_:_: a b'e:` (#249).
- A phoneme that a phoneme program deletes takes its word start along: `[[;t]] a` reads `t'eI`, without an extra blank (#249).
- A word that mixes scripts is cut at C's places when it holds combining marks, Braille or Korean syllables, and in `yue`. Dotted letters of two alphabets are separate words: `bg` `ж.B` reads `Z'@ (en)b'i:(bg)` (#249).
- `ar` reads each ideograph as a word of its own, as C does: `日本` reads `(cmn)z.i.51p'@214n(ar)`. Its audio still differs slightly from C's (#249).
- A word starts behind a voice switch when C reuses the switch of the word before it, so the blank and the `-g` pause come after the switch: `ru` `aαb` reads `(en)'eI(el) 'alfa(en) b'i:(ru)` (#249).
- A bracket's pause behind a `[[_^_xx]]` switch to the voice already in use is a word of its own, as in C: `en` `dog [[_^_en]](cat` reads `d'0g _:_: k'at`, with a blank before the pause (#249).
- A voice switch that only one `_:` separates from the next switch is dropped, as in C's `MakePhonemeList`: `en` `[[_^_fr _: _^_en]]dog` reads `_: d'0g`, not `(fr) _: (en) d'0g` (#249).
- A `[[_:]]` pause next to a hyphen at the start of a clause takes C's length, with no extra word start in the audio: `[[_:]][[-]]-cat`, `-[[_: a]]` (#249).
- A word behind a `[[_:]]` pause that opens a clause starts with a blank in the phoneme text, as in C: `[[_:]] cat` reads `_: k'at`, and `[[_:]] (a` reads `_:_:_: 'eI` (#249).
- A typed switch back to the voice after a word of another language replaces the automatic switch, as in C: `yue` `cat[[_^_yue]]中` keeps the word end after `cat` and pauses in front of the switch and behind it (#249).
- A length mark without a phoneme of its own lengthens the last pause or language switch before it, as in C: `en` `cat - [[:]]` reads `k'at_:_:_:`, not `k'at:_:_:`, and `ru` `cat [[:]]` reads `(en)k'at(base)(ru)` (#249).
- A lengthened language switch replaces the switches directly before it, and a repeated switch replaces the first with its length and syllabic marks, as in C: `en` `[[a]] [[_^_de]] [[_^_hi :]] [[a]]` reads `a(base) (hi) 'a`, and `[[a _^_vi :]] [[_^_vi a]]` reads `a (vi) 'a` (#249).
- A lengthened switch keeps its `(base)` copy in the voices that pause only before vowels (such as `de`, `nl` and `hu`), as in C: `de` `[[a]] [[_^_hi :]] [[a]]` reads `'a(base) (hi) a` (#249).
- A sound that the phoneme rules of a switched table delete takes the length mark behind it with it, as in C: `en` `[[a]] [[_^_fr a]] [[;]] [[:]]` reads `a (fr) 'a`, not `a (fr) 'a:` (#249).
- A length mark behind a lone `-` lengthens the sound before it, as in C: `en` `[[a - : a]]` reads `a: 'a`, not `a 'a` (#249).
- A pause between two words replaces the copy of a lengthened consonant that starts the second word, as in C: `cmn` `cat [[s:a]]` reads `(en)k'a55t(cmn)_| sa55_|`, and `en` `cat [[s:a]]` with `-g 5` reads `k'at_ sa_` (#249).
- An alias of `<sub>` that ends the clause after a word of another voice does not start a word, as in C: `hi` `α <sub alias="x y">y</sub>` reads `(el)'alfa(en)'Eksw'aI(hi)`, without a blank before `'Eks` (#249).
- `--punct` joins a name that ends in a digit phoneme to the minutes after a colon: `--punct=$` reads `$:12` as `d'0l3 tw'Elv`, without "colon" (#249).
- A lone combining mark behind a letter of another script is named: `de` `α` with U+0301 reads `(el)'alfa _:(en)a#kj'u:t_(de)` (#249).
- A Korean letter or syllable next to Braille is named "Hangul" and spelled by its parts, not named "Chinese" (#249).
- In phoneme input `-` moves the stress before it to the previous sound, and `:` after `-` at the start of a word lengthens nothing: `cat [[,-x]]` reads `k'a,t- x`, `[[-:a]]` reads `'a` (#249).
- A `[[_^_name]]` switch that names no phoneme table repeats the last word before it, spoken or typed, also from an earlier clause, stdin line or `espeak_Synth` call, as in C: `cat. [[_^_zz]] dog` reads `k'at`, then `k'at d'0g`. A character spelled by its name in another language, such as `fr` `日`, still repeats differently from C (#249).
- That repeated word follows C's word buffer. After a number it is what the last digit group left: `12345 [[_^_zz]]` repeats `Tr'i:h'VndrI2d@n f'o@ti f'aIv`, and `10000 [[_^_zz]]` repeats nothing. After an ordinal it is the ending where the language spells one: `21st [[_^_zz]]` repeats `_!,Est'e:` in `de` and nothing in `en`. A hyphen glued to the end of a word clears it, so `cat- [[_^_zz]] dog` reads `k'at d'0g`. A separate `-` or `--` keeps it, and a separate `---` clears it. An English phrase or dotted abbreviation in another voice leaves nothing to repeat: `hi` `of the [[_^_zz]]` reads `(en)'0vD@(hi)`. After a `callback` stops a stream, it is the word of the clause reached (#249).
- A word of another language takes over a typed switch directly before it, as in C: `hi` `[[a _^_fr]] cat` reads `a (en) k'at(hi)`, not `a (fr) (en)k'at(hi)` (#249).
- A typed switch that another switch follows directly is dropped, also behind a sound or with a silent `[[-]]` between them, as in C: `en` `[[a _^_fr]] [[_^_de a]]` reads `a (de) 'a`, not `a (fr) (de) 'a` (#249).
- Under a voice that emphasizes capitals, such as `cmn+robosoft2`, a capitalised word of another language takes its short pause before the language switch in the audio, as in C. The phoneme text does not show that pause. The audio of `cat VERY dog` and `cat (VERY) dog` now equals C's (#249).
- A stress mark before `-` without a sound can take the clause's main stress, as in C: `en` `[[,-]] [[a]]` reads `a`, not `'a` (#249).
- A hyphen behind a hyphen that ends a word takes the `-g` gap, as in C: `en` `cat- -[[a]]` with `-g 5` reads `k'at-_ a_` (#249).
- A stress mark before a syllabic consonant or pause stresses it, as in C: `en` `[[,t- I]]` reads `'t- I`, not `t- 'I`, and `cat[[,- a]]` reads `k'a,t- a`, not `k'at- a` (#249).
- A `-` behind a sound that its phoneme rule changes, such as a Hindi `l` at the end of a clause, has no effect, as in C: `en` `[[_^_hi l -]]` reads `(hi) l`, not `(hi) l-` (#249).
- A `-` behind a sound that its phoneme rule puts a vowel before has no effect, as in C: `ru` `[[r -]]` reads `'@-r`, not `'@-r-` (#249).
- A Mandarin consonant that a `-` makes syllabic takes a tone, as in C: `cmn` `[[n -]]` reads `n-55_|`, not `n-_|` (#249).
- Phoneme input without a sound keeps the pause that a word with an open quote leaves, as in C: `es` `l'eau[[]] a` reads `'Elee'aU_:_: 'a`, not `'Elee'aU 'a` (#249).
- A length mark behind an ordinal lengthens its last sound, as in C: `en` `1st[[:a]]` reads `f'3:st: a`, not `f'3:st a` (#249).
- An empty phoneme span keeps the word that `[[_^_]]` repeats, as in C: `en` `[[a]] [[]] [[_^_]]` reads `a 'a`, not `'a` (#249).
- A lengthened consonant behind `-` joins the word before it and its copy starts a word, as in C: `en` `[[a]] [[- s:]]` reads `'as s`, not `'a ss` (#249).
- A typed switch behind a pause that opens a clause is separated from it, as in C: `en` `[[_:]] [[_^_fr a]]` reads `_: (fr) 'a`, not `_:(fr) 'a` (#249).
- A typed switch before a character that is spelled in another language is dropped, as in C: `fr` `[[_^_hi]] 你` reads `_:(en)tS'aIni:z(fr)l'Etr`, without `(hi)` (#249).
- A `[[_^_name]]` switch that names no phoneme table carries the pause of a tag before it, as in C: `<mark name="m"/>[[_^_zz]] cat` reads `_| k'at`, not `k'at` (#249).
- The first word of a clause keeps its word start behind the pause that opens the clause, as in C: `vi` `[[-]] <say-as interpret-as="characters">ab` reads `_:_:_|,a:1_|b'e7_!_|` (#249).
- A word behind a language switch that opens the clause keeps the space before it, as in C: `[[_^_fr]] (cat` reads `(fr)_:_: k'at`, not `(fr)_:_:k'at` (#249).
- `&` at the end of a clause takes full stress, as in C: `en` `yes &` reads `j'Es _'and`, not `j'Es _and` (#249).
- Phoneme input behind a word that changes its stress at the end of a clause counts as a further word, except when it starts with `'`, as in C: `en` `come in [[||]]` reads `k'Vm In`, not `k'Vm 'In`, and `come in [['a]]` reads `k'Vm 'In 'a`, not `k'Vm In 'a` (#249).
- The word event after an English ordinal in another voice has the position of the ordinal's ending, as in C: `ru` `21st cat` reports words at 1, 3 and 6 (#249).
- Silent symbols between a blank and a joining hyphen start no word, as in C: `fi` `a #-a` reads `'a:'a:`, not `'a: 'a:` (#249).
- A no-break space inside `[[ ]]` or glued before it is part of the phoneme word, as in C, so a switch that touches it has no effect: `en` `cat [[_^_de b]] b` with a no-break space before the first `b` reads `k'at k'at b'i:`, not `k'at (de) p b'A~` (#249).
- Phoneme input that holds only a no-break space, or that touches one, keeps its pause and its phoneme word, as in C: `en` `[[ ]]` with a no-break space between the brackets gives a pause, not empty audio (#249).
- `-g` applies to the text in another voice, as in C: `en` `-g 5` `<voice name="de">der cat</voice>` leaves a gap after each word (#249).
- The phoneme text has no space before a `-g` gap that follows a word, as in C: `en` `-g 5` `1st [[-]]` reads `f'3:st-_`, not `f'3:st- _` (#249).
- The pause of a bracket or quote stands before the `-g` gap in the phoneme text, as in C: `en` `-g 2` `x ( "a` reads `'Eks_:_:_:_:_ 'eI_`, not `'Eks__:_:_:_: 'eI_` (#249).
- A French word keeps its liaison consonant before a `-g` gap and before a phoneme word without a sound, as in C: `-g 2` `les ami` reads `le-z2_ am'i_`, not `le-_ am'i_`, and `est [[-]] a` reads `Et2- 'a`, not `E- 'a` (#249).
- `||` inside a phoneme word gives one word break and one `-g` gap: `[[a||a _^_fr a]]` with `-g 5` reads `a_ a_ (fr)_ 'a_` (#249).
- A dropped typed switch leaves its word break and its `-g` gap, as in C: `ru` `x[[_^_ru]]-я` reads `(en)'Eks (ru)'ja`, not `(en)'Eks(ru) 'ja`, and `[[_^_ru]] a` with `-g 3` reads `(en)_ 'eI(ru)_`, not `(en)'eI(ru)_` (#249).
- Mandarin, Cantonese and Vietnamese put their short pause behind a language switch without a word, as in C: `yue` `[[_^_fr]]` reads `(fr)_|`, not `(fr)` (#249).
- A phoneme word of stress marks only leaves the pause of an embedded command to the next silent word (#249).
- A typed tone holds to the vowel or syllabic sound before it, or else to the next vowel, as in C: `yue` `[[2-a]]` reads `a2_|`, not `a1_|` (#249).
- A typed `_|` behind a bracket or quote takes the `-g` gap before it, as in C: `en` `-g 1` `( [[_|]] cat` reads `_:_:__|_ k'at_`, not `_:_:_|_ k'at_` (#249).
- A `[[-]]` behind a hyphen-joined word moves the main stress to its first part, as in C: `de` `mit-c[[-]]` reads `m'Ittse:`, not `mItts'e:` (#249).
- A `;` that C drops at a word start takes the word start with it: `en` `[[_: ;s]]` reads `_:s`, not `_: s` (#249).
- A hyphen after an apostrophe is read as minus before a number: `b '- 12` reads `b'i:_:_: m'aIn@s tw'Elv` (#249).
- A typed `-` between a word and a pause keeps the word events of both words, as in C: `en` `a [[-]] (x)` reports words at 1 and 10, not only at 10, and `de` `cat-[[]] (x)` at 1 and 11, not only at 1 (#249).
- A typed voice switch behind another sound in the same `[[ ]]` reports its own word event, and a dropped switch gives its position to the next word, as in C: `en` `[[a _^_fr]] the cat` reports words at 3, 5, 13 and 17, not at 3, 13 and 17, and `de` `[[_^_de]] x` at 3, not 11 (#249).

## [0.3.0] - 2026-12-28

### Added

- The `parity` workflow compares every pull request that changes more than documentation with its base, and `main` with its state of a week earlier every night (#185). `parity.py run --shard I/N` and `check.py --shard I/N` split the rows and the golden languages over runners.
- CI runs the library and C API tests on `i686-unknown-linux-gnu` with overflow checks, so arithmetic that overflows only a 32-bit `usize` fails the run. The C programs in the C API tests are built for 32 bits there too; the Python test is skipped, because a 64-bit Python cannot load a 32-bit library (#164).
- CI runs the Linux library tests under `cargo-nextest` with lightly optimised debug builds, splits the golden ratchet over four runners and saves build caches only from `main`.
- `Synthesizer::synthesize_clauses_each` hands each clause's audio to a callback as it renders and stops when the callback returns true. Without a data directory it renders everything first and calls the callback once (#27).
- `tests/sonic_oracle.rs` (ignored; set `SONIC_SRC` to a directory holding `sonic.c` and `sonic.h`; needs a C compiler) compares `change_tempo` and `change_pitch` in `synthesize::tempo` with C Sonic on length, fundamental frequency and level.
- `tests/parity/parity.py` builds two versions of the port, runs seeded and known inputs through both and through C espeak-ng, and reports what the newer version breaks.
- `parity.py run --ceilings` checks the ceilings against `--base` without the other gates, for commits CI has already tested. With `cargo-nextest` installed, `--gates` runs the tests under it, and `tests/golden/check.py` runs one job per core (at least 8) (#184).
- `scripts/publish.sh --max-runtime SECS` stops before a publish overruns the budget and exits 75. `release.yaml` publishes through five chained `publish-crates.yaml` chunks, so the first release of 126 new crates fits the 6-hour job cap (#75).
- Every data crate ships a `README.md`, so its crates.io page has content. `scripts/generate_dict_crates.py` writes them for the generated crates.
- Documentation site at <https://zirekhq.github.io>, built from `docs/` (Antora component `espeak-ng-oxide`). The `Notify docs site` workflow rebuilds it on `docs/**` changes and on release; `espeak-ng-oxide` logo.
- The `Zizmor` workflow audits the GitHub Actions workflows on every PR, forks included, and fails on findings.
- The workflows pin `dtolnay/rust-toolchain` to `v1`; the previous commit had left the action's history and could be garbage-collected.
- `set_phoneme_input` on `EspeakNg`, `AsyncSynth` and `Translator` makes translation take `[[ ]]` as phoneme input (#104).
- `EspeakNg::synth_streaming_inputs_with_events` speaks inputs taken one at a time from an iterator, as successive `espeak_Synth` calls do: embedded commands and the synthesizer state run on from one input into the next, SSML state does not, and each input's audio reaches the callback before the next input is taken. `Synthesizer::clause_session` and `synthesize::cgen::ClauseSession` render successive batches of clauses on one carried state (#24).
- `EspeakNg::set_voice_left_by_markup` and `Translator::translate_message_in_effect` render a call in the voice that an earlier call's `<voice>` left in effect (#260).
- The command-line page documents `--compile`, `-X` and how to edit and test pronunciation rules (#94).

### Changed

- Plain text with many short clauses phonemizes faster: word positions no longer rescan the whole clause for each token or for each spoken punctuation name. At 160,000 repetitions, `' "` with `--punct="'` takes 5.0 s instead of 9.0 s, and `.-` takes 1.3 s instead of 3.1 s (#230).
- **Breaking:** `synthesize::cgen::ClauseExtras` has a new field `carried: Resumed`. Struct literals add `carried: Resumed::default()` for a render that starts at its first clause (#193).
- CI runs the organization policy workflow, with this repository declared as the eSpeak NG bridge.
- `tests/parity/parity.py run` saves the C and `base` outputs and reuses them on a rerun, running both again where `new` differs from `base`; `--fresh` discards them (#174).
- **Breaking:** `synthesize::tempo::change_tempo` and `change_pitch` run `libsonic`, the Rust port of the Sonic library that espeak-ng links, instead of an in-tree overlap-add. Both return `Result` and fail with the new `Error::PostFx` for a sample rate outside 1000–500000 Hz. `with_post_tempo` and `with_post_pitch` output changes with it.
- **Breaking:** `synthesize::VoiceParams`, `MarkupSynthesis`, `synthesize::cgen::voice::LangSynth` and `translate::LangOptions` gain public fields for intonation state; downstream code that builds them with a struct literal naming every field must add the new ones. `VoiceParams` also gains `rate_after_voice` (`false` by default). A `<voice>` inside markup now drops the intonation group `SetParameter(INTONATION)` set for the previous voice, as C's `DoVoiceChange` does.
- **Breaking:** `translate::Token::InlinePhonemes` gains a `bool` field, `true` for the text-mark form of an announced name and `false` for typed `[[ ]]` input, so a construction or a one-field match needs the second field (#179).
- **Breaking:** `translate::LangOptions` gains the public field `switched_gaps`, so a struct literal of it needs the field (`..LangOptions::default()` keeps the rest) (#222).
- **Breaking:** `translate::Token` gains the variant `Unwritten`, and `readclause::SourceClause` gains the field `mark`, the punctuation character that ended the clause (#104).
- **Breaking:** `translate::default_data_dir` returns a `PathBuf`, and `dictionary::rules::translate_rules_phdata` and `translate_rules_ext` take `expect_verb`.
- **Breaking:** `translate::ssml_driver::SsmlSettings` gains the public fields `volume`, `pitch` and `range` (#199), `MarkupSynthesis` gains `replace_lines` (#82), and `synthesize::cgen::phlist::Ph` gains `held_stress` (#201), so struct literals of these types no longer compile without them.
- **Breaking:** `translate::NumberGrammar` gains the public field `ideographs`, so a struct literal of it needs the field (`..NumberGrammar::default()` keeps the rest). `tokenize` and the default grammar no longer split ideographs into words; pass `NumberGrammar { ideographs: true, ..NumberGrammar::default() }` to `tokenize_opts` for that (#3).
- **Breaking:** `translate::NumberGrammar` gains the public fields `dotless_i` and `caps_plural`, so a struct literal of it needs them (`..NumberGrammar::default()` keeps the rest) (#259).
- **Breaking:** `translate::WordResult` gains the public field `switched_word` and `dictionary::rules::RulesResult` gains `buffer`, so struct literals of them need the field (#8).
- **Breaking:** `MarkupSynthesis` gains the public fields `ending_voice` and `clause_voices`, so a struct literal of it needs them (#260).
- **Breaking:** `translate::PosExpect` gains the public fields `clause_end_words`, `defer_alt`, `replacement_depth` and `first_word_only`, and `translate::ssml_driver::SsmlSettings` gains `embedded_speed`. Struct literals of them need the fields; `..PosExpect::default()` keeps the rest of a `PosExpect` (#249, #280).
- **Breaking:** the public `STRESSPOSN_*` and `S_*` constants in `dictionary` are removed; nothing read them and their values did not match C (#152).
- Workflows install the Rust toolchain with `rustup` instead of the `dtolnay/rust-toolchain` action, whose moving `v1` tag failed the `Zizmor` pin check.
- `async_synth`, `dictionary::transpose`, `engine`, `phoneme::{feature,table}`, `synthesize::setlengths` and `translate::{compat,ipa_table}` deny `clippy::indexing_slicing` and `clippy::unwrap_used` again, and `dictionary::transpose` and `phoneme::table` deny `clippy::cast_possible_truncation`. A new `clippy.toml` allows both lints in tests. Output does not change (#37).
- `dictionary::{lookup,phonemes}`, `encoding`, `phoneme::load`, `synthesize::phondata` and `voices` deny `clippy::indexing_slicing` and `clippy::unwrap_used` too, and `dictionary::file`, `phoneme::source` and `voices` deny `clippy::cast_possible_truncation`. A variant `formant` line whose index does not fit a byte is ignored, as C ignores it, instead of setting formant `index % 256` (#37).
- `dictionary::file` denies `clippy::indexing_slicing` and `clippy::unwrap_used`, and `phoneme::load` denies `clippy::cast_possible_truncation`. Output does not change (#37).
- `getopt`, `synthesize::cgen::{breath,speed,voicefile}` and `translate::{accent,dotted_abbrev,mandarin_sandhi,ordinal,readclause::reader,say_as}` deny `clippy::indexing_slicing` and `clippy::unwrap_used`, and `synthesize::cgen` reads its own tables with checked access. Output does not change (#37).
- `mbrola`, `synthesize::{sample,cgen::{pitches,splayer,voice}}` and `translate::{c_words,phoneme_ipa,plain_events,readclause::{attrs,voice_stack}}` deny `clippy::indexing_slicing` and `clippy::unwrap_used`. Output does not change (#37).
- `dictionary::compile`, `soundicon`, `synthesize::{bytecode,cgen::{lengths,tone}}` and `translate::readclause::ssml_tag` deny `clippy::indexing_slicing` and `clippy::unwrap_used`. Output does not change (#37).
- `synthesize::{engine,cgen::phlist}` and `translate::{letters,ssml_driver}` deny `clippy::indexing_slicing` and `clippy::unwrap_used`, and the CLI reads its voice list, stress marks and `--split` cuts with checked access. Output does not change (#37).
- `synthesize::intonation` denies `clippy::indexing_slicing` and `clippy::unwrap_used`, and `synthesize` reads its frames, echo buffer and annotation codes with checked access. Output does not change (#37).
- `synthesize::{klatt,wavegen}` deny `clippy::indexing_slicing` and `clippy::unwrap_used`. Output does not change (#37).
- `dictionary::{stress,rules}` deny `clippy::indexing_slicing` and `clippy::unwrap_used`. Output does not change (#37).
- The library and its binaries deny `clippy::cast_possible_truncation`, `clippy::indexing_slicing` and `clippy::unwrap_used` crate-wide. Narrowing conversions go through `cast::sat` (clamps, as a Rust float cast does) or `cast::wrap_*` (keeps the low bits, as a C narrowing store does). The library depends on `num-traits`. Output does not change (#37).
- `synthesize::cgen::{generate,klatt,wavegen}` deny `clippy::indexing_slicing` and `clippy::unwrap_used`. Output does not change (#37).
- `translate` denies `clippy::indexing_slicing` and `clippy::unwrap_used`, and `build.rs` returns its errors instead of panicking. The lint ceilings for both lints are now 0. Output does not change (#37).
- The library and the `espeak-ng`, `espeak-ng-rs` and `spectral` binaries deny `clippy::indexing_slicing` and `clippy::unwrap_used` at the crate root, including `analysis` (`wav-analysis`) and `oracle` (`c-oracle`), so the per-module denies are gone. `Pcm::parse_wav`, the spectrum, pitch and correlation helpers and the FFT use checked access, and the oracle recovers a poisoned lock and reselects its voice on the next call. With `c-oracle`, `oracle::sample_rate`, `oracle::text_to_ipa` and `oracle::text_to_pcm` return `Result<_, OracleError>` instead of panicking on a failed C call or a nul byte; `text_to_pcm` also reports a binary that does not start, exits with a failure or writes no RIFF/WAVE header, instead of returning empty samples. Output does not change (#37).
- `EspeakNg::synth_streaming_inputs_with_events` and the CLI's streamed WAV output are split into one function per step: voice loading, mark renumbering, icon refresh, rendering and output. Output does not change (#217).

### Security

- The crates.io publish job runs in the `publish` environment, so its token can be limited to `main` (#73).
- Sound icons and SSML `<audio src>` read only regular files of at most 16 MiB with a sample rate of 4 to 384 kHz, and one table holds at most 32 Mi decoded samples. A refused clip is treated like a missing one, so the text inside the tag is spoken. One render plays at most 32 Mi sound-icon samples; an `<audio>` or punctuation icon that no longer fits is skipped, without the `<audio>` fallback text. One render also stops opening sound files after reading 256 MiB. `synth_streaming_texts` with punctuation icons or post-processing renders each text on its own; with markup alone all texts form one render. A WAV with an oversized chunk length no longer hangs or panics on 32-bit targets. The public `ClauseExtras` struct gains an `icon_budget` field. On Unix the library now depends on the `libc` crate in every build.

### Fixed

- A voice file selected by its `name` line or file name, with `-v` or `espeak_SetVoiceByName`, keeps its `pitch` and other settings, as when it is selected by path and as in C. `voices::named_voice_entry` finds the file for such a name.
- In the C API, a rate, volume or voice that the synth callback sets in the invocation that stops `espeak_Synth` reaches the next call, as in C (#300). A call that follows a stopped call in a Klatt voice still differs from C.
- A leading number group above 2147483647, which only `yue` forms, no longer overflows and reads digit by digit as in C, as in `21474836480000`. A shorter number such as `3000000000` still differs from C. A decimal part of more than about 70 digits in `ar`, `om` and other languages that read it as one word no longer panics in debug builds.
- `EspeakNg::synth_streaming_inputs_with_events` picks the `--punct` name speed from the speed that the last call's embedded command left (#280).
- The C API fixture recorder refuses a C library built with `USE_ASYNC=OFF`, which gives retrieval-mode events the uid 0 and sends no `MSG_TERMINATED` event. `capi/README.md` gives the C build and record commands (#261).
- In the C API, an SSML `<voice>` that is in effect when the synth callback stops `espeak_Synth`, or that the text leaves open, stays in effect for the next calls, as in C. `espeak_GetCurrentVoice` reports it, a closing tag in a later call goes back to the voice `espeak_SetVoiceByName` selected, and the next successful `espeak_SetVoiceByName` ends it. A rate that the callback sets after that `<voice>`, or an `espeak_Cancel` in the callback, replaces the voice's own speed in the next calls (#260).
- `Translator::translate_ssml_continuing` keeps the tone flags in `Entering`, as C keeps `option_tone_flags` between calls: flags without a voice turn the capitals emphasis on or off, and the `intonation` keyword of the entering voice no longer replaces them (#255).
- A word that switches language inside an SSML `<voice>` reads the phoneme table its `phonSWITCH` names, as C does, even when that table is the base voice's. Before, `-v en` with `<voice name="fr">week</voice>` read the English phonemes from the French table and rendered 3309 samples where C renders 7029. A switch back to the voice's own table counts as a switch back even when its language code differs, such as `(fr)` in the `fr-fr` voice (#246).
- `--punct` names start words where C's `MakePhonemeList` does: a name has no source index, so it joins the word before it. A name after a number joins it (`100%` reads `w'0nh'VndrI2dp3s'Ent`), linking sounds see through to the next name (`_&` reads `'Vnd3sk,o@r'amp@s,and`, `-v es $#` reads `d'ola**,almoaD'iJ^a`), and a bracket's pause stays with a name that cannot be spoken in the voice (`-v sw (+`). A `_^_` switch word keeps its word start when the next word switches again, as C's `TranslateWord2` reuses its slot (`-v el '[[_^_en a _^_el]] மி'` reads `(en) a (ta) m'i(el)`). After a pre-pause, or when a hyphen touches the next word, it takes no second word start (`-v si --punct ']سل'`, `-v sv --punct 'a-αβ'`). A name before the clause's first word has word stress 0, so `-v ru --punct ´` reads `(en)akj'u:taks,Ent(ru)` (#245).
- `[[ ]]` phoneme input, emphasis and `--punct` names follow C's `TranslateClause` and `TranslateWord2` at their edges. A hyphen glued before `[[ ]]` stays in a number or a rule-spelled word as `-` (`dog-[[kat]]` reads `d'0g- kat`); a dictionary word such as `hello` drops it. A `.` after a word opens the run of a symbol that follows it (`cat.@dog` reads `k'at d'0t_at_ d'0g`). A phoneme span that encodes to nothing carries an embedded command as a short pause (`^A4F ([[kat]])` reads `_|_!`). A non-empty span counts as a word, so `a` before it is the article. A `_^_` switch word in a span, or a mark named in another language, stays a word of its own (`-v cy --punct "(^A3F$)"`). A `.` before U+FFF9, which C's `IsSpace` counts as a blank, is dropped. Format characters such as U+200D join a symbol run, so Persian names each one as C does. A syllabic mark `-` after a word break belongs to the sound before the break, as in C's `TranslateWord2`: `[[t -]] b` reads `t- b'i:`. A phoneme that its program changes to a consonant loses the mark, as in C's `ReInterpretPhoneme`: es `[[ab-a]]` reads `aB'a`. A lengthened vowel loses the mark too: es `[[b'i:-a]]` reads `bi:;'a`. A program reads the phoneme text after its word, and the phoneme it adds follows the mark: `a[[- a]]` reads `eI 'a` and `see [[- a]]` reads `si:; 'a`. A stress mark after a vowel moves in front of that vowel when `-` follows: bg `the [[ra'-ta]]`. A phoneme name in capitals after a word is no vowel letter for the rules of that word, as C's `SetLetterVowel` sets lower case only: pl `to [[E s]]`. A `-` or `:` does not stop a change of voicing, as in C's `SetRegressiveVoicing`: nl `[[ab:]]` reads `'ap:` (#244).
- A bracket, quote or spaced dash pauses before the next word even when that word is a silent bracket, as C's `TranslateWord2` gives it the pause. `a ( )` now reads `'a#_:_:`, and `.[ [[[,` without phoneme input renders C's audio. A lone apostrophe or underscore after the bracket is a blank and takes no pause. A no-break space after a mark stays in the mark's word, so `—` + U+202F + `｛` takes no extra pause. The pauses of a mark and a later apostrophe no longer add up across a glued dash or an underscore: `a-« '｛` and `b - _'b` pause once. A dash right after a colon takes no pause of its own: `a:- b` reads `a# k'oUl@n b'i:` (#239).
- Titlecase letters such as `ǅ` and `ǲ` count as capitals, as C's `ucd_isupper` counts them, so `aǅb` splits before `ǅ`, Lojban marks stress with `ǅ`, and `-k1` to `-k20` treat `ǅ` as a capital. Upper and lower case follow C's Unicode 11.0 tables, not Rust's newer ones. A letter with no name is spelled by hex digits without the vowel break that de and nl put before a word's first letter. In a switched word, the main voice names such a letter and the speaking language's phoneme table encodes it, as in C's `TranslateLetter` (#238).
- Words that switch language take their phoneme programs with the rest of their switched run, under the clause language's `LOPT_REDUCE`, as in C's `MakePhonemeList`. `-v ru "a foo"` now says English `a`, not `a#`, and `to foo` and `an apple` read their neighbours as in C. A word that an SSML `<sub alias>` adds shares the word stress of the word before it. With a word gap (`-g`, or the language's own), the programs still read their neighbours across the gaps (#237).
- Ukrainian takes `LOPT_REDUCE` 2, as C's `Translator_Russian` sets it: `-v uk "a b c"` now says English `a`, not `a#`.
- A word that switches language keeps two effects of the language it switches to, as in C's `TranslateWord2`. A clause that ends on a switched abbreviation such as `-v ru "Mr."` takes the 10 ms abbreviation pause. Under `-k1` and `-k20`, a capitalised switched word gets its capital sound or its raised pitch (#232).
- A voice variant such as `-v uk+f3` keeps the speed that the voice's `speed` or `fast_test2` line set, as in C's `LoadVoice`. That speed stays until the rate is set after the voice: `-s`, `espeak_SetParameter(espeakRATE)`, `Builder::rate`, `espeak_Cancel` or an embedded speed command. `espeak-ng-rs` now applies `-s` after the voice, as C does (#278).
- A speed set by an embedded command (`\x01250S`) carries into the next `espeak_Synth` call or `EspeakNg::synth` call, also after a voice change, as in C. `espeak_SetParameter(espeakRATE)`, `EspeakNg::set_parameter(Parameter::Rate, ..)`, `espeak_Cancel` and `espeak_Initialize` set the caller's rate again. A voice selected in between whose file has a `speed` line applies that line to the carried speed (#279).
- Under `--punct`, a punctuation name said two or three times is spoken faster only while the speed in effect is below 300 words per minute, as in C's `AnnouncePunctuation`. The speed in effect is the rate, a speed carried from the last call, or an embedded speed command or SSML `<prosody rate>` in an earlier clause. `SsmlSettings` gains the field `embedded_speed`, and `SsmlDocument` gains `embedded_speed()` (#280).
- An emphasized word with `$alt` or `$alt2` keeps the vowel the rules chose, as in C: Italian `<emphasis>somma</emphasis>` reads `s'Omma`, not `s'omma`. For the other words the vowel change now follows end-of-clause stress, and it also reaches the words before an abbreviation such as `dr.` (#226).
- `-v mn`, `-v Mongolian` and `<voice name="mn">` select the voice `xgn/mn`, as C's `espeak_ng_SetVoiceByName` does, not the voice `xgn/mn-f` (Ankhmaa). `-v Ankhmaa` still selects `xgn/mn-f`. A voice file that sets `dictrules` and has no dictionary under its own file name uses its language's dictionary (#277).
- An English word in `cmn`, `zh` or `cmn-Latn-pinyin` text has the same length as in C. The port now reads the tone that C's `CalcPitches_Tone` gives each of its syllables from the voice's table. It used to read that tone from the English table as an extra vowel (#276).
- Dictionary rules read a Devanagari digit as a digit, as C's `IsDigit` does, and no longer an Arabic-Indic one. A word handed to another language reads such a digit before it: `ko` `.१a x` spells the `a` (#249).
- A one-letter word that a voice hands to another language is read as a word when the next word starts with a letter of the same alphabet, as C's `TranslateWord3` does. `mn`, `yue` and `cmn` now read `a a` as `a# 'eI`, not `'eI 'eI`. A hyphen between a mark and a letter joins their words, as in C's `TranslateClause`, so `b +-a` reads `b'i: pl'Vs'eI` (#224).
- A voice whose file declares a longer language than the name that selects it, such as `chr` (`lang/iro/chr`, language `chr-US-Qaaa-x-west`), takes its settings from that file, as C's `LoadVoice` does. `chr` now pauses after every word as its `words 2 1` asks (#223).
- `-m` stdin streams release each line's `<mark>` names once that line's events reach the caller. A long stream no longer grows memory with each mark (#215).
- `-b 4` (UCS-2) text ends at its first zero byte, as C's `strlen` length ends it, and keeps only the whole code units before that byte. Each stdin or FIFO line and each `-f` file now speak what C speaks: `a`, newline in UCS-2 is silent, and Cyrillic lines keep their text. `TextDecoder::terminated` and `decode_to_string` decode UCS-2 the same way (#214).
- A word of more than 160 bytes whose accented letters a language folds (tr, th, he) is cut as C's `TranslateRules` cuts it: only its first 159 bytes are restored after the fold, and a word that switches language carries those bytes to the other language. A non-Latin voice such as ru switches a Latin letter it has no rule for to English before folding its accent, as in C (#8).
- The published docs have working section links, state before the install commands that the crates are not on crates.io, and no longer link to the missing docs.rs page (NO_ISSUE).
- When a callback writes a parameter while the C API speaks, the restarted call keeps the values an open `<prosody>` span set for the other parameters and applies a rate write to the clauses after it, as C's `SetParameter` does. A rate that the URI callback sets before the first clause is spoken replaces the value an earlier call left. A rate write above 250 words per minute inside an open rate span still differs in length from C (#256).
- A `[[ ]]` span after a `_^_<lang>` switch is decoded under the switched table, and a repeated switch to that table is dropped, as in C (#179).
- A word with a curly apostrophe keeps its own character span, the C API bumps its parameter sequence only when a value changes, and the IPA blank-line check no longer rescans the whole output.
- A `[[ ]]` span that follows text in the voice's own table switches back to the carried table, a source `’` in `[[ ]]` input keeps its word span, and the C API restarts a running call when a write sets rate, volume, pitch, range or intonation to the value it already has (#179).
- `-g` word gaps and a lengthener after a `_^_<lang>` switch in `[[ ]]` input, and the pause of a no-break space after an embedded command, match C (#179).
- The plain PCM paths of `EspeakNg` (`synth_streaming`, `synth_plain_raw`) skip the clauses set with `set_carried_clauses`, as the markup paths do (#251).
- `Synthesizer::synthesize_codes`, its streaming and marked variants, and `EspeakNg::synth_streaming_texts`, `synth_streaming_texts_with_events` and `synth_streaming_inputs_with_events` also skip the carried clauses. A voice without a data directory renders the clauses after them. `cgen::render` takes the `Resumed` cursor. A relative speed command in a skipped clause applies once. When the last carried clause ends inside a sentence, the sentence marks keep the start of the next sentence (#251).
- In a tone-number language (`zh`, `yue`, `hak`), a run of two or more digits after letters starts a new word and reads as a number in that language, as in C. Only a single digit stays on the word as a tone (#252).
- In `[[ ]]` input, a `_^_<lang>` word that names no phoneme table repeats the word before it, as C's stale `word_phonemes` does, and phoneme words keep the dictionary flag so a vowel is not reduced. A clause of phoneme words from several tables puts its tonic on the last vowel of highest stress in any of them (#249; two cases still differ from C: the text word `x` after an open `_^_en` switch in `de`, and such a `_^_<lang>` word right after a text word, which C makes repeat the text word).
- In `[[ ]]` input, a `_^_<lang>` word at the end of a span stays its own word when a text word follows, so `[[ h _^_de ]] a` reads `h (de) '@`, not `h(de) '@`. A lengthened fricative, nasal or liquid right after a switch is doubled, as C's `MakePhonemeList` does: `[[ _^_de h :: ]]` reads `(de)h h`, not `(de) h:` (#242; `[[ _^_de h ]]. world` still differs from C, see #262).
- In `[[ ]]` input, a `_^_<table>` switch selects only that phoneme table and keeps it up to the clause end, as C's `SwitchLanguage` does. Later phoneme words and text words read that table for stress, `;` linking, phoneme programs and the clause tonic. A code missing from the table becomes a schwa, as in `SetWordStress`. A dash after a vowel is no pause for stress: `[[a -]] the [[e]]` stresses `e`. A `-g` word gap now follows each phoneme word, and a word break inside a word takes a gap only when a sound follows it. A `-` or `:` with no phoneme before it takes no gap: `[[-||a ]] the`. The pause of a bracket counts as a phoneme, so `( [[- o]]` takes one. A `-g` gap also follows a word that switched language. None comes inside a hyphenated word such as `cat-cat`, nor before a symbol that `--punct` names at the clause end, such as `cat %`. A gap follows the pause of a bracket or quote that opens the clause, as in `( cat` and `"cat"`, except before `<sub>` alias text and in `(-cat`. A clause that holds only tags takes one gap. Voicing assimilation and phoneme programs read across `-g` gaps, as in C (`без кота` in `uk`, `[[_^_de]] dog cat` in `en`). `_^_base` names table 0, which C does not take as a switch. A switch keeps its table after the caller changes `dict_condition` or `exact_table` (#254; `_^_pt` in the `pt` voice still selects `pt-pt`).
- When `]]` follows a blank, the next word stays phoneme input unless it holds a lower-case letter, as in C's `TranslateClause`: `[[ a ]] IV` reads the phonemes `iv`, and digits, capitals, an English plural `s` and a hyphen join follow C (#259).
- A word of symbols after `]]` and a blank is phoneme input too: `[[ a ]] %5` reads `a` and `five`. After `_`, an apostrophe or a spaced or doubled dash, the next word can still be phoneme input. A phoneme word counts as a word with or without a sound, so an apostrophe or dash before it keeps its pause: `[[ a ]] '5` reads `'a_:_:`. A single dash right after `]]` is a phoneme word of its own, so the next word reads as text: `[[% ]]- %` reads `p3s'Ent`. A symbol word right before `[[` joins that phoneme text: `[[a ]]*[[@]]` reads `a *@`. The symbol word takes non-ASCII symbols too, and clause marks while the clause has no letter or digit: `[[]] !( a`. A `-` before a letter ends it: `[[]] (-cat` reads `k'at`. A last clause whose only words are phoneme input that gives no sound, such as `[[%]]` or `[[]]%`, keeps its end pause (#262).
- A clause places its tonic once, after the words of every language in it are joined, as C's `CalcPitches` does: `ru` `дом he` stresses `дом`, and `the he` stresses `the`. A hyphen joins the words around an empty `[[ ]]`, so `dog-[[]]t` keeps one language switch in `ru`, and a span that opens with a dash joins the word before it: `hello [[- a]]` reads `h@l'oU a` (#249).
- A dictionary phrase marked `$atend` applies when its last word ends the clause, as in C's `LookupDict2`, also before trailing marks and inside a run of words that switched language (#249).
- The last word of a clause is found as in C's `TranslateClause`, which steps back over ASCII brackets and quotes only. The stress and length of the last word change before a closing bracket, quote or apostrophe (es `a)`, fr `a'`, en `I know this “`), before a silent symbol such as `「`, and for an abbreviation such as `see Dr). Smith` (#239).
- Words that open with a consonant cluster are spelled out only in the languages where C tests for them. Aragonese, Catalan, Interlingua and Papiamento read `gran` and `flor` as words, and about 20 languages without settings of their own in C, such as Ligurian and Luxembourgish, no longer spell such clusters. After a spelled letter, an apostrophe ends the test, so Czech `ch'o` spells both `c` and `h` (#239).
- Brackets and quotes that a single hyphen or a clause mark joins share one pause, as in C: `(a)-(b)`, `"a"-"b"`, `(,(a`. A symbol whose name the voice cannot read is silent, such as `©` in German. A name from another language is read there: `€` in `ms` and `vi` says English "euro", not "euros". A word of a name can be a number or can have replacement text of its own, as in C's `TranslateWordWithBounds`: `🕙` in `de` says "zehn Uhr", and Mandarin names such as `☀` are read as words, not as noise. A name that a voice borrows from English stops after its first word, as in C's `Lookup`: `🟡` in `tn` says "yellow". A word of a name that the rules cannot pronounce starts with its letters, as in `🆒` in `da`. A symbol of several characters whose name opens with a word of another language is read one character at a time, such as the flag `🇸🇦` in `ps`. The `.replace` table of a language does not change its symbol names, so Japanese katakana names such as `🍎` are silent, as in C (#239).
- With `--punct`, a run of symbol names joins in `-x` up to the first `||` inside a name, as C's `MakePhonemeList` starts the clause there: `fr` `/:/` prints `barobl'ikd'Ypw'E~barobl'ik` (#212).
- With `-m -w --split=N`, an open `<voice>` and the tone flags of a voice carry to the next stdin line, as in C.
- The translator cache distinguishes `exact_table`, and the flutter pitch arithmetic wraps as C does on overflow.
- **Breaking:** `Translator::translate_ssml_continuing` takes an `&Entering` (voice and tone flags the text starts in) in place of the open voice name; `SsmlDocument::ending` returns it.
- In `[[ ]]` phoneme input, a stress mark moves to the next vowel of its word as in C, and a `_^_<lang>` switch selects the phoneme table named exactly like the language (outside the `pt` voice, `_^_pt` is the Brazilian table). (#179)
- The carried `End` events of a call that starts past the first clause leave out the skipped clauses.
- The capi test `a_panic_at_any_fault_point_of_synth_leaves_the_library_usable` counts the same fault points on every run. The carried synth state outlives `espeak_Terminate`, so what earlier tests left in it moved the audio length by a few samples and could change the number of audio blocks by one. Each run of the sweep now restores that state to its start, and the sweep fails when an armed point is never reached (#243, #247).
- A voice file's `breath`, `flutter` and `voicing` keywords wrap on extreme integers as C does, where a debug build panicked on `-2147483648` or `2147483647`. (#228).
- With `-m`, a `<voice>` that a stdin line leaves open still applies to the next line, as C's `InitText2` keeps the translator: `-x`, `--ipa` and `--stdout` read the next line in that voice. `Translator::translate_ssml_continuing` takes the voice a call starts in and `SsmlDocument::ending_voice` gives the voice it ends in. (#210).
- Hungarian 11 to 19 take the combining unit (`két`) before `ezer`, `millió` and `száz`, so `12000` reads "tizenkét ezer" as in C `LookupNum2` (#9).
- In `[[ ]]` phoneme input, a stress code with no vowel after it in its word is dropped, and a lengthener that opens a word lengthens the last phoneme before it, as in C `TranslateWord2`. `[[,::` is empty and `see[[::` is `s'i::` (#115).
- `_^_<lang>` words in `[[ ]]` phoneme input switch the phoneme table for the words after them, as C `SwitchLanguage` does. `[[ _^_de h _^_en b ]]` reads `(de) h (en) b`, nothing switches back at the end, and a switch to the table in use or before another switch is dropped. `PhonemeCode` has a new field `own_word` (#179).
- English treats a single letter other than `i` before a dot (`a.`, `x .`) as an abbreviation, so the clause ends in the short abbreviation pause and not a full sentence pause, as C `TranslateWord2` does. Non-ASCII letters (`ä.`, `é.`) still differ from C (#7).
- `espeak_SetParameter` called from the synth callback now reaches the rest of the running `espeak_Synth` call, as in C: the clause the callback is in and those before it keep the old value, and the clauses after it use the new one, for plain text and SSML. `espeakRATE`, `espeakWORDGAP` and `espeakINTONATION` match C's samples and events on a multi-sentence call (#193). `espeakPITCH`, `espeakRANGE` and `espeakVOLUME` change the rest of the clause the callback is in under C's wave generator; the port applies them from the next clause, so the clause itself differs from C. The capitals and punctuation modes reach only the next call, as in C. `EspeakNg::set_carried_clauses` lets a render continue a call from the generator state an earlier render left.
- `espeak_SetParameter(espeakINTONATION)` and `Parameter::Intonation` change synthesis as in C: a non-zero low byte sets the current voice's intonation group, which a later voice selection (by name, properties or file) drops. The full value is `option_tone_flags`, one value that both the parameter and the `intonation` keyword of every voice file write, so a voice's flags reach translation, outlive the voice and apply inside SSML `<voice>` changes. Bit `0x100` emphasizes words in capitals and `0x200` moves the emphasis to the penultimate stressed syllable. An explicit `0` clears a voice's tone flags. An `intonation` keyword loaded by an SSML `<voice>` stays for later calls, and `get_parameter(Parameter::Intonation)` returns only a value passed to `set_parameter` (#50).
- A bracket's pause now follows the symbols glued to the bracket (`"+a` says "plus", pauses, then `a`), and a silent word that receives a pending pause adds no second pause for an embedded command, as C `TranslateWord2` does (#173).
- `--ipa` prints an empty line, with no leading space and no lost newline, for a clause that is only the very short pause of a silent word, as C `GetTranslatedPhonemeString` does (#173).
- A bracket's pause that waits for a glued symbol is written after the switch back to the sentence's language (`(ar)_:`), as C `TranslateWord2` does (#173).
- Plain text ends its clauses where C `ReadClause` ends them: audio, phoneme lines, `Replace:` lines and events come from the same clause list as markup (#104). Long text without punctuation keeps every word and event (#25). `synth_with_events` reports C's source positions. A grouped number before an ordinal dot (`12 345.`) keeps its thousands, and a titlecase letter such as `ǅ` after a dot does not start a sentence, as in C.
- A soft hyphen or zero-width non-joiner is removed, or in Persian (`fa`) replaced by a hyphen or, for a tatweel, removed, before the clause is split, as C `IgnoreOrReplaceChar` does (#104). Persian reads `می‌روم` as C does, and a word event no longer counts a soft hyphen in its length.
- Further differences from C that the clause list exposed are fixed (#104). An English name that replaces a character or a switched number runs its phoneme programs, so `l` is dark before a pause. A character with no name in the list falls back to the rules only after both list keys. A clause of one word with no phonemes keeps both word ends. A no-break space that follows an embedded command does not open the clause. It is a word of its own, which takes the command's short pause. A word behind brackets starts after its own pause, and a backtick or full-width punctuation inside a symbol's word no longer moves the pause in front of that word.
- A no-break space (U+00A0, U+2007, U+202F) is an ordinary character and not a blank, as C's `iswspace` rejects it. A mark before one no longer ends the clause, so `a,` + U+00A0 + `b` reads `a# b'i:`, and digits on both sides of one are separate numbers. After a letter it is a silent word. At the end of a clause it is the last word, so the word before it takes no end-of-clause stress. A colon glued to a bracket or quote stays in its word, so `a(:b` reads `a# k'oUl@n_:_: b'i:`. A double hyphen is a pause whatever stands before it, so Greek `(--5` no longer names a minus sign. A clause mark before `\x01B` and a newline keeps the blank after it, so `(–\x01B \n+` pauses before `+`. A word or mark name read in another language takes the word gap of the clause's voice, as in C's `MakePhonemeList`. A letter named in another language starts after its own pause only when it follows a word handed to another voice, so `-v sv '中 क'` keeps the space before that pause (#222).
- A quote or spaced dash behind a no-break space (U+00A0, U+2007, U+202F) at the start of a clause keeps its pause, as C `TranslateClause` counts the no-break space as a word (#221).
- `文e.g. next` reads `e.g.` as "for example" like C: a dotted abbreviation that follows a letter of another alphabet is matched against the word list from its own first letter. `Pcm::parse_wav` uses saturating chunk arithmetic, so a chunk that declares `u32::MAX` bytes cannot overflow `usize` on a 32-bit target (#37).
- Fullwidth brackets and quotes (`（` `）` `［` `］` `｛` `｝`) stay silent words as in C `TranslateClause` instead of becoming ASCII brackets that pause (#175). A blank line after a word ends the clause in plain `-q` output, as the paragraph break does in C `ReadClause` (part of #7). A word that another language switches on again is respelled with no word end after its first letter's pause, as C `SpeakIndividualLetters` writes it (`_:(en)`). A closing quote glued after an apostrophe keeps its own pause when an unspoken mark such as `¡` follows it.
- A clause that opens with silent marks (`` ` ``, `(`, `"`) writes the word gap before its first word in `yue`, `cmn`, `vi` and `mn`, as C `MakePhonemeList` does (#163).
- Japanese text with kanji splits into words as C does: a kanji is its own word only where C sets `langopts.ideographs` (`zh`, `yue`, `hak`), and an abandoned word is spelled on the text after the voice's `replace` lines, so a voiced kana reads as the kana plus a spoken dakuten. Dotted letters after a letter of another script (`文e.g`) stay one word, a Han character after a non-letter starts its own word where the voice has no `ideographs`, and an abandoned word is spelled without its apostrophe where the voice gives the apostrophe no sound (#3).
- `Synthesizer::clause_session` honours `with_unspoken`: the session skips that many clauses across batches, as `synthesize_clauses_each` does (#24).
- With `espeak_SetPhonemeTrace` bit 3 set, SSML requests print the same `Replace:` lines as C (#82). `MarkupSynthesis` carries them in `replace_lines`.
- A run of symbols is one word read by the language's rules across the whole run, as in C: `a != b` says "not equals", and `/:/` stays one word. `!`, `,`, `;` and `?` inside a run no longer split it. With `--punct` the port still splits a run at an announced mark (`a != b`, `/:/`), where C keeps one word. An announced mark that neither the language nor English names, such as `【`, is silent, as in C (#6).
- Markup reads the English dictionary once per translator for characters the language leaves unnamed, not once per character (#176).
- SSML `<prosody volume>`, `<prosody pitch>` and `<prosody range>` scale the engine's volume, pitch and range (`-a`, `-p`, `-P`), as in C, not the defaults (#199).
- An unpronounceable word of more than 17 letters is spelled to its end, as in C, instead of switching to the spelling rules after 17 letters. Once the letter names fill the 200-byte word buffer, C drops the letters that no longer fit (#181).
- A letter named from another language's phoneme table, such as pt `м` or `ω`, counts as a word of its clause. So the word in front of it is not clause-final and gets no end-of-clause stress, as in C (pt `a м` reads `& si*'ilikU…`, not `'& …`) (#162).
- A word flagged `$combine` joins the next word and is read as one word, as in C, within the language's syllable limit: cs `na libora` reads `n'alib,oRa`, hu `nem tudom` reads `n'Emtudom`. A word that a list phrase or a joined word covers no longer gets its own `-k1` capital sound (#200).
- A hyphen between a word and a number is read as a word of its own, as in C: en `cat-1` and `COVID-19` pause before the number. An embedded command before the hyphen counts as blanks, so `x \x012T -1` no longer reads "minus", and a silent hyphen carries the command in a short pause (#177).
- In the reader path (`-m` or SSML), a punctuation name written right after a bracket, quote or other mark joins that mark's word, as in C: uk `a)…` no longer says "three dots", and `a*…` keeps the `*` mnemonic instead of reading "asterisk" (#135).
- An ordinal written with a suffix (`2nd`, `1000th`) counts as two words, as C splits it, so a following `and` or `or` gets its `$pause`: en `2nd and y` reads `s'Ek@nd_:_: and w'aI` (#5).
- `--stdout` and `-w` speak each line of stdin in default stdin mode, or of a FIFO given with `-f` (even with `--stdin`), as it is read, as C's `fgets` loop does, so audio reaches a pipe while its input is still open instead of after end of input. An embedded speed or pause on one line still applies to the next, and SSML is read line by line, as in C. `--stdin` without a FIFO `-f` still reads stdin to end of input (#24).
- In SSML, a foreign word spelled letter by letter inside brackets keeps the break before each letter: a word group read from the clause is never C's `sourceix` 0 word, even when its group count matches C's word count by chance (#133).
- A rule context that reaches the next word sees a symbol, bracket or lone `.` between the words, as C keeps them in the clause, and a spaced `-` or quoting apostrophe adds C's extra space: el `είχες . γιατί` reads `,iCes tel'i;a jat'i` (#100).
- cs, sk, is and pt replace the default Latin letter groups their rules use, as C `SetupTranslator` does: cs `což ahoj` reads `ts'oZ 'ahoj` (#100).
- The frame-sequence wavegen (`synthesize_frames_seq`, used by a voice with no data directory) plays the first 64 samples of each segment instead of silence, and moves the low harmonics towards the next table over C `Wavegen`'s range (#23).
- A symbol in a run of symbols reads only the first word of its replacement text, stressed on its own, as C `Lookup` does: `≡≡` reads "identical identical", not "identical to identical to". When the replacement word is not in the language's list, a language that has no name for the symbol switches the run to English, as C `LookupLetter` does (es and it `≠≠`) (#36).
- Devanagari vocalic R (`ॠ`) reads as C reads it (#99). Indic voices fill the letter groups of C `SetIndicLetters`. A syllabic marker after a vowel leaves that vowel unstressed, as in C `MakePhonemeList`. A word that opens with a language switch skips the word-start rule, as C `isWordStart` does. The first language's stress flags pick the clause tonic. es `ॠ` now reads `(hi)@rr`, not `(hi)'Vrr`.
- A syllabic marker that lowers a vowel no longer lowers its word's stress (#201). The consonants after that vowel keep the stress it had, as C `TranslateWord2` gives them, so en `ॠॠ` renders the same samples as C.
- An odd run of three or more hyphens before a letter joins the words, as C `TranslateClause` reads its last hyphen as a word join (#182). `two---three`, `two ---three` and `1---two` render the same samples as C.
- `-v "English (America)"` and the other catalogue voice names keep the voice's own language instead of falling back to the plain dictionary voice, and `-v "Chinese (Cantonese, latin as Jyutping)"` keeps its own `dictrules` instead of the plain Cantonese voice's (#21). `-P` and `Builder::range` reach the renderer as C's `EMBED_R` (#19).
- A voice file's `dictrules` keeps only the numbers 1-31, as C's `ReadNumbers` does, so `0` and a larger number no longer set a condition bit (#22). The library does not print C's `Bad option number` warning.
- `tests/cli_audio_options.rs` covers `--load` with a voice path longer than 39 characters, which the CLI already loads (#47).
- The unstressed-vowel pass in `MakePhonemeList` now uses the clause's last word stress, as C's `word_stress` does, so `-v ru "мама и наш театр"` renders the same audio as C (#20).
- `espeak-ng-rs -q --ipa` (and `-x`, `-X`, `--pho`) in default stdin mode prints each line's phonemes as the line arrives instead of waiting for EOF (#24).
- **Breaking:** `synthesize::VoiceParams` gains `user_range`, so a struct literal or exhaustive pattern of it needs the new field (#19).
- **Breaking:** `Encoding::from_name` accepts only the names in C's table, compared exactly: `utf-8`, `UTF8`, `ASCII`, `LATIN1` and `UCS-2` are now `Encoding::Unknown` (#147).
- **Breaking:** UTF-8 decodes as C decodes it, including the number of bytes consumed. `TextDecoder::new` and `TextDecoder::utf8` read their buffer as C reads an explicit length, so a multibyte character that ends it decodes to U+FFFD. The new `TextDecoder::terminated` reads a whole string; the C ABI and `espeak-ng-rs` use it (#147).
- Data paths, dictionary source paths and the file given to `espeak_SetVoiceByFile` need not be UTF-8 on Unix, and `espeak_Info` returns the data path's own bytes (#147).
- Dictionary rules evaluate their expect-verb and suffix-removed conditions (#147).
- Library tests run `espeak_cli` against the repository's data and use private temporary directories, and `dictionary_integration` asserts on what it reads. The golden and audio parity scripts honour `CARGO_TARGET_DIR` (#139, #150).
- Concurrent `tests/parity/parity.py` runs no longer execute a probe or load a Rust library link another run is rebuilding.
- `espeak-ng-rs --compile` reads the rule sources from the current directory, as C does, instead of the data directory (#97).
- `espeak-ng-rs --help` no longer claims that `--compile-debug` adds line numbers (#168).
- `espeak-ng-rs --load -v <path>` loads a path longer than 39 characters; C cuts it there (#47).
- `espeak-ng-rs -w` creates the file at the first write, so a synthesis that fails before its first audio leaves an existing file unchanged, and writes to a named pipe instead of failing on the header seek (#34).
- **Breaking:** `getopt::parse` takes `OsString` words and returns `OsString` arguments and positionals, so `espeak-ng-rs` opens file names that are not UTF-8. Off Unix, a name attached to its option (`-wPATH`, `--phonout=PATH`) is still converted lossily (#34).
- A vowel frame stretched past 255 steps keeps its length instead of wrapping (#18).
- **Breaking:** `compile_spect_seq`, `compile_wav_sample`, `SpectFrame::to_bytes_t` and `SpectFrame::to_bytes_t2` return a `Result` and reject input their fields cannot hold, and `SpectFrame::length` is a `u16` (#18).
- A voice file with `clarity` below -1 renders as `clarity -1` instead of panicking; C reads outside its peak array there (#17).
- `SynthGlobals::restore` from a clone of itself returns instead of deadlocking (#17).
- A `.` after a blank, an embedded command or the clause start and before a symbol (`.$`, `.〈`, `.¶`) belongs to that symbol's word, as in C, so hi and mr no longer read it as "dot" (part of #136).
- A lone `.` before a symbol hi or mr cannot name (`.´`, `.×`, `.′`) is silent with `-m`, as in C. `×`, `÷` and the primes join a symbol word, and a `.` between two symbols stays in it, so `.×#` and `#.×` are read whole in English (#136).
- Each render inside `with_isolated_state` starts from fresh synthesizer state, so two calls in one closure return the same audio as one call each (#28).
- `synth_streaming_with_events`, `synth_streaming_texts` and `synth_streaming_texts_with_events` deliver SSML clause by clause and stop rendering at the clause the callback refuses, instead of rendering the whole document first. With sound icons or post tempo or pitch they still render first, as does `synth_streaming` with markup (#27).
- Corrupt formant data wraps in the harmonic synthesizer as C's `int` arithmetic does, instead of panicking in debug builds (#45).
- A punctuation sound icon whose file fails to load is tried once per render, not once per occurrence of its character (#165).
- `espeak_SetPhonemeTrace` lines sent to stderr are flushed per line, so an aborting process keeps them as C does (#49).
- `espeak_SetVoiceByProperties` ranks voices by gender, age and variant as C's `SelectVoice` does; before, it used language, name and variant only (#41).
- `capi/scripts/package.sh` installs the `.dylib` as `libespeak-ng.1.dylib` and `libespeak-ng.dylib` on macOS instead of failing on the `.so` copy; the macOS path is untested (#43).
- `espeak_SetVoiceByProperties` keeps MBROLA voices among the candidates when `identifier` starts with `mb/`, as C's `SelectVoice` does. `capi/scripts/package.sh` resolves a relative prefix to an absolute path before it records the macOS install name and the `.pc` prefix.
- A panic in an `AsyncSynth` callback no longer hangs `synchronize` or later speech, and a poisoned lock no longer panics other callers (#53).
- A failed CLI, probe or engine run now fails the test, fuzz target, tool or benchmark that made it, and a masked difference from C that disappears fails its test. Debug tests that asserted nothing are gone, and `french_numbers` compares whole outputs with C (#150).
- The README, contributing guide, site and doc comments match the code on the data directory order, features, project layout, voice variants, panics and the golden ratchets' C requirement, and the missing safety notes are written (#152).
- The bundled-data examples delete only the temp directory they created, and `benches/bench.sh` reads this run's results from Cargo's target directory or fails. Five one-off debug examples and stale stub text are gone (#153).
- A zero-length or unreadable `phondata` file fails with an error that names the file; before, synthesis exited 0 with shorter audio (#102).
- Public functions no longer panic on extreme arguments: `set_parameter_relative`, a huge `WordGap`, a relative embedded rate, a voice `stressAdd`, an MBROLA line with a multibyte character at column 39, syllable stress of 8 or more in `calc_pitches`, and `change_tempo` at a sample rate below 65 Hz or a near-zero speed. `utf8_encode_one` returns `None` for a short buffer or a non-scalar code point, where it returned a byte count and panicked (#146).
- `scripts/publish.sh` exits non-zero for an unknown `--from` crate, a failing `cargo metadata` or a failing index query. Its preflight also fails when a data file has no owning data crate or two (#148).
- `--write-ceilings` of the golden, WAV and lint ratchets refuses to raise a ceiling; the golden ones take `--allow-raise`. The lint ratchet fails when a lint has no ceiling, and the parity gate reports a deleted ceiling key (#149).
- The Linux golden workflow runs every test target instead of a hand-kept list that missed 100 test files, and a release waits for it. CI's `cargo test` commands use `--locked`, and the lint job pins `clippy-sarif` and `sarif-fmt` (#151).
- The harmonic-table squaring in the built-in synthesizer is computed in 64 bits, so very loud overlapping formant peaks cannot overflow it.
- The engine reads the installed voice list once per synthesis call and loads the `+variant` parameters once per voice it builds; other modules still read these files themselves.
- The `bundled-espeak` build verifies the SHA-256 of the downloaded espeak-ng source and refuses a file that does not match.
- A release runs the CI jobs on the released commit first, and CI now runs the `bundled-data` tests, which no workflow ran before.
- CI now runs the `wav-analysis` tests (#126), the parity tests that waited for `ESPEAK_DATA_PATH` read the repository's data (#127), and the oracle comparison tests fail on `NotImplemented` (#128).
- Integration tests that skipped because one data file was missing now skip only when `espeak-ng-data/` is absent, and fail otherwise (#125). The C ABI tests do the same for their data directory.
- Unit tests that skipped because one data file was missing now skip only when `espeak-ng-data/` is absent, and read only the repository's data, not an installed copy (#141).
- `analysis::Pcm::parse_wav` returns an error for a truncated or short `fmt ` chunk instead of panicking or skipping it, and rejects non-PCM formats, including an extensible `SubFormat`. `Pcm::pitch_track` ends when `hop` or `fmin` is 0; `energy_envelope` and `avg_spectrum` no longer overflow on a huge `hop`.
- `--compile-phonemes` refuses to replace the `phontab` of a data directory that holds a `phonindex`. It rebuilds the table only, so overwriting an installed one garbled all later synthesis.
- With the `c-oracle` feature, `text_to_pcm` returns the port's audio instead of the C binary's, so the audio parity tests no longer compare C with C.
- `cargo clippy` passes with the `c-oracle` feature.
- A voice with a long or negative `echo` delay no longer panics (#16). C writes outside its echo buffer here; the port drops a write past the end, wraps, and treats a negative delay as none. A huge `VoiceParams::echo_delay_samples` and large relative embedded-command values no longer overflow.
- `mbrola::synthesize` feeds the phoneme script while reading audio, so a long script no longer deadlocks.
- `mbrola` runs with `-e` as in C, so a diphone the database lacks no longer cuts the audio short. A failed run is now an error instead of partial or empty audio.
- MBROLA voices installed system-wide (such as apt's `/usr/share/mbrola/en1/en1`) are found: `mbrola::find_database` follows C's lookup order, including `XDG_DATA_DIRS`, and accepts only non-empty files, falling back last to `<db>` in the current directory. Like C, it no longer looks for `mbrola/<db>/<db>`, `mbrola/voices/<db>` or `voices/mb/<db>` under the eSpeak data directory.
- `mb-*` voices write audio at the diphone database's sample rate (16 kHz for `en1`) instead of the built-in synthesizer's 22050 Hz, which played it fast and high. New: `mbrola::synthesize_with_rate`.
- `tokio_synth::synth` returns an error when its task panics or is cancelled, instead of empty audio at 0 Hz.
- Compiling a dictionary no longer drops the last character of a multi-word replacement ("grinning face" became "grinning fac"). A single-word replacement is now cut at the same length as a longer one, and the cut counts bytes as in C, so it may split a character.
- A truncated or malformed dictionary rule no longer panics rule matching.
- A file that `SoundIconTable::load_file` cannot load no longer occupies one of the 80 table slots, as in C `LoadSoundFile2`.
- Tests that passed without running now fail instead: the C event transcripts and reading events stopped silently at the first error, unit and integration tests that looked only in `/usr/share/espeak-ng-data` now read the repository's data, a voice that failed to load was dropped, and a cancel test could hang.
- A thousands-separated number of more than 32 digits that starts with 0, and a huge signed SSML `<prosody rate>`, also when a `<break>` follows it, no longer overflow. Debug builds panicked on both; release builds now group such numbers differently.
- Voice selection wraps the variant list to its first entry, as C `SelectVoice` does, so a request by gender or variant number picks the same voice as C.
- The packaged `espeak-ng.pc` reports the C version the ABI follows (1.53.0, `espeak_Info`) instead of the crate version, so `pkg-config --atleast-version=1.50 espeak-ng` passes; the release workflow checks it (#42).
- The C API page notes that `audio_position` can differ from C by a few ms, as `capi/README.md` already does (#52).
- `-m` and `translate_next_clause` (`espeak_TextToPhonemes`) end a clause at a dot before a lower-case word in the languages C does (`ka`, `mto`, `xex`) instead of reading on or naming the dot. Plain-text event positions in those languages follow the same clauses (#104).
- Phoneme events for the pauses of a clause that holds only an embedded command report the position after the clause text, as C does, instead of 0 (#104).
- A `?` or `‘` directly behind an embedded command is no longer read as an apostrophe through the command's letter, as in C (#104).
- A `-` behind an embedded command keeps the command's pause, and one that opens a clause before a digit reads as "minus", as in C (#104).
- A number behind a dash or bracket that opens a clause is no longer preceded by a word break when a blank stands between them, as in C (#104).
- An emphasized letter that is read by name, such as a Chinese character in an English voice, no longer takes the emphasis stress or lowers the word before it, as in C (#104).
- An emphasized symbol that is read by name, such as `+` or `#`, has the short pause before it that C gives every emphasized word (#104).
- An emphasized word that is read in another language now keeps its emphasis stress and pause, a symbol glued behind an emphasized word or number has a pause of its own, as does an emphasized symbol named by another language, and the pause falls between two words read in the same other language, as in C (#104).
- A tone language no longer lowers the stress before an emphasized word, as in C (#129).
- An emphasized symbol that another language names, such as `~` in an Amharic voice, no longer lowers the word before it, as in C (#130).
- A silent character behind a clause-opening bracket or dash no longer leaves a word break before a number, as in C (#137).
- Reader path: brackets glued to an opening dash, or to an announced bracket, share one pause as in C, instead of dropping or adding one (#134).
- Reader path: a silent word under emphasis, such as a quote or bracket, gets C's short pause before it (#131).
- Reader path: an emphasized word, or a symbol read as words such as `+`, from another language lowers the stress of the word before it, as in C (#130).
- Reader path: a silent character or bracket counts as a word, as in C: the pause behind it is kept, the word before it is not at the clause end, and a language switch closes on its own word (#143).
- Reader path: quote and dash pauses with no word between them keep the longest instead of adding up, and a number behind a clause-opening silent character has no word break, as in C (#143).
- A letter written against a number is read by the rules that look for the digit, as in C: `3a dog` keeps its letter name, and `5s` and `2000s` end in `z` instead of "ess". Also changes plain-text output (#144).
- Reader path: a word the rules abandon and respell letter by letter drops the pause of a bracket, quote or dash before it, as in C (#145).
- A quote inside a dictionary's replacement text pauses the next word, as in C: `mt km x` (#159).
- Reader path: a bracket or quote glued after an apostrophe pauses on its own, as in C: `x ') c` (#161).
- Reader path: a clause of silent marks ends its line after its pauses, as in C: `a,\n(')`.
- Phonemes typed in `[[ ]]`, and the punctuation names the SSML reader writes that way, keep their unstressed vowels, as in C: Portuguese no longer reads the announced name of `)` with reduced vowels (#104).
- Phoneme events raised before a synthesis call's first word keep the source position the previous call on the same engine ended at. C's `Generate` carries it the same way, but across the whole process (#104).
- With phoneme input on, `[[ma::]]` keeps its lengtheners, also in `translate_next_clause` (#104).
- A hanzi spelled out with SSML `say-as` on `cmn` and `yue` no longer has its pinyin or jyutping replacement text decoded as phoneme codes; a few, such as `雄` and `兒` on `cmn`, still differ from C. Phoneme programs that test for the first or second vowel count the phonemes as earlier programs left them, as C does (#104).
- Phoneme conditions on the first or second vowel apply to consonants as C does (Malayalam word-final chillu `ൿ` ends in `k`), and a spelled text-mode letter adds its rules reading after its name (`xex` `dd`). Both also change plain-text output (#104).
- `-m`, start-position speaking and `translate_message` keep only 10 ms after a text that ends in a clause of nothing but `_`, and count a sentence for a clause holding only a non-ASCII space such as U+2009, as C does (#104).
- A spaced or doubled dash adds no second pause while an earlier bracket or dash pause still waits for a word, so `a --- --- b`, `a ---- ---- b` and `a (- -- b` pause as C does. Also changes plain-text output (#104).
- A dash between blanks pauses only when a space is on both sides, so `a -\n b`, `a -\tb` and `a ---\n- b` pause as C does. Blanks after a newline count as that newline. A dash next to a blank line keeps its pause in plain text, where C ends a clause instead. Also changes plain-text output (#104).
- An embedded command between two brackets or quotes, as in ``` ` <cmd>{ ```, adds no extra short pause, as in C. Also changes plain-text output (#104).
- `-m`, start-position speaking and `translate_message` report word and sentence events as C does for a word that opens with an inserted phoneme (`ru` `рот`, `=`) and for the later parts of some multi-word entries after leading marks, such as `pl` `- . =` (#104).
- A two-word announced name is one word of phoneme text, as C writes it, so its second part is reported one character on (#104).
- An announced punctuation name keeps its word length after an announced bracket (`>b`), and one with no source position keeps the position of the clause before in phoneme events, as C does (#104).
- `-m`, start-position speaking and `translate_message` take word event positions and lengths from the words C cuts from the clause (`CalcWordLength`), including words whose letters a voice replaces (`hr`) and spelled words (#104).
- U+0085 counts as a space, as in C. A few plain-text inputs holding it report some word positions further from C until plain text moves to the same clause path (#104).
- `-m`, start-position speaking and `translate_message` report a word event for every letter of a word spelled out in another language (`mt` `שלום`), not only the first (#104).
- With `--punct` or `--capitals`, `-m`, start-position speaking and `translate_message` say each mark and capital once, and name a mark the language lacks in English, as C does; phoneme input after `_^_<lang>` is read from that language's phoneme table (#104).
- `--punct=<list>` on the command line no longer matches non-ASCII marks and reads at most 99 bytes, as C does (#104).
- An unknown mnemonic ends a `[[ ]]` word's phonemes, as in C, instead of being skipped, so a mark with no name in any language is silent under `--punct`. Also changes plain-text phoneme input and dictionary compilation (#104).
- A word the port adds, such as the `dash` of `3-4`, no longer takes the text position of a later word in word events and `text_to_ipa_words` (#104).
- The same paths keep the word event after a number whose reading ends in a pause (`ja` `3 b`) and for a switched word whose stress mandarin tone sandhi drops (`cmn` `好 x`) (#104).
- Format characters such as U+200B are never announced under `--punct`, a zero width joiner ends a word, and U+FFF9 to U+FFFB count as spaces, as in C (#190).
- A word written as phonemes, either typed in `[[ ]]` or an announced name that C writes that way, gets no emphasis pause or emphatic stress under an emphasis command, as in C (`--punct` `\x013F$`) (#190).
- Under `--punct`, text made only of punctuation marks phonemizes as in C. Names borrowed from English are words of their own around the language switch, and a `?` in `[[ ]]` stays a phoneme (#98).
- `text_to_ipa_words` gives a number glued to the next word its own entry: `8a` is `8` and `a`, `5%` is `5` and `%`, where the number's phonemes went to the next word before (#231).
### Changed

- **Breaking:** `[[ ]]` is text unless phoneme input is switched on, as in C without `espeakPHONEMES`. Rust callers that pass phoneme input, including to `Translator::text_to_ipa` and `translate_to_codes`, now call `set_phoneme_input(true)`; the free functions `tokenize` and `tokenize_opts` read the brackets as text unless `NumberGrammar::phoneme_input` is set. The C ABI follows the `espeakPHONEMES` flag of the last synthesis call, in `espeak_TextToPhonemes` and the phoneme trace too. The command line still switches it on (#104).
- `--max-runtime` holds back a verify build and the index wait (`VERIFY_MARGIN_SECS`, `INDEX_TIMEOUT`) before it starts a publish. A release chunk reports `remaining`, and `release.yaml` skips the chunks after the one that finished; `tests/publish/budget.sh` runs in CI against stub `cargo` and `curl`.
- The `homepage` of the root crate and the hand-maintained data crates (`-dict-ru`, `-dicts`, `-phonemes`) points to the documentation site.
- macOS tests run in the nightly `macOS nightly` workflow instead of on every push and pull request, because hosted macOS runners often never pick up the job (#92).
- Library tests that load voices through the shared `tests/repo_data` helper skip only when `espeak-ng-data/` is absent and fail on any other construction error. The converted tests also fail on translation and synthesis errors; the `wav-analysis` tests fail on empty or too-short audio and on missing voiced frames instead of skipping.
- The parity and golden scripts mark their MD5 and SHA-1 digests as not used for security; the values are unchanged.

### Removed

- Twenty one-off `debug_*` examples left from early porting; `debug_symbol` and `debug_suffix` stay.
- The library no longer reads the debugging variables `ESPEAK_DEBUG_RULES`, `ESPEAK_RS_DEBUG_STRESS`, `ESPEAK_RS_SPDUMP` and `ESPEAK_RS_DUMP_FRAMES`, so it prints nothing and writes no file on their account. `scripts/dump_c_frames.sh` and `scripts/compare_frames.py`, which compared the frame dumps, are removed.
- `scripts/publish_all_crates.py`; publish with `scripts/publish.sh` (#148).
- English no longer reads `8x10` as "eight by ten", `2^10` as "two to the power of ten" or `1980s` as "nineteen eighties". These readings were not in C. The text now reads as C reads it ("eight ex ten", "two ten", "nineteen hundred and eighty z"), and word events and `text_to_ipa_words` follow (#231).

### Added

- **Crates are renamed to `espeak-ng-oxide`** so they no longer collide with the upstream project's crates.io names: `espeak-ng` → `espeak-ng-oxide`, `espeak-ng-capi` → `espeak-ng-oxide-capi`, `espeak-ng-data-*` → `espeak-ng-oxide-data-*`. The library is still imported as `espeak_ng`, and the binaries keep their names.
- `espeak-ng-oxide-capi` is versioned with the library from 0.3.0 and released with
  it: the release workflow sets both to the same number.
- `EspeakNg::set_phoneme_events(enable, ipa)` (C `espeak_ng_SetPhonemeEvents`)
  turns on one `EventKind::Phoneme` per phoneme, plain text and SSML alike. The
  name is the mnemonic with `,`/`'` stress, or the IPA name the phoneme's
  program picks in context, cut to 8 bytes as C's event string is. Positions
  and samples follow C's `Generate`. `VoiceParams` gains `phoneme_events`.
- C ABI: the callback receives the engine's events as C does (`PLAY`,
  `PHONEME`, `MARK`, `SAMPLERATE` after a voice change, ...), grouped into 60 ms
  buffers by sample. `espeak_Initialize` options and `espeak_ng_SetPhonemeEvents`
  enable phoneme events; `espeak_SetPhonemeTrace` and `espeak_SetPhonemeCallback`
  receive one phoneme string per clause of plain-text and SSML requests.

### Changed

- **Breaking: `phoneme::table::compile_phontab` returns `Result<Vec<u8>>`.**
  More than 255 tables, or more than 255 phonemes in one table, is
  `InvalidData`, because the file stores each count in one byte.
- **Breaking: `soundicon::split_pieces` no longer loads SSML `<audio>`.** The
  parameters are unchanged. With `markup`, every tag and any fallback content
  stay in the text, and the clause reader loads the clip and the generator plays
  it. A caller that expects `Piece::Icon` for `<audio>` receives `Piece::Text`.
- **Breaking: `SynthEvent` and `EventKind` carry the fields of C's
  `espeak_EVENT`.** The values follow espeak-ng's own event transcripts:
  - `SynthEvent.text_position` is `u32` and counts characters from 1 (it was a
    0-based byte offset). `SynthEvent` gains `length: u32` (characters; 0 where
    unknown) and `sample: u64`, and is `#[non_exhaustive]`.
  - `EventKind::Word(n)` counts words across the message from 1 (it was
    0-based). `Sentence` becomes `Sentence(n)` and `End` becomes `End(n)`, both
    numbered from 1 as C numbers them.
  - New kinds `SampleRate(hz)`, always the first event, and `Play(uri)`.
  - `MsgTerminated` stays the last event with every position zero, as C's
    retrieval mode delivers it. Read the total duration from the PCM length,
    not from its `audio_position_ms`.
  - Plain-text word positions are heuristic (the input is scanned for word
    starts and paired with spoken words by index), and plain-text word `length`
    is 0. Remaining differences from C are tracked by `tests/c_events.rs`.
  - The C ABI crate delivers each event's `sample`, `text_position` and
    `length` as the engine reports them, sets `END` `num` to the number of
    sentences so far, and keeps a sentence at the position the engine gave
    it. A word whose `length` is 0 is measured in the text, as before.

### Removed

- **The crate-wide ban on unchecked indexing and `unwrap`.** The crate no
  longer denies `clippy::indexing_slicing` or `clippy::unwrap_used`, so nothing
  guarantees that the library does not panic on some input. The code holds
  1,707 unchecked indexing sites and 49 `unwrap` calls; `tests/lint/check.py`
  fails CI if either count rises; `dictionary::flags` and `error` still deny
  both. Seven modules (`dictionary::file`,
  `dictionary::transpose`, `phoneme::load`, `phoneme::source`,
  `phoneme::table`, `translate::cardinal` and `voices`) also no longer deny
  `clippy::cast_possible_truncation`.
- **Breaking:** the modules `translate::semivowels`, `synthesize::lang_prosody`
  and `synthesize::speech_player`.
- **Breaking:** the SSML text walker `translate::ssml` (`process_markup`,
  `process_markup_with_marks`, `process_markup_opts`, `strip_markup`,
  `document_prosody`, `Segment`, `Mark`, `SayAs`, `Prosody`) and
  `translate::ssml_to_speech_text`. Markup is read by the clause reader
  and `translate::ssml_driver`, as C reads it; nothing in the engine called the
  walker.

### Fixed

- **A multi-word dictionary entry takes its end-of-clause stress.** French "je
  sais parce que" ends `paʁskˈə` as in C, not `paʁskˌə`, and Hungarian, Latvian,
  English and Esperanto phrases follow the same rule.
- **C ABI: `espeak_GetCurrentVoice` returns the selected voice** after a
  `+variant` selection, instead of NULL.
- **C ABI: `espeak_TextToPhonemes` reads one clause per call** with the engine's
  clause reader, so wide, 16-bit and 8-bit text is no longer lost or resumed at
  the wrong place, and a changed voice or setting takes effect.
- **C ABI: start positions and `espeak_Synth_Mark` skip as C does.** Character,
  word and sentence starts count from 1, a mark means a real `<mark>`, and event
  positions refer to the whole text. After a character start, word numbers,
  some word starts and sentence events can still differ from C.
- **Compiling a dictionary without its rules source fails** and writes nothing
  (**breaking** for `compile_dictionary`, which used to accept it). The output
  is named after the voice's dictionary, so `en-us` writes `en_dict`.
- A very long SSML `<break>` no longer overflows.
- A streaming callback that asks to stop now ends plain-text synthesis. Markup
  streaming still renders the whole document first.

## [0.2.0] - 2026-09-05

### Added

- **The dictionary compiler reproduces upstream's.** `--compile` was measured by
  compiling each language's real `dictsource` with *both* compilers and speaking
  the same words through each result: **1144 of 1154 words across 80 languages**
  now come out identical (English alone went from 11/19 to 19/19). What was
  missing:
  - **Rule-context commands.** Every uppercase letter was encoded as a letter
    group; only `A B C F G H` and `Y` are groups (and through C's own
    `lettergp_letters[]` mapping, not alphabetically). `K` is "not a vowel",
    `D` a digit, `V` "if verb", `Z` non-alpha, `N` no-suffix, `W` spelling,
    `X` no-vowels, `J` skip-chars, `T` `$w_alt1`; `$unpr`/`$noprefix`/`$list`/
    `$w_altN`/`$p_altN` and the `P`/`S` prefix/suffix endings are encoded too.
    English "world" needs `w) or (K` → `3:`.
  - **Rule conditions.** `?n` / `?!n` compile to `RULE_CONDITION`; English uses
    225 of them.
  - **Rule and group ordering.** A group's rules are sorted by their phoneme
    string and identical pronunciations share one copy via `RULE_PH_COMMON`;
    groups are sorted long-name-first and same-named groups merge. The group
    order is load-bearing — the reader expects every multi-byte group sharing a
    first byte to be contiguous, and without it Czech `ý` and Polish `ę` were
    unreachable (`dobrý` → `d'obR`).
  - **`_)` becomes `RULE_PRE_ATSTART`**, which matches the true start of a word
    where a literal space does not.
  - **List-entry order.** C builds each hash chain by *prepending*, so a word's
    entries are written in reverse source order and the file's *last* definition
    wins. English `a` (`$nounf` then `a eI $atend`) and `to` depend on it.
  - **List keys** are lowercased (with `$allcaps` noted) and `U+xxxx` names a
    character, so `Louis` and `I` are found at all.
  - **`$text` / `$textmode` / `$phonememode`.** An entry marked `$text` gives
    replacement *text*, not phonemes — French `aujourd'hui  aujourdui $text` was
    being read as phoneme mnemonics — and a lone `$textmode` line switches the
    rest of the file. `roots`, `listx`, `emoji` and `extra` are read alongside
    `list`, in C's order.
  - **Group names** are truncated to two bytes (Danish `.group øs` *is* the `ø`
    group) and `0xNNNN` names a character code; non-Latin scripts write their
    groups by `groups3` index, as C does.
  - Over-long entries degrade to flags-only instead of failing the compile, and
    `phonSWITCH`'s language name is lowercased and dropped when it is the
    default voice.
- **`.Lnn` letter groups compile.** Ten of them are used by the shipped English
  rules (`_) c (L01Y` keeps `cl`/`cr` hard), and a rule whose group is undefined
  never matches. Definitions are emitted longest-item-first, as C does, and
  `Lnn` in a rule context encodes to `RULE_LETTERGP2` with the pre-context's
  reversed byte order.

- **Language configuration is read from the voice file** (the direction of
  upstream #1466, which proposes replacing the transcribed `tr_languages.c`
  tables with data). `pitch`, `intonation <n>` (22 shipped languages set it, and
  it selects which tune each clause terminator maps to) and `stressLength
  <l0…l7>` (20 languages) are now honoured. English (Scotland) is measurably
  shorter than the default voice and Lancashire longer, matching upstream's
  direction.
- **`dicts/` dictionary layout accepted** (upstream #2261). `dict_path` tries
  the flat `<data>/<lang>_dict` first and then `<data>/dicts/<lang>_dict`, so a
  data refresh that adopts the new layout doesn't break every voice.
- **Unicode compatibility (NFKC) folding of input** (upstream #2523), applied
  only to the 183 characters this port would otherwise **drop** — squared units
  (`㎏` → `kg`, `5㎏` → "five kilograms"), the remaining letterlike symbols,
  enclosed forms and ligatures. Characters it already reads better than their
  NFKC form (`™` → "trademark", `№` → "numero", circled digits, superscripts,
  full-width letters) are deliberately not in the table.
- **Fuzz-style parser robustness tests** (upstream #2441, which adds OSS-Fuzz
  dictionary targets). Every binary parser — `phontab`, `_dict`, `_phtrans`,
  `phondata` spectrum sequences — is fed random bytes, every truncation of a
  real file, and single-byte corruptions, and must not panic. Deterministic, so
  a failure is reproducible from its seed.

- **Foreign scripts are spelled, not switched, when upstream spells them.**
  A script without `AL_WORDS` in `tr_languages.c`'s `alphabets[]` (Cyrillic,
  Hebrew, Thai, Han, …) is read out with the current language's letter names:
  `en "хорошо"` → `x'a: 'o: 'Er 'o: S'a: 'o:`, byte-identical to upstream, where
  the port used to switch to Russian. `AL_WORDS` scripts (Arabic, Devanagari,
  Korean, Georgian, Tamil, …) still switch. A script with no letter names in the
  current language falls back to its own voice rather than being dropped —
  a deliberate divergence, since upstream says "Chinese letter".
- **`-X` (translation-rule trace) and `-D` (deterministic random mode).** `-X`
  ports `DecodeRule` and `DecodePhonemes`, printing `Translate '<word>'` or
  `Found: '<word>' [<phonemes>]  <flags>` and then `<score>\t<rule> [<phonemes>]`
  per matching rule, with a blank line between letter positions and the
  resulting phonemes last. Byte-identical to upstream for words translated by
  rules and for dictionary hits. `-D` pins the noise seed (`espeak_ng_SetRandSeed`,
  also exposed as `EspeakNg::set_rand_seed`); the port never seeds from the
  clock, so its output is reproducible either way.
- **Inline embedded commands are positional.** `\x01<n>S`, `\x01<n>P` and
  `\x01<n>A` now take effect from where they appear instead of being folded into
  the whole utterance, which is what makes **scoped `<prosody>`** work:
  `<prosody rate="50%">slow</prosody> fast` slows only "slow", as upstream does.
  The SSML element emits the same embedded commands upstream writes, and the
  values are clamped to the `-s`/`-p`/`-a` ranges.
- **`$flags` are compiled.** `dollar_flag_byte` maps every `mnem_flags` name
  (`$atend`, `$u+`, `$allcaps`, `$only`, …) to the flag byte the `_dict` format
  stores, so a self-compiled dictionary keeps its conditional entries.
- **The voice `tone` curve.** `set_tone_adjust` ports `SetToneAdjust`, and a
  `tone <freq> <height> …` line in a voice or `+variant` file now shapes the
  harmonic spectrum. It is applied *relative to the default curve*, so the
  standard voices keep the levels they were tuned at (see the code comment).

- **`klatt.c` fully ported** (`src/synthesize/klatt.rs`). The frame renderer is
  now a direct port of upstream's `parwave()` / `Wavegen_Klatt()` /
  `SetSynth_Klatt()` / `frame_init()` / `pitch_synch_par_reset()`, replacing a
  placeholder that ran a bare cascade off a phase counter. Cascade **and**
  parallel branches, the nasal antiresonator (`setzeroabc`, with C's `a == 0`
  guard), both glottal source models (impulsive doublet through `RGL`, and the
  "natural" quadratic pulse) at 4× oversampling, spectral tilt, open-phase
  breathiness, glottal skew, `DBtoLIN`, F0 flutter and the fade-in/out ramps.
  Verified against the C oracle on a sustained vowel through `-v en+klatt`:
  spectral-envelope **correlation 0.997**, RMS difference 2.4 dB. Ten unit tests.
- **MBROLA: the phoneme-translation compiler and the `.pho` writer.**
  `MbrolaTable::compile` ports `compilembrola.c` (the `phsource/mbrola/<db>`
  source format), `parse`/`to_bytes` the binary `<db>_phtrans` layout,
  `mbr_name` ports `GetMbrName` including all seven `control` bits (skip-next,
  match-previous, word-initial, no-cross-word, name-prefix, stressed-only,
  word-final), `write_pitch` ports `WritePitch`, and `translate` ports
  `MbrolaTranslate`. All 49 shipped `_phtrans` tables round-trip byte-for-byte,
  and the compiler reproduces the shipped `en1_phtrans` rows exactly.
- **`--compile-mbrola=<source>` and `--pho`.** The first compiles an MBROLA
  source into `<data>/mbrola_ph/<name>_phtrans`; the second writes the `.pho`
  phoneme/duration/pitch script instead of speaking. `Synthesizer::mbrola_phonemes`
  builds the phoneme list (mnemonics, types, stress, durations, and each
  syllable's pitch envelope) that `translate` consumes.
- **`mb-*` voices speak.** `voices::load_mbrola_voice` reads
  `voices/mb/mb-<db>` (its `mbrola <db> <phtrans>` directive and the
  best-priority `language` line), the CLI hands the `.pho` to the external
  `mbrola` binary, and — since neither that binary nor the diphone databases are
  shipped — falls back to the built-in synthesizer on the voice's own language
  with a clear warning instead of failing.
- **Incremental synthesis: `EspeakNg::synth_streaming` and
  `synth_streaming_with_events`.** Audio is delivered one clause at a time, as
  soon as that clause is rendered, so the first samples of a long utterance are
  available after its first clause rather than its last. Concatenating the chunks
  reproduces `synth()` exactly (asserted in `tests/streaming_synth.rs`); a
  callback returning `true` stops synthesis; sound icons, SSML and the tempo/pitch
  post-pass fall back to a single final chunk. `AsyncSynth` now renders this way,
  so its queue produces audio sooner.
- **`parallel` feature (rayon): `EspeakNg::synth_many`** renders a slice of
  utterances across the rayon pool, returning per-item results in input order.
- **`tokio-runtime` feature: `espeak_ng::tokio_synth`** — `synth` awaits a whole
  utterance and `synth_stream` returns a bounded `mpsc::Receiver` fed clause by
  clause, both off the executor via `spawn_blocking`, with backpressure and
  drop-to-cancel.

- **Chinese and Cantonese now speak.** Their dictionaries are compiled as
  replacement *text* (`你` → `ni3`), which reverses the meaning of
  `FLAG_TEXTMODE` (upstream `langopts.textmode`); reading the entries as phoneme
  codes produced gibberish (`你` → `qr`). With that fixed, plus **tone phonemes**
  (phSTRESS-type entries that carry a program — they were being dropped as stress
  markers), tone placement after the syllable's vowel, the `_|` inter-word gap
  (`langopts.word_gap`), tone digits staying inside pinyin words, and **Mandarin
  tone sandhi** (a port of `CalcPitches_Tone`'s Mandarin branch: default tones,
  `214`+`214` → `35`, `51`+`51` → `53`, neutral-tone levelling), `-x -v cmn 中文`
  is now byte-identical to upstream, as are 北京 and 请问; `yue 你好` matches too.
- **`Translator::text_to_ipa_with_terminator` / `EspeakNg::text_to_phonemes_with_terminator`**
  and the `ClauseTerminator` type — the Rust form of upstream's new
  `espeak_TextToPhonemesWithTerminator` (1.53.0). The phoneme string alone
  doesn't say whether the text ended a sentence, asked a question, or simply ran
  out; callers driving a phonemizer or prosody model need that.
- **Foreign-script text is spoken instead of dropped.** A run written in a script
  the voice doesn't read is translated by a voice that does — 22 scripts are
  routed (Latin, Cyrillic, Greek, Arabic, Hebrew, Armenian, Georgian, the Indic
  set, Sinhala, Thai, Myanmar, Ethiopic, Cherokee, Hangul, Kana, Han). `-v ru
  "привет hello"` had silently lost `hello`, in `--ipa` *and* `-x`; likewise
  `-v en "hello 你好"` and `-v en "hello مرحبا"`. Serbian is treated as digraphic
  (Cyrillic *and* Latin), and a word the current dictionary knows is never
  switched away. Includes upstream #2511's `alt_alphabet` hook, by which Arabic
  nominates Mandarin for Han ideographs.
- **Skin-tone emoji sequences** (`👍🏽`) are spoken as the base name plus the
  modifier name when the sequence has no dictionary entry of its own — they
  produced *no output at all* before. Matches upstream 1.53.0.
- **Subdivision-flag emoji** (`🏴󠁧󠁢󠁥󠁮󠁧󠁿`, `🏴󠁧󠁢󠁳󠁣󠁴󠁿`): the tag sequence is kept in the
  token, so they read "England" / "Scotland" instead of "black flag".
- **Stacked suffixes** (`SUFX_M`): `s's's` now keeps its stem (`ˈɛsɪz ɪz`), where
  the chain used to swallow it. Bounded at 50 iterations — upstream left this
  loop uncapped, which is how a 440-byte `s's's…` smashed its stack (#2495).

### Changed

- **Faroese and Pashto are published as their own dictionary crates**, joining
  Russian outside `espeak-ng-data-dicts`. The regenerated dictionaries are much
  larger, and all three inside the aggregate would have taken it to 8.9 MB
  against a 10 MB crates.io hard limit; it now sits at 4.80 MB with 120
  languages. `bundled-data` depends on all three, so "every language" still
  means every language — a new test walks the actual crate set to prove it.
- **Standard voices no longer render through the Klatt engine.** The run
  dispatcher routed to Klatt whenever a frame carried `FRFLAG_KLATT` — but that
  flag only means "this frame carries the extra parallel-resonator parameters",
  and *every* shipped `en` frame has it, so all standard voices were being
  synthesized by the wrong engine. C routes to Klatt only when the voice sets
  `klattv[0]` (`-v en+klatt`), and the port now does the same. Measured against a
  locally built upstream binary over an eight-sentence sweep, the spectral
  envelope moved **4.19 → 2.79 dB RMS difference** (correlation 0.938 → 0.945);
  on "hello world" alone, 14.17 → 4.61 dB.
- **`frame_to_peaks` sets peak 7's height.** C's `SetSynth` runs
  `for (ix = 0; ix < 8; ix++)` for `height` while frequencies stop at peak 6; the
  port stopped both at 6, leaving the fixed 7800 Hz peak silent. Measurably
  neutral on the shipped data (`fheight[7]` is 0 there), but the loop now matches.
- **`klattp2` is indexed correctly.** It continues `klattp` from index 5 —
  `Kopen, AVp, Fric, FricBP, Turb` — so frication amplitude is `klattp2[2]`; the
  wavegen voiced/noise decision was reading `klattp2[1]` (AVp) as `Fric`.

- **Bundled data refreshed from eSpeak NG 1.52.0 (Dec 2024) to upstream `master`
  `f135499` (1.53.0-dev, 2026-09-01)** — 432 commits of language data. The data
  directory now carries **123 dictionaries** (was 114) and **151 voices**, adding
  `ab, crh, fo, kaa, lij, mn, ps, rup, xex`; six of those already had voice files
  bundled, so `--voices` advertised them while `-v crh` failed with "dict not
  found". Every advertised voice now speaks (regression test:
  `every_advertised_voice_can_speak`). Also brings updated `de, en, es, fa, fr,
  he, hu, ko, ku, pt, ru, sv, th, tlh` and the CLDR 33.1 → 48.2 emoji/symbol data
  (66 languages updated, 28 newly covered). The `data-crates/` sub-crates and the
  generated feature list were regenerated to match.

  Two test expectations moved with the data and were re-verified against a
  locally built upstream binary of the same revision: German `zwanzig` is
  `tsvˈantsɪç` (was `…ɡʰ`), Portuguese `primeiro` is `pɾimˈeɪɾˈʊ` (tap).

### Fixed

- **The bundled data crates ship the dictionaries they claim to.**
  `espeak-ng-data-dicts`, `espeak-ng-data-phonemes` and
  `espeak-ng-data-dict-ru` were snapshots taken before the dictionaries were
  regenerated, so they still carried the old `en_dict` (168K, not 182K), the
  old `phondata`/`phontab`/`phonindex`, and an `ru_dict` half a megabyte short.
  Because they also still carried their old version numbers they were already
  on crates.io, so a publish run would have skipped them as "already
  published" and shipped stale dictionaries under a fresh release. All three
  are resynced. Every crate in the workspace now moves to 0.2.0 together, so a
  version number can no longer be shared by two different sets of bytes.
- **Abkhaz, Ligurian, Mongolian and the Pashto variants can be selected at
  all.** Their `lang/` voice files (`lang/cau/ab`, `lang/roa/lij`,
  `lang/xgn/mn-f`, `lang/ira/ps-x-{northwest,southeast,yusufzai}`) were never
  added to `espeak-ng-data-phonemes`, so those dictionary crates had no voice
  to load. Two superseded hand-written Pashto voices (`voices/ps`,
  `voices/asia/ps`) that upstream does not have are removed.
- **The `install_bundled_data` doc example compiles.** Its
  `EspeakNg::with_data_dir` arguments were the wrong way round; the example is
  only compiled when the `bundled-data` feature is on, which is why it went
  unnoticed.
- **The voice file's `replace <flags> <old> <new>` substitutions run.** Fourteen
  shipped voices use them; Russian's `replace 03 a a#` is what makes a
  word-final unstressed `a` into `a#` (`дела` → `d;'ela#`). The flags select
  word-end only, word-start only, and "not in a stressed syllable", and a `NULL`
  replacement deletes the phoneme.
- **A stress condition asks about the phoneme it names.** `nextVowel(isMaxStress)`
  was being evaluated against *this* phoneme's stress, so Russian "мама" came out
  `m'ama#` where upstream has `m'Ama#`. `Neighbours` now carries the previous and
  next-but-one syllables' levels too.
- **A rule's post-context can reach past the word boundary.** C's matcher walks
  the whole clause, so `_) o (_C` reads the Portuguese article "o" as `U` before
  a consonant-initial word; the port translates a word at a time, and now carries
  the next word's opening into the rules buffer. Composed multi-word numbers get
  it too, so French "vingt et unième" keeps the liaison `t`.
- **`$abbrev` with no pronunciation spells the word out**, as C does — English
  `usa  $abbrev` is `j,u:,Es'eI` — with upstream's spelling stress (every primary
  but the last demoted to secondary) and its letter-name lookup order (`_a`
  before the word "a").
- **A word with no vowel is spelled letter by letter** (C's `Unpronouncable`
  path): "BBC" is `b,i:b,i:s'i:` and a bare "km" is `k,eI'Em`, while "street",
  "brown" and German "schnell" are read normally. `LOPT_UNPRONOUNCABLE` and
  `max_initial_consonants` are transcribed from `tr_languages.c`.
- **The unpron test's own gate was inverted**: it read the outer flag rather than
  the copy `RULE_PRE_ATSTART` clears, so every rule was skipped and the test
  could never see a match.
- **A digit takes its combining `_<n>a` form before a scale word.** German reads
  100 as "einhundert" and 1000 as "ein tausend" but 1 as "eins"; it also keeps
  the "ein" that the port used to omit (upstream sets neither
  `NUM_OMIT_1_HUNDRED` nor `NUM_OMIT_1_THOUSAND` for German).
- **`phonX1` is a marker, not a sound** — C reads it as "double the next word's
  initial consonant" and keeps it out of the phoneme list, where the port spoke
  it and printed a stray `_X1` (Finnish `k'aikIlle_X1`).

- **Per-language stress placement is transcribed from `tr_languages.c` instead
  of guessed.** The old table was one ad-hoc match whose catch-all reset
  `stress_flags` to zero, so the flags table below it reached almost nothing.
  Bulgarian, Esperanto, Indonesian, Malay, Macedonian, Romanian, Swahili and
  Azerbaijani had the wrong rule outright (Latvian stressed the second syllable
  of "pasaule", Armenian the first of "բարեւ"), and Croatian, Hungarian,
  Georgian, Serbian and Bosnian silently lost their flags. `unstressed_wd1` /
  `unstressed_wd2` are now set for the eleven languages that override them, and
  Russian/Ukrainian get the `S_NO_AUTO_2` that `Translator_Russian` sets.
- **`SUFX_Q` — "don't retranslate".** When a suffix rule carries `q` and the
  stem isn't in the dictionary, C keeps the phonemes the *whole word* produced
  rather than re-running the rules on the stem. Italian "casa" matches
  `@C) a (_S1q`, and retranslating lost both the intervocalic `A) s (A → z` and
  the open/close `o` distinction (`k'asa m'Olto` for `k'aza m'olto`).
- **Inter-word pauses** (`MakePhonemeList`'s `sourceix` block): `langopts.
  vowel_pause` inserts a break between two vowels across a word boundary
  (Italian `bUondZ'O@-*no_| a`), before any vowel-initial word, or after a word
  ending in a consonant; `word_gap & 7` then sets a minimum for every boundary,
  including the one before the clause's end. The `words <gap> [vowel_pause]`
  voice directive is read too — Latin's `words 2` is what puts a short pause
  after every word (`s'alwE_ m'UndE_`).
- **`$pause` and `$brk`** put a pause *before* a word, as C's `pre_pause` does:
  Swahili's `za  $u $brk` gives `hab'aRi_! za`.
- **A hyphen between two letters joins the words it separates.** Each part is
  still looked up on its own — so "well" and "known" keep their own stress — but
  they are spoken as one word: `wˈɛlnˈəʊn`, not `wˈɛl nˈəʊn`. Likewise
  "twenty-two" (`tw'Entit'u:`), "state-of-the-art" and French "allez-vous".
- **`LOPT_IT_LENGTHEN`**, which was parsed and never applied: the `:` length
  mark is dropped from a syllable that isn't stressed enough to keep it (bit 0)
  or that isn't the word's most stressed (bit 4). Slovenian's rules give every
  `o` a length mark and only the stressed one keeps it — `d'O:bRO`, not
  `d'O:bRO:`.
- **`isFirstVowel` / `isSecondVowel`** are evaluated instead of always being
  false. Malayalam's `a` keeps its full quality in a word's first syllable
  (`hal'o:`, not `h@l'o:`).
- **`phonX1` is a marker, not a sound.** C reads it as "double the next word's
  initial consonant" and keeps it out of the phoneme list; the port spoke it and
  printed a stray `_X1` (Finnish `k'aikIlle_X1`).
- **The Cyrillic `Y` letter group** no longer carries Russian's additions in
  every Cyrillic language. `SetCyrillicLetters` puts only `ь ю я ё` in it;
  `Translator_Russian` adds `е и є ї` for Russian and Ukrainian alone, and
  applying those everywhere palatalised Bulgarian's `в` before `е`
  (`zdr'av;ej` for `zdr'avej`).
- **A composed word's own stress marks are honoured** (C's `GetVowelStress`
  always reports the primary it finds). The port had an exception for composed
  entries that gave Albanian "21" and Spanish "1º" a second primary stress.

- **`--ipa` is rendered from the clause's phoneme list, as upstream does.** It
  used to render each word on its own, so it could not see a cross-word
  allophone and had to guess a phoneme's IPA name from its mnemonic. It now
  ports `GetTranslatedPhonemeString(espeakPHONEMES_IPA)` and the `use_ipa` half
  of `WritePhMnemonic`: the same list `-x` prints, with each phoneme's name
  taken from **running its bytecode program** with real neighbours. A
  32-language sweep went **20/32 → 32/32**, and a wider 84-phrase corpus
  46 → 58. Concretely:
  - cross-word allophones appear (`es` `bwˈenos ðˈias`, `pt` `bˈõn dˈiɐ`,
    `uk` `prɪβˈiːd̪ zβˈiːt̪`);
  - a name can depend on context (`it` `*` is `r` between vowels, `ɾ`
    elsewhere) or simply differ from the mnemonic (`tr` `R` is `r`, not `ʀ`;
    `es` `i;` is `i`, not `iʲ`);
  - the mnemonic fallback is C's, character for character, so French keeps the
    `-` of its reducible schwa (`lˈə-`).
- **Stress-conditioned phoneme changes** (`ChangeIfDiminished` and friends) are
  now evaluated by the interpreter against the syllable's real stress level, a
  port of `StressCondition`. Previously any non-primary vowel was reduced, which
  is too coarse in both directions: English "unseen" kept its unreduced `ʌ`
  upstream (that syllable is *unstressed*, not *diminished*) while Russian
  "молоко" does reduce to `mʌlʌkˈo`. The gate C applies alongside it is ported
  too — a word the dictionary *list* pronounces keeps the phonemes it was given
  unless the language sets `LOPT_REDUCE & 1` (only Italian does), which needs a
  faithful `FLAG_FOUND`: a flags-only `$` entry leaves the rules to pronounce
  the word and does **not** count.
- **`prevPhW` / `nextPhW` no longer see across a word boundary.** The
  code-list passes never set "this phoneme starts a word", so Dutch's
  `IF prevPhW(x) THEN ChangePhoneme(NULL)` deleted the `ɣ` of "twintig graden",
  and a composed number assimilated across its internal `END_WORD` ("1km" →
  `w'0N k'Il@m,i:t3`).
- **A spoken symbol between two words is its own word**: "cat.Dog" reads
  `kˈat dˈɒt dˈɒɡ`, and German "3.14" `dɾˈaɪ pˈʊŋkt fˈɪɾtseːn`, where the three
  words used to run together.
- **Number words honour the voice's `dictrules`**, so European and Brazilian
  Portuguese pick their own `?1`/`?2` variants of `_14`.
- **Non-phoneme markers are dropped before synthesis' look-ahead window**, where
  one used to sit between two real phonemes as a spurious `code == 0` and break
  their coarticulation.
- **The voice tone curve's shape is applied.** The curve was being divided by
  the default curve *per index*, which cancels it exactly; it is now divided by
  a single constant, so the default curve's 3.8 dB tilt between its
  low-frequency and high-frequency values survives. An eight-sentence spectral
  sweep against the oracle: 2.22 → **2.17 dB** mean envelope difference,
  correlation 0.968 → **0.970**.
- **Every language's `-x` output now matches upstream.** A 32-language sweep of
  two-word phrases went from 23/32 to **32/32 byte-identical**:
  - **Secondary-stress placement.** Greek had `S_NO_AUTO_2`, which upstream does
    not set (`kalim'era` for `k,alim'era`); Czech and Slovak were missing
    `S_FINAL_DIM_ONLY | S_FINAL_NO_2`; Korean had no arm at all and fell to the
    default rule instead of `STRESSPOSN_2LLH`; the Japanese arm invented settings
    upstream doesn't have. `stressOpt <bit…>` is now read from the voice file,
    which is how Finnish, Estonian, Latin and Ligurian configure their stress
    entirely — Finnish stopped putting a secondary stress on its final syllable.
  - **Regressive voicing assimilation** (`SetRegressiveVoicing`) is ported, so a
    consonant cluster takes the voicing of its last member: Ukrainian `світ` is
    `zB'i:t[`, and with the word-boundary bit unset the assimilation crosses
    words (`привіт світ` → `pRIB'i:d[ zB'i:t[`).
  - **Russian stressed vowels.** The code path resolved a *stressed* vowel from
    stress alone, upgrading `е` to `E` everywhere; the allophone depends on the
    neighbours (`n;'et` after a soft consonant but `'EtV` word-initially), which
    the context-aware pass already gets right.
  - **Mandarin third-tone sandhi joins its pair.** 你好 reads as `ni35X'Au214_|`
    — one inter-word gap, no stress on the first syllable — where the port
    emitted two separate words.

- **The speech-rate model.** `-s` mapped linearly (`175 / wpm`), so slow rates
  over-stretched badly: `-s 80` ran 2.4× upstream's duration and `-s 300` 0.55×.
  Upstream's `speed_lookup` table is now ported, with a fitted affine model for
  the share of an utterance that doesn't follow it (recorded consonants, fixed
  pauses). Measured against the C binary: 80 wpm 1.07×, 120 wpm 1.03×, 175 wpm
  1.05×, 250 wpm 1.15× — and at the default rate the port is now within 5 % on
  a five-sentence sample instead of ~14 % long. The old `RATE_CALIBRATION`
  constant and wavegen's second, separate application of the rate are both gone.
  Inline `\x01<n>S` and scoped `<prosody rate>` use the same curve.

- **A voice's `pitch` line was ignored, and `formant_factor` was hardcoded**
  (upstream #2524). Every voice used a literal `pitch 82 118` for its base F0
  and never shifted its formants, so `lang/gmw/af`'s `pitch 63 120` and the
  MBROLA voices' own pitch lines did nothing. The voice file is now read, and
  the reference for `formant_factor` is *derived* from C's `VoiceReset`
  (`pitch_base = 0x47000` → 80) rather than repeated as a literal — which is
  #2524's point: C's own `(pitch1 - 82)/82` no longer matches its default.
- **A vowel's pitch was flat across the syllable.** C advances `wdata.pitch`
  every `STEPSIZE` samples, so its contour glides (97→117→105→95→85 Hz over a
  sentence); the port held one value per syllable and produced plateaus. Vowels
  now glide through their syllable's envelope, and the following consonants
  carry the syllable's *end* pitch. Eight-sentence spectral sweep: 2.52 → 2.47 dB
  mean envelope difference, correlation 0.961 → 0.963.
- **A regional voice with no phoneme table of its own failed to speak.**
  `EspeakNg::with_data_dir("en-GB-scotland", …).synth(…)` returned
  `VoiceNotFound`: the audio path used `select_table_by_name`, which has no
  locale fallback, where the phoneme paths use `select_phoneme_table`.
- **`AsyncSynth::cancel` could deliver a whole further clause.** The cancel flag
  was only checked between `CHUNK_SAMPLES` pieces, so a clause already rendered
  went out anyway. It is now checked before any chunk is handed to the callback
  — the guarantee upstream #2288 makes for the audio device.
- **MBROLA `.pho` used the default male pitch for every database.** `mb-de1`
  declares `pitch 140 220` and `mb-la1` `pitch 82 117`; both got the same
  targets. The voice file's own pitch now drives them (upstream #2501/#2516 are
  about MBROLA output quality, and this is the first thing that makes it wrong).

- **Accented letters never matched a letter group.** C's `IsLetter` folds a
  letter through `remove_accent` before testing group membership, so `í` counts
  as a vowel because `i` does. The port indexed `letter_bits` by the raw code
  point, so every `A`/`C`/`Y`-style rule failed on an accented letter. Spanish
  `día` came out as `d` — the word was truncated after its first letter — and
  French `s` between vowels didn't voice when the second vowel was accented
  (`divisé`). The 414-entry table is now transcribed from `dictionary.c`.
- **`-x` printed raw `phonSWITCH` markers.** `-v ru "привет hello"` produced
  `p@-r;iv;'Et _^_Qts` instead of `p@-r;iv;'et (en)h@l'oU(ru)`: the formatter
  still used the old `"SW"`-mnemonic check. `translate_to_codes` now resolves a
  switch into the target language's codes wrapped in markers, and `format_x`
  loads that language's phoneme table to print them. Consecutive switched words
  share one group, as upstream does.
- **Post-passes rewrote switched-language codes with the wrong table.**
  `resolve_virtual_phonemes_in_codes` and friends ran over the whole clause, so
  Arabic `H` inside an English clause printed as `d` (`(ar)mRdb'a:` for
  `(ar)mRHb'a:`). They now skip `phonSWITCH` regions. Arabic, Hindi and Korean
  switched output is byte-identical to upstream again.
- **Conditional dictionary entries were unconditional.** `word_to_phonemes`
  passed `lookup_symbol: true` for ordinary words, which disables the `$atend`
  gate, and never set the capitalisation flags. English "a" therefore read as
  the letter name `ˈeɪ` everywhere instead of reducing to `ɐ` in running text,
  "to" stayed `tuː`, and "I" kept primary stress (its entry is gated on
  `$allcaps`). Clause position and capitalisation are now passed through.
- **A dictionary replacement was cut to its first word in a spaceless script.**
  The textmode expansion split on whitespace; Thai and Chinese replacement text
  has none, so `th 👍` read two syllables of a four-word phrase. It is now
  tokenized like ordinary input — `th 👎` is byte-identical to upstream.
- **A rules line with a post-context but no phoneme column compiled wrong.**
  `c (q` means "c is silent before q"; the compiler took the last column as the
  phonemes and made it "c is pronounced /q/", so a self-compiled English
  dictionary mispronounced "cat".
- **`klattp2` was indexed one slot short** — it continues `klattp` from index 5
  (`Kopen, AVp, Fric, FricBP, Turb`), so frication amplitude is index 2; the
  voiced/noise decision was reading `AVp`.
- **A clause break left stray spaces at the ends of `-x` lines** (`'eI \nb'i:`).

- **Context-dependent phonemes now follow each language's own definition.** `d#`,
  `t#`, `z#` and friends are defined per phoneme table as conditions plus
  `ChangePhoneme` instructions; the port hardcoded English's
  `prevPh(isVoiced)` rule for every language. With the refreshed Portuguese
  rules that made `dente` → `tˈẽŋty` instead of `dˈẽntɨ`. The phoneme's actual
  program is now interpreted (`interpret_phoneme_ctl` in "PhonemeList mode",
  where the first `ChangePhoneme` wins and ends interpretation, as in
  `synthdata.c`), and the resolution is applied on the **codes** path too, so
  `-x` and the synthesizer see the resolved phoneme like upstream: `-x -v pt-br
  noite` → `n'oItSy`, `-x -v de zwanzig` → `tsv'antsIC`.
- **Voicing assimilation across the word boundary.** Those conditions may look at
  the *next word* (`nextPh`, unlike `nextPhW`): Portuguese coda `s#` gives
  `os amigos` → `uz ɐmˈiɡʊʃ` but `três` → `tɾˈeʃ`. The renderer had no
  cross-token context, so the token-final phoneme always took the voiceless
  branch.
- **A voice's `phonemes <name>` directive now outranks its language tag** when
  selecting the phoneme table. The table literally named `pt` is the *Brazilian*
  one, and `pt` (Portuguese (Portugal)) declares `phonemes pt-pt` — so European
  Portuguese was reading with the Brazilian table.
- **`-x` accepts regional locales.** The mnemonic path selected the table by bare
  tag, so `-x -v pt-br` failed with "phoneme table 'pt-br' not found" after the
  same voice worked in `--ipa`.
- **Sinhala ZWJ conjuncts** are one cluster again: `ක්‍ර` → `kɹˈɐ`, not `k ɹˈə`.
  A joiner between letters is part of the word (upstream fixed the same bug).
- **Russian decimal fractions** are read as fractions: `0,25` → "ноль и двадцать
  пять сотых", not "ноль и два пять". Feminine numerators and the
  singular/plural scale word follow the language's own `_0Z<n>` / `_0Z<n>s` and
  `_1f`/`_2f` entries, so Hungarian gets its "tized" too (upstream
  `NUM_DFRACTION_5` / `NUM2_FRACTION_FEMININE`).
- **Composed number entries take end-stress promotion on their last word**, so
  Portuguese `101` reads exactly like `cento e um` (`sˈẽŋtʊ i ˈũŋ`), not with an
  unstressed final word.
- **Chinese tone digits stay in the word** (`你` → `ni3`), instead of splitting
  into a syllable plus the number three.
- **Word boundaries inside `[[…]]`**: `[[h@l'oU w'3:ld]]` ran together as one
  word in `-x` and in the audio.
- **Stress flags now come from upstream's table** for every language the port
  doesn't configure by hand: they were set in only seven arms, so the rest ran
  with none. Basque needs `S_FINAL_VOWEL_UNSTRESSED` to move the stress off a
  word-final vowel — `kaixo` is now `kˈaɪʃo` and `etxe` `ˈetʃe`, both
  byte-identical to upstream. The port's own tuned values still win where it has
  them, since those compensate for differences in its stress fill.
- **An explicit stress mark now wins over the placement rule**, as in C, where
  `GetVowelStress` reports it for every language and the rule is then skipped.
  The port only honoured that for Lojban-style languages, so Crimean Tatar — a
  language with no entry in C's table at all — stressed *both* syllables
  (`s;'el;'Am`); it now matches upstream byte-for-byte on `selâm`, `merhaba` and
  `kitap`. Composed number words are exempt, so `pt "101"` still stresses its
  last word.
- **The default stress rule matches C**: penultimate (`STRESSPOSN_2R`) with
  `unstressed_wd2 = 3`, not first-syllable with 2. That default applies to every
  language the port doesn't configure explicitly.
- **`stressRule` is read from the voice file** (`stressRule <rule> [wd1] [wd2]`),
  which is how ~15 languages are configured upstream — Basque, Cherokee, Latin,
  Quechua, Finnish, Estonian, Arabic and others — instead of in C's language
  table.
- **Every Vietnamese syllable carries a tone.** `CalcPitches_Tone` gives a
  toneless syllable the default tone (`phonDEFAULTTONE`) and turns the
  clause-final one into the falling tone 7, so `xin` is `s'i1n` and `xin` alone
  `s'i7n`. Vietnamese and Mongolian also got their `langopts.word_gap` (`_|`
  between words), which Chinese already had: `vi "xin chào"`, `"tôi"` and
  `"Việt Nam"` are now byte-identical to upstream.
- **Afrikaans, Georgian and Kazakh had the wrong decimal separator** — they read
  "3,14" as two numbers and use the period, as upstream does. `af "3.14"` is now
  byte-identical.
- **A period ends a sentence only before a capital.** `one. two` is one clause
  upstream (the period is silent), `one. Two` is two; `?` and `!` always break.
  The port broke on every period, so `-x` printed an extra line for "etc. and",
  "5. item" and any decimal-looking text. A comma directly between two numbers is
  likewise a separator, not a clause break (`en "3,14"`).
- **Thai tones land on their syllable.** Tones are attached one per vowel, the
  way C keeps them as a field on the vowel: a tone written after the syllable is
  pulled back over the coda (Mandarin `w'u@35n`), a tone written *ahead* of it
  attaches to the following vowel (Thai `kh,a5?…`), and a syllable that already
  has a tone drops the extra. Thai used to render every emitted tone literally —
  `สวัสดี` was `s55ˈa2wms55aɜds`, and is now `sˈa5wmsaɜds`, byte-identical to
  upstream, as are `ขอบคุณ` and `ไทย`; Mandarin and Cantonese are unchanged.
- **A `/` in a phoneme mnemonic is a variant indicator and is not printed**
  (C `WritePhMnemonic`: "discard phoneme variant indicator"). Spanish's
  unstressed `a/` shows as `a`, the dark-l `l/2` as `l`. The port printed the
  whole mnemonic, which is what made `-x` look wrong for Spanish, Italian and
  others — the *phonemes* were right all along. Consonant `ChangePhoneme`s are
  applied again as a result, so the synthesizer gets the dark l.
- **French liaison phonemes that don't surface are dropped from the phoneme
  codes**, not just from the IPA: `-x -v fr "3,14"` printed `trwaz2` where
  upstream has `trwa`, while "deux enfants" correctly keeps its /z/.
- **The default tone is no longer mistaken for a pause.** Code 17 is a
  miscellaneous control code in most tables but `phonDEFAULTTONE` in a tone
  language, so Vietnamese lost its tone in IPA output (`sˈin` for `sˈi1n`).
- **The vowel-initial break used the wrong pause phonemes.** `_|` and `_!` were
  swapped, and the decision read the first vowel's stress *before* the placement
  rule instead of after. German now matches upstream byte-for-byte on `Ich`,
  `achten`, `einen`, `Achtung`, `beachten` and the sentence "Ich habe einen
  Hund", as do Hungarian and Dutch.
- **A `length` instruction inside a phoneme program now overrides the declared
  `std_length`** (and `LengthAdd` adjusts it). German raises /a/ from 110 to 125
  before a rhotic this way, and uses the same pattern on most of its vowels; the
  instruction was parsed and discarded.
- **`PauseBefore` / `PauseAfter` are honoured on every render path.** German
  inserts 15–30 ms of silence before /r/ after a stop ("trotz", "trinken" → 30 ms;
  "Preis" → 15 ms; word-initial "Rose" → none). /r/ is a liquid, so it is rendered
  through the formant path, which now ends its run at the pause and emits the
  silence — the WAV path handles it inline.
- **The phoneme programs' list-editing instructions now run** — `InsertPhoneme`,
  `AppendPhoneme`, `IfNextVowelAppend` and `ChangeNextPhoneme` were parsed and
  discarded. They are what gives English its **linking r**: "sofa area" is
  `sˈəʊfəɹ ˈeəɹiə` (was `sˈəʊfə ˈeəɹiə`) and "father and son" matches upstream
  exactly. The narrower mnemonic-inspecting approximations they replace (a
  `has_rhotic_liaison` check and a special case for the word "or") are gone.
- **Context-dependent vowels resolve through their own program.** Resolution used
  to be limited to the `#`-suffixed "virtual" class; English `@2` — the schwa used
  only for "the" — is `IF nextPh(isVowel) THEN I2 ELSE @`, so "the apple" is now
  `ðɪ ˈapəl` and "the cat" `ðə kˈat`, as upstream has them. `ChangePhoneme(NULL)`
  now **deletes** the phoneme (C: "NULL phoneme, discard") instead of printing its
  mnemonic, which had been putting a stray `_` inside Russian words
  (`pʲˈɑ_tʲ` → `pʲˈɑtʲ`).
- **`isTranslationGiven`** implemented: Turkish, Bashkir and Tatar suppress vowel
  reduction when the pronunciation came from the dictionary or a number key, so
  `tr 100` is `jˈyz` while the typed word `yüz` is `jˈøz` — both matching upstream.
- **Vowel-initial words get their break back** (`langopts.vowel_pause`). German,
  Dutch and Afrikaans (0x30), Hungarian (0x20) and Lojban (0x20c) put a `_|` /
  `_!` in front of a word — or a prefix-stripped stem — that starts with a
  vowel, so the preceding consonant doesn't link into it. The option was parsed
  but never applied; `beachten` is now `b@_!'axt@n`, byte-identical to upstream.
- **Short decimal fractions are read as one number** (upstream `NUM_DFRACTION_2`
  / `NUM_DFRACTION_4`, ~25 languages): Czech `0,25` is "nula čárka **dvacet
  pět**", French `3,14` is "trois virgule **quatorze**", Portuguese "três vírgula
  **catorze**" — not digit by digit. Leading zeros stay individual and a fraction
  longer than the language's limit (two digits, or five for the `_4` set) falls
  back, exactly as C does. `cs 0,25` and `fr 3,14` are now byte-identical to
  upstream.
- **A run of foreign-script words is one switch group.** The port emitted
  `(cmn)w1(ar) (cmn)w2(ar)`; upstream wraps the whole run once, `(cmn)w1 w2(ar)`.
- **German verbs with a standard prefix were unreadable.** The rules scan is
  supposed to stop at a standard prefix/suffix and let the caller re-translate
  the stem; the port kept scanning, so a later suffix overwrote `end_type` while
  `end_phonemes` still held the *prefix's* phonemes. Every `be-`/`ge-` verb with
  an inflectional ending collapsed to the same five phonemes — "beachten",
  "bezahlen", "bewegen" all read `b'@b@`. Now `bezahlen` is `bətsˈɑːlən`,
  byte-identical to upstream.
- **Stress-conditioned allophones reach the phoneme codes.** `ChangeIfDiminished`
  and friends were applied when rendering IPA but not on the codes path, so `-x`
  and the **synthesizer** used the citation vowel: Russian "молоко" was
  `molok'o` where upstream (and our own `--ipa`) say `mVlVk'o`.
- **Event positions are rescaled after tempo/pitch post-processing**, and
  `synth_with_events` now applies that post-pass at all — it previously returned
  audio that differed from `synth()` for the same text (upstream #2470).

- **Every English voice spoke en-GB IPA, including `en-us`.** English voices
  share `en_dict` but not a phoneme table — `en` is en-GB, `en-us` is its own
  table — yet the curated `EN_IPA_OVERRIDES` (derived from
  `espeak-ng -v en -q --ipa`) took precedence over the *active* table's own
  `i_IPA_NAME` phondata. So `en-us` rendered "hello" as `həlˈəʊ` instead of
  `həlˈoʊ`, "over" non-rhotically as `ˈəʊvə` instead of `ˈoʊvɚ`, and "not" with
  RP `ɒ` instead of `ɑː`. Since 0.1.3 correctly applies `dictrules`, the two
  accents diverged on dictionary lookups while still rendering identical IPA,
  which is how the phoneme table — not the rules — was identified as the cause.

  Two changes: the active table's `i_IPA_NAME` is now authoritative, with the
  overrides demoted to a fallback; and the two entries that encode en-GB's own
  GOAT vowel (codes 144/145, `oU`/`oU#` → `əʊ`) moved to a new
  `EN_GB_IPA_OVERRIDES` that applies only when the `en` table is selected, so
  `en-us` falls through to the ipa1 value `oʊ`. The other overrides are
  accent-neutral (syllabic `m-` → `m̩` and friends) and still apply to every
  English table.

  **en-GB output is unchanged**: for every override code, the `en` table's
  phondata is either identical to the override or absent, never different, so
  the reordering is a no-op there. New `PhonemeData::active_table_name()`;
  `phoneme_ipa`/`phoneme_ipa_lang` keep resolving as en-GB, since they have no
  table context. Regression tests in `tests/en_us_phoneme_table.rs`.

## [0.1.3] - 2026-08-01

This release adds new public modules and engine API surface (all
backward-compatible additions), a large expansion of language, script, and
synthesis coverage, and an extensive round of number- and text-normalization
fixes verified against the upstream espeak-ng C binary — including full Slavic
scale-word declension (ru/cs/pl/lt/sk/hr), many per-language cardinal grammars,
and punctuation/symbol handling (dates, times, dashes, dotted acronyms and
versions).

### Added

#### Public API & engine

- **New public modules:** `soundicon`, `voices`, `async_synth`, `mbrola`, and
  (behind the `wav-analysis` feature) `analysis`.
- **Engine builder & voice selection:** `Builder`, `VoiceSpec` /
  `VoiceSpecBuilder`, and `Gender`, alongside the existing `EspeakNg` session
  type.
- **Synthesis events:** `SynthEvent` / `EventKind` (including word-boundary
  events) and `OutputMode` for streaming/callback-style synthesis.
- **Phoneme options:** `TextToPhonemesOptions` for configuring the
  `text_to_phonemes` path (separator, tie characters, IPA vs. mnemonic, …).
- **Sound icons:** `SoundIcon` / `SoundIconTable` and inline `<name>` markup
  support.
- **Voice files:** `voices` parses eSpeak voice definitions, including language
  priorities, aliases, and the `dictrules` directive.
- **Async synthesis:** `async_synth` provides a non-blocking synthesis entry
  point.
- **MBROLA:** `mbrola` module for MBROLA-backed voices.
- **WAV analysis** (`wav-analysis` feature): WAV I/O plus duration,
  energy-envelope, and pitch-contour extraction, with an `analysis::compare`
  helper for validating synthesized audio against a reference WAV without
  requiring bit-exact PCM.

#### Synthesis

- **Klatt formant synthesizer** (`synthesize::klatt`).
- **Tempo / prosody control** (`synthesize::tempo`) for speed- and
  duration-scaled output.
- Expanded harmonic synthesizer, bytecode interpreter, wave generation, and
  sampling paths (formant sequences, phoneme programs, post-effects).

#### Text, numbers & markup

- **SSML** (`translate::ssml`): break, prosody, say-as, phoneme, sub, `mark`,
  and related elements. `<mark name="…"/>` is parsed with its text position
  (`process_markup_with_marks`) and fires an `EventKind::Mark` during
  `synth_with_events`.
- **Inline embedded commands** (`\x01[±]<value><letter>`, C `CTRL_EMBEDDED`):
  parsed and stripped so they no longer garble the spoken text
  (`parse_embedded_commands`), with the pitch/speed/volume (`P`/`S`/`A`) levels
  applied to the utterance.
- **Emoji reading:** base emoji / pictographs are spoken via the dictionary's
  emoji-name entries (with variation-selector, skin-tone, and ZWJ handling).
- **Leading-zero numbers:** `007` → "zero zero seven"; long forms
  (`0800`) are read digit-by-digit; decimals and lone `0` unaffected.
- **CamelCase / mixed-case word splitting:** `CamelCase` → "Camel Case",
  `iPhone` → "i Phone", including the upper→lower boundary
  (`HTMLParser` → "HTML Parser"), with Irish (`ga`) and Dutch-IJ exceptions.
- **Lojban capital-stress notation** (`LOPT_CAPS_IN_WORD`): a mid-word capital
  marks primary stress instead of splitting the word.
- **Hyphen between letters is a word break:** `well-known` → "well known",
  `X-ray` → "eks ray".
- **Per-mille symbols:** `‰` → "per thousand", `‱` → "per ten thousand".
- **Part-of-speech homograph disambiguation:** verb / noun / past forms selected
  from context (`to live` → "lɪv", `have read` → "rɛd", `a convert` → noun).
- Roman-numeral reading and additional number-grammar coverage.

#### Languages & scripts

- **Korean (ko):** Hangul syllable decomposition into conjoining jamo; reads
  `안녕하세요` → "annyeonghaseyo".
- **Sinhala (si):** now reads (abugida letter-groups + virama handling).
- **Urdu (ur) & Sindhi (sd):** now read (Arabic-script rule indexing).
- **Bishnupriya (bpy):** now reads (Bengali-script offset).
- **All ISCII Indic scripts:** Bengali/Assamese, Gurmukhi, Gujarati, Oriya,
  Tamil, Telugu, Kannada, Malayalam, and Devanagari (Hindi/Marathi/Nepali/…)
  read with correct conjuncts, plus Indo-Aryan word-final schwa deletion.
- **Japanese (ja):** katakana support and voiced/semi-voiced kana
  (が/だ/ば/ぱ …) via the general `.replace` mechanism.
- **Regional locale fallback:** locales that ship only a base phoneme table
  (`pt-br`, `fr-ca`, `en-gb`, `es-mx`, …) now resolve their base table instead
  of erroring "phoneme table not found" (upstream #2248).
- **Brazilian Portuguese & Latin-American Spanish** read their regional variants
  via the voice `dictrules` directive (pt-BR ti/di → tʃi/dʒi palatalisation;
  es-419 yeísmo).

#### Dictionary tooling

- **Dictionary-source compiler** (`dictionary::compile`, CLI `--compile` /
  `--compile-phonemes`): compiles real eSpeak `<lang>_rules`, `_list`, and
  `.replace` sources into the binary dictionary format (verified byte-faithful
  on Esperanto and Bosnian), enabling upstream language-data fixes to be applied
  through the port.
- **`.replace` section application:** the rules engine now applies each
  dictionary's `.replace` character-substitution table (59 shipping languages),
  covering typographic ligatures (`ﬁsh` → "fish") and per-language normalisation.

#### CLI & tooling

- New/extended flags: `--markup`, `--voices`, `--compile`, `--compile-phonemes`,
  `--path`, `--phonout`, `--sep`, `--split`, `--punct`, `--stdin`, `--stdout`,
  `-z` (no final pause), and `-k 1` (a brief capital *sound* before capitalised
  words, alongside the existing `-k 2` "capital" announcement).
- New `spectral` binary for spectral inspection of synthesized output.

### Changed

- Regional voices now resolve their phoneme table via the primary BCP-47 subtag
  rather than the full locale tag.
- Japanese katakana and voiced-kana handling now route through the general
  rules-engine `.replace` mechanism instead of language-specific code.

### Fixed

- **Default speaking rate calibrated to eSpeak NG.** Synthesized speech ran
  ~1.2× too long at the default rate because the length pipeline omits eSpeak
  NG's `SetSpeed`/`CalcLengths` `len_speeds` scaling. A calibration factor
  (measured across a diverse corpus against the built C reference) now matches
  the overall pace — geometric-mean duration ratio 1.20 → ~1.05. (Byte-exact
  per-phoneme durations still need the full `CalcLengths` port.)
- **Consonant noise-sample synthesis (fricatives/stops).** The WAV noise samples
  (`s`, `ʃ`, `f`, stop bursts) were *linearly resampled* to change length, which
  stretched and aliased the noise and corrupted its spectral texture. They are
  now played with eSpeak NG's `DoSample2` algorithm — the sample is played once
  and its steady-state middle is **looped** to sustain, then truncated/tailed —
  preserving the natural noise spectrum. Verified against the C oracle: the
  fricative spectral flatness/centroid/roll-off moved substantially closer to
  eSpeak NG's output.

- **Crash safety:** `is_letter` / `is_letter_wc` no longer panics (u8 shift
  overflow) on a malformed or misread rule byte — a bad dictionary now degrades
  gracefully instead of crashing.
- **Chinese (cmn)** no longer returns empty IPA (produces audio output).
- **Large numbers (≥ 10¹²):** the scale split stopped at 10⁹, so
  `1000000000000` read "ten hundred billion"; it now reads "one trillion" and
  covers every scale word a language defines (en/de/ru/it up to 10¹⁸ — e.g.
  German long-scale "eine Billion" at 10¹², "eine Trillion" at 10¹⁸). A language
  that stops earlier (French past "milliard") folds the excess into its highest
  scale instead of dropping it.
- **French clitic schwa:** short French words ending in the reducible "e caduc"
  schwa (`le`, `la`, `du`, `je`, …) rendered a stray trailing dash (`le` →
  "lˈə-"); the dash (a vowel-mnemonic variant marker, not IPA) is now dropped
  (`le` → "lˈə").
- **Romance abbreviated ordinals with a dot:** `1.º` / `2.ª` / `3.º` (the
  RAE-recommended Spanish form; also pt/it/fr) read the cardinal ("tres") because
  the dot broke ordinal detection; they now read the ordinal ("tercero"), the
  same as the un-dotted `3º`. A bare `3.` and German's dot-ordinal (`3.` →
  "dritte") are unaffected.
- **Numero sign in Cyrillic:** `№` was dropped in Russian/Ukrainian/Bulgarian
  (`№5` → "five"); it now reads "номер" (`№5` → "номер пять"). English already
  read "number".
- **Multiply/divide/plus-minus signs in more languages:** `×`, `÷`, and `±` were
  dropped (silent) in most non-English languages; they now read the standard
  operator word in pt, pl, cs, ro, sv, da, nb, tr, ru, uk, bg (e.g. Turkish
  `2×3` → "iki çarpı üç", `10÷2` → "on bölü iki"; `±5` → "plus minus"). Hebrew
  (`he`) gains `+ − × ÷ °` (niqqud-pointed so espeak-Hebrew can pronounce them),
  and Ukrainian gains `°` ("градусів").
- **Degree sign in more languages:** `°` was dropped in sv/da/nb/ru/bg; it now
  reads "degrees" (`sv 20°` → "tjugo grader", `ru -40°` → "minus sorok
  gradusov").
- **Title-abbreviation periods (#2340):** a period after a title abbreviation
  no longer inserts a sentence pause — `Dr. Smith` / `St. Louis` read without a
  break, while a real sentence end (`the end. Next.`) still breaks.
- **German "einundzwanzig":** compound numbers `21`–`91` read "eins und…"; the
  unit 1 apocopates to "ein" before "und", so they now read "einundzwanzig"
  (while standalone `1` and final-position `101` → "hunderteins" keep "eins").
- **English "-ire" words:** `fire`/`tire`/`wire`/`hire`/`choir`/`desire` (the
  "aI3" rhotic diphthong) had no IPA override, so the mnemonic fallback dropped
  the offglide and read "faɪ" (like "fie"); they now read "faɪə". The 🔥 emoji
  (whose name is "fire") is fixed too.
- **Liaison suppression scoped to French:** the word-final "drop a 2/3-suffixed
  phoneme before a non-vowel" rule (French liaison) was applied to every
  language, so Hungarian numbers lost their final consonant (`hu 5` → "ö" instead
  of "öt", `6`/`7`/`15`/`25` likewise). It's now French-only; French liaison
  (`les amis` → "lez ami", `les chats` → "le cha") is unchanged.
- **French liaison inside composed number tokens:** hundreds/thousands leaked an
  erroneous liaison consonant (`200` → "dø**z**sɑ̃", `300` → "tʁwa**z**sɑ̃",
  `2000` → "dø**z** mil"). Word-final liaison only worked across *separate*
  tokens, but a number is one token whose parts are composed with no boundary
  between them. The renderer now resolves a French liaison phoneme by the
  following sound — scanning past internal word separators — keeping it before a
  vowel (`21` → "vɛ̃t‿e‿œ̃", `deux enfants` → "døz ɑ̃fɑ̃") and dropping it
  before a consonant (`200` → "døsɑ̃", `2000` → "dø mil"), matching espeak-ng.
- **French "six"/"dix"/"huit" citation form before a pause:** these carry a
  `3`-liaison (`ph_french` z3/t3) with three realizations — [z]/[t] before a
  vowel ("six ans" → "siz ɑ̃"), silent before a consonant ("six chats" → "si
  ʃa"), and a citation [s]/[t] before a pause. The last was dropped, so isolated
  "six"/`6` read "si" instead of "sis" (and `26` → "vɛ̃tsi", not "vɛ̃tsis"). The
  liaison resolver now distinguishes the `2`/`3` level and whether a pause or a
  word follows, emitting the citation consonant before a pause.
- **Single-letter acronym periods no longer split the sentence:** every `.` was
  treated as a clause boundary, so "U.S.A." became three clauses ("juː" / "ɛs" /
  "eɪ") and "e.g." / "i.e." broke mid-word. A `.` tightly between single letters
  is now a silent acronym separator (matching espeak-ng), while sentence-ending
  periods (`cat. Dog`, `end.`), decimals (`3.14`), and list markers (`A. First`)
  are unchanged.
- **Period between words/digits reads as "dot"/"point"/"punkt":** a `.`
  immediately followed by a letter or digit is the `.` symbol, not a sentence
  end — "cat.Dog" → "cat dot dog", "5.and" → "five dot and", and in comma-decimal
  locales German "3.14" → "drei punkt vierzehn". English "3.14" (where `.` is the
  decimal separator) still reads "three point one four".
- **Times ("10:30") are read as times, not split at the colon:** `H:MM[:SS]`
  (each field exactly two digits) now reads as consecutive numbers with the colon
  silent — "10:30" → "ten thirty" (was two clauses "tˈɛn" / "θˈɜːti"). The hour
  drops a leading zero ("02:30" → "two thirty"), the minute keeps it ("10:05" →
  "ten zero five"), and German/French/Italian insert their connector ("uhr" /
  "heures" / "e") for a valid hour 0–23 ("10:30" → "zehn uhr dreißig").
- **Numero sign `№` matches espeak-ng per language:** English now reads "numero"
  (not "number"); German/Italian read "numero", Portuguese "número", Dutch
  "nummer", Czech "číslo", Russian/Bulgarian "номер"; French, Spanish, Ukrainian,
  Polish and others drop the sign (the bare number is spoken), as in espeak-ng.
- **Hyphen between numbers reads as "dash"/"Strich":** an ASCII `-` directly
  between two numbers ("5-10", "pages 3-7", "3-4-5") is read as the "-" symbol —
  English "dash", German "Strich" — instead of being dropped (which produced an
  ambiguous "five ten"). Only between digits (so "x-5" is unaffected), only the
  ASCII hyphen (en/em dashes stay silent), and only for languages espeak-ng
  voices it in (others drop it, as before).
- **Compound-number joining words for more languages:** Romanian now says
  "douăzeci și unu" (21), Icelandic "þrjátíu og fjórir" (34), and Albanian joins
  with "e" (both "njëzet e një" and "njëqind e …"); Welsh and Armenian no longer
  prefix "one" before "hundred" ("cant" / "harjur", not "un cant" / "mek
  harjur"). Round tens and multiplied hundreds (200, 300) are unchanged.
- **More compound-number fixes:** Kazakh "100" is "жүз" (not "бір жүз", while
  "1000" stays "бір мың"); Azerbaijani "100"/"1000" are "yüz"/"min" (dropping
  "bir"); and Afrikaans is now read units-first like Dutch/German ("een-en-
  twintig", "vier-en-dertig"), while keeping "een honderd"/"een duisend".
- **Amharic & Swahili numbers:** Amharic "100" is "መቶ" (not "አንድ መቶ"; "1000"
  keeps "አንድ ሺ"); Swahili now joins tens and units with "na" ("ishirini na moja",
  "thelethini na nne").
- **Conditional hundreds-conjunction (Afrikaans/Swahili):** the joining word is
  now placed before a single-word remainder ("honderd **en** een/twintig", "mia
  moja **na** ishirini") but not before a compound that already has its own
  ("honderd vier-en-dertig", "mia moja thelethini na nne"). Swahili teens are
  also joined ("kumi **na** tano" = 15).
- **Standalone vs. combining hundred (Tamil/Kannada/Telugu):** a round hundred now
  uses the language's standalone form (Tamil "100" → "நூறு" nūru) while a hundred
  before a remainder keeps the combining form ("101" → "நூற்று ஒன்று" nūṭṭri
  ondru); previously the combining form was used for both.
- **Malayalam "100":** now the bare "നൂറ്" (nūṟṟu) instead of "ഒരു നൂറ്" (oru …) —
  the "one" is dropped and the bare hundred word is used, matching espeak-ng;
  "200"+ keep their dedicated words.
- **Exact-thousand form (Tamil/Malayalam/Sinhala + kn/te/fa/ka):** a round N000
  now uses the language's exact scale word (Tamil "1000" → "ஆயிரம்" āyiram) while
  a thousand before more digits keeps the combining form ("1001" → "ஆயிரத்தி
  ஒன்று" āyiratti onru); Tamil/Malayalam/Sinhala also drop the "one" before
  "thousand" ("ஆயிரம்", not "ஒன்று ஆயிரம்").
- **Russian scale-word declension:** "тысяча"/"миллион" now decline by count and
  agree in gender — "одна тысяча" (1000), "две тысячи" (2000), "пять тысяч"
  (5000), "один миллион", "два миллиона", and compounds keep gender ("двадцать
  одна тысяча"); previously the "one" was dropped and only the genitive-plural
  form was used ("тысяч", "два тысяч").
- **Czech & Polish scale-word declension:** the scale word now takes the 2–4 case
  form — Czech "dva tisíce" / "dva milióny", Polish "dwa tysiące" / "dwa miliony"
  — while 5+ keeps the genitive plural ("pět tisíc", "pięć tysięcy"); previously
  the genitive-plural form was used for all counts.
- **Lithuanian scale-word declension:** "tūkstantis" now inflects by count —
  "tūkstantis" (1, 21), "tūkstančiai" (2–9), "tūkstančių" (teens and multiples of
  ten: 10 000, 20 000, 100 000); previously "tūkstančiai" was used throughout.
- **Slovak scale-word declension:** millions take the 2–4 form ("dva milióny",
  was "dva miliónou"), and "thousand" is feminine for a bare two ("dve tisíc")
  while a compound stays masculine ("dvadsať dva tisíc").
- **Croatian scale-word declension:** "tisuću" (1, 21), "tisuće" (2–4), "tisuća"
  (5+, teens), with a feminine "thousand" ("dvije tisuće", "dvadeset dvije
  tisuće"); previously one form was used for all counts. This completes Slavic
  thousands declension across all five espeak variants (ru, cs/pl, lt, sk, hr).
- **Non-time colon no longer splits the sentence:** a `:` between numbers that
  isn't a valid time (`3:2`, `10:3`) is read as "colon" in English ("three colon
  two") and dropped silently in other languages, instead of breaking the clause.
  Times (`10:30`) and prose colons (`Note: this`) are unchanged.
- **Dotted version numbers:** "1.2.3" now reads "one point two point three"
  instead of "one point two **zero** point three" — a `.` right after a number is
  a continued decimal point, not a fresh "zero point …". Standalone ".5"/"0.5"
  still read "zero point five".
- **Italian compound elision:** `31` read "trenta uno"; the tens word now elides
  its final vowel before a vowel-initial unit, so it reads "trentuno" (and
  `48` → "quarantotto", `88` → "ottantotto"). The 20s already elided.
- **Danish/Faroese/Slovenian units-first cardinals:** `da 21` read the wrong
  order "tyve en" (twenty-one); these languages compose units-first, so it now
  reads "enogtyve" (Slovenian `21` → "enaindvajset"), and their compound
  ordinals work too (`da 21.` → "enogtyvende"). Finnish/Estonian/Norwegian stay
  tens-first.
- **German & Dutch compound ordinals:** `21.` read the wrong two-word "zwanzig
  erste"; these languages form an ordinal by suffixing the whole cardinal, so
  German now reads "einundzwanzigste" (`der 21. Mai` → "der einundzwanzigste
  Mai") and Dutch "eenentwintigste" (`21e`). English's "twenty-first" form is
  unaffected.
- **Vietnamese "ten":** `vi 10` was silent; now reads "mười".
- **Leading minus sign:** `-5` was read "five" (the sign was dropped); it now
  reads "minus five" via the per-language symbol word, while a hyphen after a
  word or number (`COVID-19`, `5-10`, dates) stays a separator. The `+` / `−`
  symbol readings were extended to more languages (pl, pt, ru, uk, bg, cs, ro,
  sv, da, nb, tr — e.g. Turkish `-5` → "eksi beş", `+5` → "artı beş"), so the
  sign is no longer dropped there. A minus before a currency amount is also read
  now (`-$5` → "minus five dollars", `-€10` → "minus ten euros"), while a hyphen
  after a word or number (`US-$5`, `5-$3`) stays a separator.
- **Ordinal-suffix validation:** `2st` no longer renders the mangled "secst";
  only correct suffixes (`1st`, `2nd`, `3rd`, `11th`, …) parse as ordinals.
- **Hex literals:** `0x1F` no longer reads "zero by one F" (dimension guard now
  requires non-zero operands); real dimensions (`8x10` → "eight by ten")
  unchanged.
- **`.replace` table alignment:** corrected an off-by-one field-decode caused by
  rounding the table offset up instead of down.
- **Bosnian (#2269 demo):** the dictionary compiler now resolves the phoneme
  table via the voice's `phonemes` directive (bs → hr), fixing mis-compiled
  mnemonics.
- **Devanagari tokenizer:** no longer splits words at the virama, preserving
  conjuncts.

## [0.1.2] - 2025

- Make phondata optional when only phonemizing (#5).
- Fixes #4.

## [0.1.1] - 2025

- Early release of the pure-Rust eSpeak NG port: text → IPA phoneme pipeline and
  harmonic formant synthesizer, with bundled data crates.
