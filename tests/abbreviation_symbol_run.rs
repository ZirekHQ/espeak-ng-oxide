// An abbreviation may swallow a dot after it, but the symbols after it are still read as one run.
// Expected values are C f0fb11a8 `-q -x` and `-q --ipa` output.

#[path = "common/c_fields.rs"]
mod c_fields;
mod repo_data;

use c_fields::{differing_fields, Expected};

const CASES: &[(&str, &str, &str, &str)] = &[
    (
        "et",
        "Dr @=",
        "t'ok:tor _'&tv8RRd,us m&rk:",
        "tˈokːtor ˈætvɵrrdˌus mærkː",
    ),
    (
        "et",
        "Dr ==",
        "t'ok:tor v'8RRdus m,&rk:v8RRd,us m&rk:",
        "tˈokːtor vˈɵrrdus mˌærkːvɵrrdˌus mærkː",
    ),
    ("hr", "Dr\u{1}Y?+", "d'@R,@ pl'us", "dˈərˌə plˈus"),
];

#[test]
fn a_symbol_run_after_an_abbreviation_matches_c() {
    if repo_data::load(|dir| std::fs::metadata(dir.join("et_dict"))).is_none() {
        return;
    }
    let differing: Vec<String> = CASES
        .iter()
        .flat_map(|&(voice, input, x, ipa)| {
            let want = Expected {
                x: Some(x),
                ipa: Some(ipa),
                wav: None,
                events: None,
            };
            differing_fields(&["-v", voice], voice, input, &want)
                .into_iter()
                .map(move |field| format!("{voice} {field} {input:?}"))
        })
        .collect();
    assert!(differing.is_empty(), "differs from C: {differing:?}");
}
