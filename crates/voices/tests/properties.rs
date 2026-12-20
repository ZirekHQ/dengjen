//! RULE-103 over generated voice keys and file paths, through the public catalogue parser.
mod common;

use common::*;
use dengjen_voices::{Catalogue, VoiceError, VoiceFile};
use proptest::prelude::*;

const SEGMENT: &str = "[A-Za-z0-9_+-]([A-Za-z0-9_.+-]{0,9}[A-Za-z0-9_+-])?";

fn is_device_name(segment: &str) -> bool {
    let stem = segment.split('.').next().unwrap_or("").to_uppercase();
    let numbered = |prefix| {
        stem.strip_prefix(prefix)
            .is_some_and(|n: &str| n.len() == 1 && ("1"..="9").contains(&n))
    };
    ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str()) || numbered("COM") || numbered("LPT")
}

fn with_key(key: &str) -> Result<Catalogue, VoiceError> {
    Catalogue::from_slice(&catalogue_json(key, &[("m.onnx", b"x")]))
}

fn with_path(path: &str) -> Result<Catalogue, VoiceError> {
    Catalogue::from_slice(&catalogue_json(KEY, &[(path, b"x")]))
}

fn stays_in_one_folder(segment: &str) -> bool {
    !segment.is_empty()
        && !segment.contains(['/', '\\'])
        && !segment.starts_with('.')
        && !segment.ends_with('.')
        && !is_device_name(segment)
}

proptest! {
    #[test]
    fn rule103_an_accepted_key_never_escapes_its_folder(key in "[A-Za-z0-9_.+/\\\\-]{0,40}") {
        match with_key(&key) {
            Ok(_) => prop_assert!(stays_in_one_folder(&key)),
            Err(error) => prop_assert_eq!(error, VoiceError::InvalidKey(key)),
        }
    }

    #[test]
    fn rule103_an_accepted_path_has_only_safe_segments(path in "[A-Za-z0-9_.+/\\\\-]{0,60}") {
        prop_assume!(!path.to_ascii_lowercase().ends_with("voice.json"));
        match with_path(&path) {
            Ok(_) => prop_assert!(path.split('/').all(stays_in_one_folder)),
            Err(error) => prop_assert_eq!(error, VoiceError::UnsafePath(path)),
        }
    }

    #[test]
    fn rule103_a_well_formed_key_is_accepted(
        key in "[A-Za-z0-9_+-]([A-Za-z0-9_.+-]{0,39}[A-Za-z0-9_+-])?"
    ) {
        prop_assume!(!is_device_name(&key));
        let catalogue = with_key(&key);
        prop_assert!(catalogue.is_ok_and(|catalogue| catalogue.get(&key).is_some()));
    }

    #[test]
    fn rule103_a_well_formed_path_is_accepted_unchanged(
        segments in proptest::collection::vec(SEGMENT, 1..5)
    ) {
        prop_assume!(!segments.iter().any(|segment| is_device_name(segment)));
        prop_assume!(segments.last().is_some_and(|name| !name.eq_ignore_ascii_case("voice.json")));
        let path = segments.join("/");
        let catalogue = with_path(&path);
        prop_assert!(catalogue.is_ok(), "{:?}", catalogue);
        let paths: Vec<String> = catalogue
            .unwrap()
            .get(KEY)
            .map(|voice| voice.files.iter().map(|file: &VoiceFile| file.path.clone()).collect())
            .unwrap_or_default();
        prop_assert_eq!(paths, vec![path]);
    }
}
