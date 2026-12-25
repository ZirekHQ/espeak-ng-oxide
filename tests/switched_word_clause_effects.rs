// Expected values come from `espeak-ng <args> -w out.wav <text>`: the sample count
// ((file bytes - 44) / 2) and the FNV-1a 64 hash of the PCM bytes.

#[path = "common/cli.rs"]
mod cli;
#[path = "common/fnv.rs"]
mod fnv;
mod repo_data;
#[path = "common/scratch.rs"]
mod scratch;

use fnv::fnv1a;

fn render(args: &[&str], text: &str) -> Vec<u8> {
    let dir = scratch::Scratch::new();
    let path = dir.join("out.wav");
    let status = cli::espeak_cli()
        .args(args)
        .arg("-w")
        .arg(&path)
        .arg(text)
        .status()
        .expect("run");
    assert!(status.success());
    let bytes = std::fs::read(&path).expect("wav");
    assert!(bytes.len() > 44, "{text:?}: empty output");
    bytes[44..].to_vec()
}

fn check(cases: &[(&[&str], &str, usize, u64)]) {
    if repo_data::load(|dir| std::fs::metadata(dir.join("ru_dict"))).is_none() {
        return;
    }
    let bad: Vec<String> = cases
        .iter()
        .filter_map(|&(args, text, n, hash)| {
            let pcm = render(args, text);
            (pcm.len() / 2 != n || fnv1a(&pcm) != hash)
                .then(|| format!("{args:?} {text:?}: {} samples (C {n})", pcm.len() / 2))
        })
        .collect();
    assert!(bad.is_empty(), "differs from C:\n{}", bad.join("\n"));
}

#[test]
fn capital_pitch_pause_joins_switched_word_as_c_does() {
    if repo_data::load(|dir| std::fs::metadata(dir.join("fa_dict"))).is_none() {
        return;
    }
    let out = cli::espeak_cli()
        .args(["-q", "-x", "-v", "fa", "-k", "20", "IV ab"])
        .output()
        .expect("run");
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim_end(),
        "(en)r,oUm@n_ f'o@(fa)_ (en)'ab(fa)"
    );
}

#[test]
fn clause_ending_on_switched_abbreviation_matches_c() {
    check(&[
        (&["-v", "ru"], "Mr.", 7911, 0x80ee34229d2ce3b5),
        (&["-v", "uk"], "Mr. . ?~", 32482, 0x64d13aaeb81c991f),
        (&["-v", "el"], "Mr. . ?~", 23414, 0xb031efb443562209),
        (&["-v", "ko"], "Mr. . ?~", 24651, 0xc34f1eb17ed5572b),
    ]);
}

#[test]
fn capital_on_switched_word_matches_c() {
    check(&[
        (
            &["-v", "ru", "-k1"],
            "это Google Maps тут",
            33815,
            0x8062cc4cc2a11fcc,
        ),
        (
            &["-v", "ru", "-k20"],
            "это Google Maps тут",
            33602,
            0x441556876aaee74e,
        ),
        (
            &["-v", "ru", "-k1"],
            "это GOOGLE",
            21124,
            0xc5e23121815da299,
        ),
    ]);
}
