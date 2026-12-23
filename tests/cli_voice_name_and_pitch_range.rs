// A catalogue voice name selects the voice's own settings (C `SetVoiceByName`),
// and `-P` reaches the renderer as `embedded_value[EMBED_R]`.
//
// Expected values were recorded from C espeak-ng `f0fb11a8`.

#[path = "common/cli.rs"]
mod cli;
#[path = "common/fnv.rs"]
mod fnv;
mod repo_data;
#[path = "common/scratch.rs"]
mod scratch;

use scratch::Scratch;

fn ipa(voice: &str, text: &str) -> String {
    let out = cli::espeak_cli()
        .args(["-q", "--ipa", "-v", voice, "--", text])
        .output()
        .expect("run");
    assert!(out.status.success(), "{voice}: {out:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn wav_of(voice: &str, range: &str, text: &str) -> Vec<u8> {
    let dir = Scratch::new();
    let path = dir.join("range.wav");
    let status = cli::espeak_cli()
        .args(["-v", voice, range, "-w"])
        .arg(&path)
        .args(["--", text])
        .status()
        .expect("run");
    assert!(status.success());
    std::fs::read(&path).expect("read wav")
}

fn wav(range: &str) -> Vec<u8> {
    wav_of("en", range, "Hello, this is a test. Does it rise?")
}

#[test]
fn a_catalogue_name_keeps_the_american_voice() {
    if repo_data::load(|dir| std::fs::metadata(dir.join("en_dict"))).is_none() {
        return;
    }
    assert_eq!(ipa("English (America)", "water"), "wˈɔːɾɚ");
    assert_eq!(ipa("English (Great Britain)", "water"), "wˈɔːtə");
}

#[test]
fn catalogue_names_that_share_a_language_keep_their_own_dictrules() {
    if repo_data::load(|dir| std::fs::metadata(dir.join("yue_dict"))).is_none() {
        return;
    }
    let text = "hello 你好";
    assert_eq!(
        ipa("Chinese (Cantonese)", text),
        "(en)hə1lˈəʊəʊ(yue) nˈei5 hˈou2"
    );
    assert_eq!(
        ipa("Chinese (Cantonese, latin as Jyutping)", text),
        "he1llˈo1 nˈei5 hˈou2"
    );
}

/// A data directory with English and one voice file whose name has no dictionary.
fn data_with_custom_voice(dir: &std::path::Path, extra_line: &str) {
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("espeak-ng-data");
    let data = dir.join("espeak-ng-data");
    std::fs::create_dir_all(data.join("lang/gmw")).expect("create lang");
    std::fs::create_dir_all(data.join("voices/test")).expect("create voices");
    for file in [
        "phontab",
        "phonindex",
        "phondata",
        "intonations",
        "en_dict",
        "lang/gmw/en",
    ] {
        std::fs::copy(repo.join(file), data.join(file)).expect(file);
    }
    std::fs::write(
        data.join("voices/test/customvoice"),
        format!("name Testvoice\nlanguage en 9\n{extra_line}\n"),
    )
    .expect("write voice");
}

#[test]
fn a_custom_voice_without_its_own_dictionary_speaks_its_language() {
    if repo_data::load(|dir| std::fs::metadata(dir.join("en_dict"))).is_none() {
        return;
    }
    for extra_line in ["pitch 90 120", "dictrules 3"] {
        let dir = Scratch::new();
        data_with_custom_voice(&dir, extra_line);
        let out = cli::espeak_cli()
            .env("ESPEAK_DATA_PATH", dir.join("espeak-ng-data"))
            .args(["-q", "-x", "-v", "Testvoice", "--", "hello"])
            .output()
            .expect("run");
        assert!(out.status.success(), "{extra_line}: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            "h@l'oU",
            "{extra_line}"
        );
    }
}

#[test]
fn a_custom_voice_keeps_its_pitch_however_it_is_named() {
    if repo_data::load(|dir| std::fs::metadata(dir.join("en_dict"))).is_none() {
        return;
    }
    let dir = Scratch::new();
    data_with_custom_voice(&dir, "pitch 90 120");
    let path = dir.join("custom.wav");
    let want = (42_918, 0xacbf_723f_ab74_55b4);
    for voice in ["Testvoice", "customvoice", "test/customvoice"] {
        let status = cli::espeak_cli()
            .env("ESPEAK_DATA_PATH", dir.join("espeak-ng-data"))
            .args(["-v", voice, "-w"])
            .arg(&path)
            .args(["--", "Hello there."])
            .status()
            .expect("run");
        assert!(status.success(), "{voice}");
        let bytes = std::fs::read(&path).expect("read wav");
        assert_eq!((bytes.len(), fnv::fnv1a(&bytes)), want, "{voice}");
    }
}

#[test]
fn the_pitch_range_option_changes_the_audio_as_in_c() {
    if repo_data::load(|dir| std::fs::metadata(dir.join("en_dict"))).is_none() {
        return;
    }
    for (option, len, hash) in [
        ("-P0", 116_002, 0xb380_f51b_65f4_ae15),
        ("-P50", 115_626, 0xd580_a4f6_294e_50bc),
        ("-P99", 115_844, 0x445f_820e_aa71_2e13),
    ] {
        let bytes = wav(option);
        assert_eq!((bytes.len(), fnv::fnv1a(&bytes)), (len, hash), "{option}");
    }
}

#[test]
fn the_range_applies_to_other_voices_and_variants_and_clamps_at_99() {
    if repo_data::load(|dir| std::fs::metadata(dir.join("en_dict"))).is_none() {
        return;
    }
    let de = wav_of("de", "-P20", "Guten Tag, wie geht es dir? Gut.");
    assert_eq!(
        (de.len(), fnv::fnv1a(&de)),
        (112_746, 0x63ae_9fd1_2e45_3208)
    );
    let variant = wav_of(
        "English (America)+m3",
        "-P20",
        "Hello, this is a test. Does it rise?",
    );
    assert_eq!(
        (variant.len(), fnv::fnv1a(&variant)),
        (116_094, 0x85b9_b56a_ded5_9618)
    );
    assert_eq!(wav("-P100"), wav("-P99"));
}
