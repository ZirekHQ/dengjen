//! The voice catalogue: what a list must satisfy to be accepted (RULE-101), and its language
//! filter (RULE-083).

use crate::digest::Digest;
use crate::download::part_name;
use crate::error::{VoiceError, VoiceResult};
use crate::speech::Packed;
use crate::validate::{file_name, validate_key};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

pub const MAX_CATALOGUE_BYTES: usize = 4 * 1024 * 1024;

/// The phoneme types of the Piper voices that Dengjen supports, whatever features a build has.
pub const PIPER_PHONEME_TYPES: &[&str] = &[
    "espeak",
    "text",
    "pinyin",
    "hebrew",
    "edeng",
    "kurmanji",
    "openjtalk",
];

const MAX_PHONEME_TYPE_BYTES: usize = 32;

/// The file the store writes beside a voice's own files.
pub(crate) const SIDECAR: &str = "voice.json";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Language {
    pub code: String,
    #[serde(default)]
    pub family: String,
    #[serde(default)]
    pub name_english: String,
    #[serde(default)]
    pub name_native: String,
    #[serde(default)]
    pub country_english: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VoiceFile {
    pub path: String,
    pub size: u64,
    #[serde(skip_serializing)]
    pub digest: Digest,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Voice {
    pub key: String,
    pub name: String,
    pub language: Language,
    pub quality: String,
    pub num_speakers: u32,
    pub files: Vec<VoiceFile>,
    /// The phoneme type that the voice needs, when the list names one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phoneme_type: Option<String>,
}

impl Voice {
    /// The phoneme type of the voice when it is not one of [`PIPER_PHONEME_TYPES`].
    pub fn unsupported_phoneme_type(&self) -> Option<&str> {
        self.phoneme_type
            .as_deref()
            .filter(|name| !PIPER_PHONEME_TYPES.contains(name))
    }

    pub fn total_bytes(&self) -> u64 {
        self.files
            .iter()
            .fold(0, |sum, file| sum.saturating_add(file.size))
    }
}

#[derive(Deserialize)]
struct ListedFile {
    size_bytes: u64,
    #[serde(default)]
    md5_digest: Option<String>,
    #[serde(default)]
    sha256_digest: Option<String>,
}

#[derive(Deserialize)]
struct ListedVoice {
    key: String,
    name: String,
    language: Language,
    quality: String,
    #[serde(default)]
    num_speakers: u32,
    files: BTreeMap<String, ListedFile>,
    #[serde(default)]
    phoneme_type: Option<String>,
}

fn invalid(reason: impl Into<String>) -> VoiceError {
    VoiceError::CatalogueParse(reason.into())
}

impl ListedFile {
    fn digest(self, path: &str) -> VoiceResult<Digest> {
        let digest = self
            .sha256_digest
            .map(Digest::Sha256)
            .or(self.md5_digest.map(Digest::Md5))
            .ok_or_else(|| invalid(format!("{path} has no digest")))?;
        digest
            .is_well_formed()
            .then_some(digest)
            .ok_or_else(|| invalid(format!("{path} has a malformed digest")))
    }

    fn into_file(self, path: String) -> VoiceResult<VoiceFile> {
        file_name(&path)?;
        Ok(VoiceFile {
            size: self.size_bytes,
            digest: self.digest(&path)?,
            path,
        })
    }
}

/// Files and their partial downloads share one folder, so all their names must differ on a
/// case-insensitive filesystem.
fn check_names(files: &[VoiceFile]) -> VoiceResult<()> {
    let mut seen = HashSet::from([SIDECAR.to_owned()]);
    let mut claim = |file: &VoiceFile, name: &str| {
        seen.insert(name.to_lowercase())
            .then_some(())
            .ok_or_else(|| collision(file))
    };
    files.iter().try_for_each(|file| {
        let name = file_name(&file.path)?;
        claim(file, name)?;
        claim(file, &part_name(name, file))
    })
}

fn collision(file: &VoiceFile) -> VoiceError {
    invalid(format!(
        "{} collides with another file or a reserved name",
        file.path
    ))
}

fn check_total(files: &[VoiceFile]) -> VoiceResult<()> {
    files
        .iter()
        .try_fold(0u64, |sum, file| sum.checked_add(file.size))
        .map(|_| ())
        .ok_or_else(|| invalid("voice size overflows"))
}

fn is_phoneme_type_name(name: &str) -> bool {
    (1..=MAX_PHONEME_TYPE_BYTES).contains(&name.len())
        && name
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
}

fn check_phoneme_type(key: &str, name: Option<&str>) -> VoiceResult<()> {
    name.is_none_or(is_phoneme_type_name)
        .then_some(())
        .ok_or_else(|| invalid(format!("{key} has a malformed phoneme type")))
}

impl ListedVoice {
    fn into_voice(self, listed_as: &str) -> VoiceResult<Voice> {
        validate_key(&self.key)?;
        check_phoneme_type(&self.key, self.phoneme_type.as_deref())?;
        let voice = Voice {
            files: files_of(&self.key, self.files)?,
            key: self.key,
            name: self.name,
            language: self.language,
            quality: self.quality,
            num_speakers: self.num_speakers,
            phoneme_type: self.phoneme_type,
        };
        if voice.key != listed_as {
            let inner = &voice.key;
            return Err(invalid(format!(
                "{listed_as} does not match its inner key {inner}"
            )));
        }
        Ok(voice)
    }
}

fn files_of(key: &str, listed: BTreeMap<String, ListedFile>) -> VoiceResult<Vec<VoiceFile>> {
    if listed.is_empty() {
        return Err(invalid(format!("{key} has no files")));
    }
    let files: Vec<VoiceFile> = listed
        .into_iter()
        .map(|(path, file)| file.into_file(path))
        .collect::<VoiceResult<_>>()?;
    check_names(&files)?;
    check_total(&files)?;
    Ok(files)
}

/// Voices install side by side, so their keys must differ on a case-insensitive filesystem.
pub(crate) fn check_keys(voices: &BTreeMap<String, Voice>) -> VoiceResult<()> {
    let mut seen = HashSet::new();
    voices.keys().try_for_each(|key| {
        seen.insert(key.to_lowercase())
            .then_some(())
            .ok_or_else(|| invalid(format!("{key} collides with another voice")))
    })
}

fn speaks(voice: &Voice, query: &str) -> bool {
    let query = query.replace('-', "_");
    voice.language.code.eq_ignore_ascii_case(&query)
        || voice.language.family.eq_ignore_ascii_case(&query)
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Catalogue {
    pub(crate) voices: BTreeMap<String, Voice>,
    pub(crate) packed: BTreeMap<String, Packed>,
}

impl Catalogue {
    /// Reads a `voices.json` list. One invalid voice makes the whole list invalid.
    pub fn from_slice(bytes: &[u8]) -> VoiceResult<Self> {
        if bytes.len() > MAX_CATALOGUE_BYTES {
            return Err(invalid("catalogue exceeds the size limit"));
        }
        let listed: BTreeMap<String, ListedVoice> =
            serde_json::from_slice(bytes).map_err(|error| invalid(error.to_string()))?;
        let voices = listed
            .into_iter()
            .map(|(key, voice)| voice.into_voice(&key).map(|voice| (key, voice)))
            .collect::<VoiceResult<_>>()?;
        check_keys(&voices)?;
        Ok(Self {
            voices,
            packed: BTreeMap::new(),
        })
    }

    pub(crate) fn packed(&self, key: &str) -> Option<&Packed> {
        self.packed.get(key)
    }

    pub fn get(&self, key: &str) -> Option<&Voice> {
        self.voices.get(key)
    }

    /// Every voice, or those whose language code or family is `language` in any letter case.
    pub fn by_language(&self, language: Option<&str>) -> Vec<&Voice> {
        self.voices
            .values()
            .filter(|voice| language.is_none_or(|query| speaks(voice, query)))
            .collect()
    }

    pub fn len(&self) -> usize {
        self.voices.len()
    }

    pub fn is_empty(&self) -> bool {
        self.voices.is_empty()
    }
}
