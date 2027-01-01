//! Catalogue parsing and validation (RULE-101, RULE-103, RULE-083) and `Digest` (RULE-102).
mod common;

use dengjen_stt::catalogue::CATALOGUE;
use dengjen_voices::{Catalogue, Digest, Language, Voice, VoiceError, VoiceFile};
use serde_json::{json, Value};
use std::io::ErrorKind;

const SHA: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
const MD5_ABC: &str = "900150983cd24fb0d6963f7d28e17f72";
const MAX_BYTES: usize = 4 * 1024 * 1024;

fn sha_entry(size: u64) -> Value {
    json!({"size_bytes": size, "sha256_digest": SHA})
}

fn voice_json(outer: &str, inner: &str, files: Value) -> Value {
    json!({outer: {
        "key": inner, "name": "v", "language": {"code": "xx"}, "quality": "low", "files": files
    }})
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn with_files(entries: &[(&str, Value)]) -> Vec<u8> {
    let files: serde_json::Map<String, Value> = entries
        .iter()
        .map(|(path, entry)| ((*path).to_owned(), entry.clone()))
        .collect();
    bytes(&voice_json("v", "v", Value::Object(files)))
}

fn with_file(path: &str, entry: Value) -> Vec<u8> {
    with_files(&[(path, entry)])
}

fn sample() -> Vec<u8> {
    bytes(&json!({
        "ku_TR-berfin_renas-medium": {
            "key": "ku_TR-berfin_renas-medium", "name": "berfin_renas",
            "language": {"code": "ku_TR", "family": "ku", "region": "TR",
                "name_native": "Kurdî", "name_english": "Kurdish", "country_english": "Turkey"},
            "quality": "medium", "num_speakers": 1, "speaker_id_map": {},
            "files": {
                "ku/ku_TR/berfin_renas/medium/ku_TR-berfin_renas-medium.onnx": sha_entry(100),
                "ku/ku_TR/berfin_renas/medium/ku_TR-berfin_renas-medium.onnx.json":
                    {"size_bytes": 20, "md5_digest": MD5_ABC, "sha256_digest": SHA},
                "ku/ku_TR/berfin_renas/medium/MODEL_CARD": sha_entry(3)
            },
            "aliases": [], "future_field": true
        },
        "en_US-lessac-medium": {
            "key": "en_US-lessac-medium", "name": "lessac",
            "language": {"code": "en_US", "family": "en"},
            "quality": "medium", "num_speakers": 1,
            "files": {"en/en_US/lessac/medium/en_US-lessac-medium.onnx": sha_entry(7)}
        }
    }))
}

fn parse_err(json: &[u8]) -> VoiceError {
    Catalogue::from_slice(json).unwrap_err()
}

#[test]
fn rule101_parses_voices_and_ignores_unknown_fields() {
    let catalogue = Catalogue::from_slice(&sample()).unwrap();
    assert_eq!(catalogue.len(), 2);
    assert!(!catalogue.is_empty());
    let voice = catalogue.get("ku_TR-berfin_renas-medium").unwrap();
    assert_eq!(voice.name, "berfin_renas");
    assert_eq!(voice.quality, "medium");
    assert_eq!(voice.num_speakers, 1);
    assert_eq!(voice.language.code, "ku_TR");
    assert_eq!(voice.language.family, "ku");
    assert_eq!(voice.language.name_english, "Kurdish");
    assert_eq!(voice.language.name_native, "Kurdî");
    assert_eq!(voice.language.country_english, "Turkey");
    assert_eq!(voice.files.len(), 3);
    assert_eq!(voice.total_bytes(), 123);
    assert!(catalogue.get("missing").is_none());
}

#[test]
fn rule101_files_come_in_path_order_with_their_sizes() {
    let catalogue = Catalogue::from_slice(&sample()).unwrap();
    let voice = catalogue.get("ku_TR-berfin_renas-medium").unwrap();
    let listed: Vec<(&str, u64)> = voice
        .files
        .iter()
        .map(|file| (file.path.rsplit('/').next().unwrap(), file.size))
        .collect();
    assert_eq!(
        listed,
        [
            ("MODEL_CARD", 3),
            ("ku_TR-berfin_renas-medium.onnx", 100),
            ("ku_TR-berfin_renas-medium.onnx.json", 20),
        ]
    );
}

#[test]
fn rule101_speaker_count_defaults_to_zero_and_language_fields_to_empty() {
    let json = with_file("a/b.onnx", sha_entry(1));
    let catalogue = Catalogue::from_slice(&json).unwrap();
    let voice = catalogue.get("v").unwrap();
    assert_eq!(voice.num_speakers, 0);
    assert_eq!(voice.language.code, "xx");
    assert_eq!(voice.language.family, "");
    assert_eq!(voice.language.name_english, "");
}

#[test]
fn rule101_prefers_sha256_over_md5_when_both_are_present() {
    let catalogue = Catalogue::from_slice(&sample()).unwrap();
    let voice = catalogue.get("ku_TR-berfin_renas-medium").unwrap();
    let digest_of = |suffix: &str| {
        voice
            .files
            .iter()
            .find(|file| file.path.ends_with(suffix))
            .unwrap()
            .digest
            .clone()
    };
    assert_eq!(digest_of(".onnx.json"), Digest::Sha256(SHA.into()));
    assert_eq!(digest_of("MODEL_CARD"), Digest::Sha256(SHA.into()));
}

#[test]
fn rule101_an_entry_without_any_digest_is_rejected_naming_the_file() {
    let json = with_file("a/b.onnx", json!({"size_bytes": 1}));
    assert_eq!(
        parse_err(&json),
        VoiceError::CatalogueParse("a/b.onnx has no digest".into())
    );
}

#[test]
fn rule101_a_malformed_sha256_is_rejected_even_beside_a_valid_md5() {
    let entry = json!({"size_bytes": 1, "md5_digest": MD5_ABC, "sha256_digest": "not-a-digest"});
    assert_eq!(
        parse_err(&with_file("a/b.onnx", entry)),
        VoiceError::CatalogueParse("a/b.onnx has a malformed digest".into())
    );
}

#[test]
fn rule101_malformed_sha256_digests_are_rejected() {
    let sixty_five = format!("{SHA}0");
    let not_hex = format!("{:0>64}", "../../etc/passwd");
    for digest in ["xyz", MD5_ABC, "", sixty_five.as_str(), not_hex.as_str()] {
        let entry = json!({"size_bytes": 1, "sha256_digest": digest});
        assert_eq!(
            parse_err(&with_file("a/b.onnx", entry)),
            VoiceError::CatalogueParse("a/b.onnx has a malformed digest".into()),
            "{digest:?} must be rejected"
        );
    }
}

#[test]
fn rule101_a_file_named_like_another_files_partial_download_collides() {
    let partial = format!("b/m.onnx.{}.part", &SHA[..16]);
    let entries = [("a/m.onnx", sha_entry(1)), (&partial, sha_entry(1))];
    assert_eq!(
        parse_err(&with_files(&entries)),
        VoiceError::CatalogueParse(format!(
            "{partial} collides with another file or a reserved name"
        ))
    );
}

#[test]
fn rule101_duplicate_and_reserved_file_names_collide() {
    let cases = [
        (
            vec![("a/m.onnx", sha_entry(1)), ("b/m.onnx", sha_entry(1))],
            "b/m.onnx",
        ),
        (vec![("a/voice.json", sha_entry(1))], "a/voice.json"),
        (
            vec![("a/A.onnx", sha_entry(1)), ("b/a.onnx", sha_entry(1))],
            "b/a.onnx",
        ),
        (vec![("a/Voice.JSON", sha_entry(1))], "a/Voice.JSON"),
        (
            vec![("a/Ã.onnx", sha_entry(1)), ("b/ã.onnx", sha_entry(1))],
            "b/ã.onnx",
        ),
    ];
    for (entries, colliding) in cases {
        assert_eq!(
            parse_err(&with_files(&entries)),
            VoiceError::CatalogueParse(format!(
                "{colliding} collides with another file or a reserved name"
            ))
        );
    }
}

#[test]
fn rule101_a_map_key_that_differs_from_the_inner_key_is_rejected() {
    let json = bytes(&voice_json(
        "en_US-a-low",
        "en_US-b-low",
        json!({"a/b.onnx": sha_entry(1)}),
    ));
    assert_eq!(
        parse_err(&json),
        VoiceError::CatalogueParse("en_US-a-low does not match its inner key en_US-b-low".into())
    );
}

#[test]
fn rule101_voice_keys_that_differ_only_in_case_collide() {
    let files = json!({"a/b.onnx": sha_entry(1)});
    let mut merged = voice_json("EN_us-a-low", "EN_us-a-low", files.clone());
    let lower = voice_json("en_US-a-low", "en_US-a-low", files);
    merged
        .as_object_mut()
        .unwrap()
        .extend(lower.as_object().unwrap().clone());
    assert_eq!(
        parse_err(&bytes(&merged)),
        VoiceError::CatalogueParse("en_US-a-low collides with another voice".into())
    );
}

#[test]
fn rule101_sizes_that_overflow_when_summed_are_rejected() {
    let json = with_files(&[
        ("a/x.onnx", sha_entry(u64::MAX)),
        ("a/y.onnx", sha_entry(u64::MAX)),
    ]);
    assert_eq!(
        parse_err(&json),
        VoiceError::CatalogueParse("voice size overflows".into())
    );
    let fits = with_files(&[("a/x.onnx", sha_entry(u64::MAX))]);
    assert_eq!(
        Catalogue::from_slice(&fits)
            .unwrap()
            .get("v")
            .unwrap()
            .total_bytes(),
        u64::MAX
    );
}

#[test]
fn rule101_one_bad_voice_rejects_the_whole_catalogue() {
    let mut merged = voice_json("good", "good", json!({"a/b.onnx": sha_entry(1)}));
    let bad = voice_json("bad", "bad", json!({"a/c.onnx": {"size_bytes": 1}}));
    merged
        .as_object_mut()
        .unwrap()
        .extend(bad.as_object().unwrap().clone());
    assert_eq!(
        parse_err(&bytes(&merged)),
        VoiceError::CatalogueParse("a/c.onnx has no digest".into())
    );
}

#[test]
fn rule101_malformed_json_is_a_parse_error() {
    assert!(matches!(
        Catalogue::from_slice(b"{not json"),
        Err(VoiceError::CatalogueParse(_))
    ));
    assert!(matches!(
        Catalogue::from_slice(b""),
        Err(VoiceError::CatalogueParse(_))
    ));
}

#[test]
fn rule101_the_size_limit_is_four_mebibytes_inclusive() {
    let valid = with_file("a/b.onnx", sha_entry(1));
    let mut at_limit = valid.clone();
    at_limit.resize(MAX_BYTES, b' ');
    assert_eq!(Catalogue::from_slice(&at_limit).unwrap().len(), 1);

    let mut over = valid;
    over.resize(MAX_BYTES + 1, b' ');
    assert_eq!(
        parse_err(&over),
        VoiceError::CatalogueParse("catalogue exceeds the size limit".into())
    );
}

#[test]
fn rule103_unsafe_file_paths_are_rejected() {
    for path in [
        "../../x",
        "/etc/passwd",
        "a//b",
        "a\\b",
        "a/./b",
        "a/../b",
        "",
        "a/b/",
        "./a",
        "a/.b",
        "a b/c",
        "a/b\0c",
    ] {
        assert_eq!(
            parse_err(&with_file(path, sha_entry(1))),
            VoiceError::UnsafePath(path.to_owned()),
            "{path:?} must be rejected"
        );
    }
}

#[test]
fn rule103_windows_device_names_and_trailing_dots_are_rejected_in_any_segment() {
    for name in [
        "CON",
        "con",
        "Nul.onnx",
        "aux.tar.gz",
        "prn",
        "COM1",
        "lpt9.x",
        "a.",
        "voice..",
    ] {
        let path = format!("a/{name}");
        assert_eq!(
            parse_err(&with_file(&path, sha_entry(1))),
            VoiceError::UnsafePath(path.clone()),
            "{path} must be rejected"
        );
    }
    for name in ["COM0", "LPT10", "console", "nul_voice", "a.con", "comx"] {
        let path = format!("a/{name}");
        assert_eq!(
            Catalogue::from_slice(&with_file(&path, sha_entry(1)))
                .unwrap()
                .len(),
            1,
            "{path} must be accepted"
        );
    }
}

#[test]
fn rule103_letters_of_any_script_are_allowed_in_file_names() {
    let path = "pt/pt_PT/tugão/medium/pt_PT-tugão-medium.onnx";
    let catalogue = Catalogue::from_slice(&with_file(path, sha_entry(1))).unwrap();
    assert_eq!(catalogue.get("v").unwrap().files[0].path, path);
}

#[test]
fn rule103_unsafe_voice_keys_are_rejected() {
    let unsafe_keys = [
        "../v",
        "",
        ".",
        "..",
        ".hidden",
        "a/b",
        "a\\b",
        "a b",
        "a\0b",
        "a\u{202e}b",
        "a²",
        "a／b",
        "a.",
        "CON",
        "COM1",
    ];
    for key in unsafe_keys {
        let json = bytes(&voice_json(key, key, json!({"a/b.onnx": sha_entry(1)})));
        assert_eq!(
            parse_err(&json),
            VoiceError::InvalidKey(key.to_owned()),
            "{key:?} must be rejected"
        );
    }
}

#[test]
fn rule103_piper_style_keys_are_accepted() {
    for key in [
        "en_US-lessac-medium",
        "ku_TR-berfin_renas-medium",
        "en_GB-vctk+rt",
        "pt_PT-tugão-medium",
        "COM0",
        "console",
    ] {
        let json = bytes(&voice_json(key, key, json!({"a/b.onnx": sha_entry(1)})));
        assert_eq!(Catalogue::from_slice(&json).unwrap().len(), 1, "{key}");
    }
}

#[test]
fn rule103_a_voice_key_may_be_128_bytes_but_not_129() {
    let (fits, long) = ("a".repeat(128), "a".repeat(129));
    let files = json!({"a/b.onnx": sha_entry(1)});
    let ok = bytes(&voice_json(&fits, &fits, files.clone()));
    assert_eq!(Catalogue::from_slice(&ok).unwrap().len(), 1);
    let bad = bytes(&voice_json(&long, &long, files));
    assert_eq!(parse_err(&bad), VoiceError::InvalidKey(long));
}

#[test]
fn rule103_a_file_path_may_be_512_bytes_but_not_513() {
    let head = vec!["a".repeat(100); 5].join("/");
    let fits = format!("{head}/{}", "b".repeat(7));
    let long = format!("{head}/{}", "b".repeat(8));
    assert_eq!((fits.len(), long.len()), (512, 513));
    let catalogue = Catalogue::from_slice(&with_file(&fits, sha_entry(1))).unwrap();
    assert_eq!(catalogue.get("v").unwrap().files[0].path, fits);
    assert_eq!(
        parse_err(&with_file(&long, sha_entry(1))),
        VoiceError::UnsafePath(long)
    );
}

fn language_voice(key: &str, language: Value) -> (String, Value) {
    let voice = json!({
        "key": key, "name": key, "quality": "low", "language": language,
        "files": {"a/b.onnx": sha_entry(1)}
    });
    (key.to_owned(), voice)
}

fn language_catalogue() -> Catalogue {
    let voices: serde_json::Map<String, Value> = [
        language_voice("ku_TR-b-low", json!({"code": "ku_TR", "family": "ku"})),
        language_voice("en_US-a-low", json!({"code": "en_US", "family": "en"})),
        language_voice("ku_IQ-c-low", json!({"code": "ku_IQ", "family": "ku"})),
        language_voice("zz_ZZ-d-low", json!({"code": "zz_ZZ"})),
    ]
    .into_iter()
    .collect();
    Catalogue::from_slice(&bytes(&Value::Object(voices))).unwrap()
}

fn keys(catalogue: &Catalogue, query: Option<&str>) -> Vec<String> {
    catalogue
        .by_language(query)
        .iter()
        .map(|voice| voice.key.clone())
        .collect()
}

#[test]
fn rule083_no_query_lists_every_voice_in_key_order() {
    assert_eq!(
        keys(&language_catalogue(), None),
        ["en_US-a-low", "ku_IQ-c-low", "ku_TR-b-low", "zz_ZZ-d-low"]
    );
}

#[test]
fn rule083_a_query_matches_the_whole_code_or_the_family_without_case() {
    let catalogue = language_catalogue();
    assert_eq!(keys(&catalogue, Some("ku")), ["ku_IQ-c-low", "ku_TR-b-low"]);
    assert_eq!(keys(&catalogue, Some("KU")), ["ku_IQ-c-low", "ku_TR-b-low"]);
    assert_eq!(keys(&catalogue, Some("ku_TR")), ["ku_TR-b-low"]);
    assert_eq!(keys(&catalogue, Some("ku-TR")), ["ku_TR-b-low"]);
    assert_eq!(keys(&catalogue, Some("EN_us")), ["en_US-a-low"]);
    assert_eq!(keys(&catalogue, Some("zz_ZZ")), ["zz_ZZ-d-low"]);
    assert!(keys(&catalogue, Some("de")).is_empty());
    assert!(keys(&catalogue, Some("k")).is_empty());
}

#[test]
fn rule083_a_voice_with_an_empty_family_is_not_found_by_its_language_part() {
    let catalogue = language_catalogue();
    assert!(keys(&catalogue, Some("zz")).is_empty());
}

#[test]
fn rule083_an_empty_query_matches_only_voices_with_an_empty_family() {
    assert_eq!(keys(&language_catalogue(), Some("")), ["zz_ZZ-d-low"]);
}

#[test]
fn rule085_total_bytes_saturates_instead_of_overflowing() {
    let file = |size| VoiceFile {
        path: "a.onnx".into(),
        size,
        digest: Digest::Sha256(SHA.into()),
    };
    let voice = Voice {
        key: "v".into(),
        name: "v".into(),
        language: Language {
            code: "xx".into(),
            family: String::new(),
            name_english: String::new(),
            name_native: String::new(),
            country_english: String::new(),
        },
        quality: "low".into(),
        num_speakers: 0,
        phoneme_type: None,
        files: vec![file(u64::MAX), file(5)],
    };
    assert_eq!(voice.total_bytes(), u64::MAX);
}

fn with_phoneme_type(phoneme_type: Value) -> Vec<u8> {
    let mut list = voice_json("v", "v", json!({"a/b.onnx": sha_entry(1)}));
    list["v"]["phoneme_type"] = phoneme_type;
    bytes(&list)
}

#[test]
fn the_phoneme_type_is_left_out_of_json_when_the_list_has_none() {
    let json_of = |list: &[u8]| {
        let catalogue = Catalogue::from_slice(list).unwrap();
        serde_json::to_value(catalogue.get("v").unwrap()).unwrap()
    };
    let without = json_of(&with_file("a/b.onnx", sha_entry(1)));
    assert!(without.get("phoneme_type").is_none());
    assert_eq!(
        json_of(&with_phoneme_type(json!("rules")))["phoneme_type"],
        "rules"
    );
}

#[test]
fn an_invalid_phoneme_type_refuses_the_list() {
    let too_long = "a".repeat(33);
    for value in [
        json!(5),
        json!(""),
        json!("Rules"),
        json!("a\u{1b}[2J"),
        json!(too_long),
    ] {
        let error = parse_err(&with_phoneme_type(value.clone()));
        assert!(matches!(error, VoiceError::CatalogueParse(_)), "{value}");
    }
    let longest = json!("az09_-".repeat(6)[..32]);
    assert!(Catalogue::from_slice(&with_phoneme_type(longest)).is_ok());
}

#[test]
fn speech_models_have_no_phoneme_type() {
    let catalogue = Catalogue::speech_models(CATALOGUE).unwrap();
    let voices = catalogue.by_language(None);
    assert!(!voices.is_empty());
    assert!(voices
        .iter()
        .all(|voice| voice.unsupported_phoneme_type().is_none()));
}

#[test]
fn rule102_digest_hex_returns_the_text_for_either_algorithm() {
    assert_eq!(Digest::Sha256(SHA.into()).hex(), SHA);
    assert_eq!(Digest::Md5(MD5_ABC.into()).hex(), MD5_ABC);
}

#[test]
fn rule102_well_formed_means_the_right_length_of_hex_digits() {
    assert!(Digest::Sha256(SHA.into()).is_well_formed());
    assert!(Digest::Sha256(SHA.to_uppercase()).is_well_formed());
    assert!(Digest::Md5(MD5_ABC.into()).is_well_formed());
    assert!(!Digest::Sha256(MD5_ABC.into()).is_well_formed());
    assert!(!Digest::Md5(SHA.into()).is_well_formed());
    assert!(!Digest::Sha256(format!("{}g", &SHA[..63])).is_well_formed());
    assert!(!Digest::Sha256(String::new()).is_well_formed());
    assert!(!Digest::Sha256(format!(" {SHA}")).is_well_formed());
}

#[test]
fn rule102_matches_hashes_the_file_and_ignores_case_and_outer_spaces() {
    let dir = common::tmp();
    let path = dir.path().join("abc.bin");
    std::fs::write(&path, b"abc").unwrap();
    assert!(Digest::Sha256(SHA.into()).matches(&path).unwrap());
    assert!(Digest::Sha256(SHA.to_uppercase()).matches(&path).unwrap());
    assert!(Digest::Sha256(format!("  {SHA}\n")).matches(&path).unwrap());
    assert!(Digest::Md5(MD5_ABC.into()).matches(&path).unwrap());
    assert!(Digest::Md5(MD5_ABC.to_uppercase()).matches(&path).unwrap());
}

#[test]
fn rule102_matches_rejects_other_content_and_the_other_algorithm() {
    let dir = common::tmp();
    let path = dir.path().join("abd.bin");
    std::fs::write(&path, b"abd").unwrap();
    assert!(!Digest::Sha256(SHA.into()).matches(&path).unwrap());
    assert!(!Digest::Md5(MD5_ABC.into()).matches(&path).unwrap());
    std::fs::write(&path, b"abc").unwrap();
    assert!(!Digest::Sha256(MD5_ABC.into()).matches(&path).unwrap());
    assert!(!Digest::Md5(SHA.into()).matches(&path).unwrap());
}

#[test]
fn rule102_matches_reports_a_missing_file_as_not_found() {
    let dir = common::tmp();
    let error = Digest::Sha256(SHA.into())
        .matches(&dir.path().join("missing"))
        .unwrap_err();
    assert_eq!(error.kind(), ErrorKind::NotFound);
}

#[test]
fn rule102_matches_hashes_files_larger_than_the_read_buffer() {
    let dir = common::tmp();
    let path = dir.path().join("big.bin");
    let data: Vec<u8> = (0..(2 * 1024 * 1024 + 17))
        .map(|i| (i % 253) as u8)
        .collect();
    std::fs::write(&path, &data).unwrap();
    assert!(Digest::Sha256(common::sha256_hex(&data))
        .matches(&path)
        .unwrap());
}
