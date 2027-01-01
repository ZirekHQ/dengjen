use dengjen_tts_core::{ConfinedFolder, DengjenError, DengjenResult};
use std::collections::HashMap;
use std::path::Path;

/// The reading tables of a model directory.
pub(crate) struct Dictionary {
    monophonic: HashMap<char, String>,
    fallback: HashMap<char, String>,
    polyphonic: Vec<(char, String)>,
}

fn read_error(path: &Path, cause: impl std::fmt::Display) -> DengjenError {
    DengjenError::PhonemizationError(format!(
        "Failed to read pinyin dictionary file {}: {cause}",
        path.display()
    ))
}

fn read_file(model_dir: &ConfinedFolder, name: &str) -> DengjenResult<String> {
    let path = model_dir.path().join(name);
    let bytes = model_dir.read(name).map_err(|e| read_error(&path, e))?;
    String::from_utf8(bytes).map_err(|e| read_error(&path, e))
}

fn read_pairs(model_dir: &ConfinedFolder, name: &str) -> DengjenResult<Vec<(char, String)>> {
    let path = model_dir.path().join(name);
    read_file(model_dir, name)?
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let (key, value) = line.split_once('\t').unwrap_or((line, ""));
            let c = key.chars().next().ok_or_else(|| {
                DengjenError::PhonemizationError(format!(
                    "Malformed line in {}: {line:?}",
                    path.display()
                ))
            })?;
            Ok((c, value.to_string()))
        })
        .collect()
}

fn read_first_readings(
    model_dir: &ConfinedFolder,
    name: &str,
) -> DengjenResult<HashMap<char, String>> {
    let listed: HashMap<String, Vec<String>> =
        serde_json::from_str(&read_file(model_dir, name)?)
            .map_err(|e| read_error(&model_dir.path().join(name), e))?;
    Ok(listed
        .into_iter()
        .filter_map(|(key, readings)| Some((key.chars().next()?, readings.into_iter().next()?)))
        .collect())
}

impl Dictionary {
    // RULE-202
    pub(crate) fn load(model_dir: &ConfinedFolder) -> DengjenResult<Self> {
        Ok(Self {
            monophonic: read_pairs(model_dir, "MONOPHONIC_CHARS.txt")?
                .into_iter()
                .collect(),
            polyphonic: read_pairs(model_dir, "POLYPHONIC_CHARS.txt")?,
            fallback: read_first_readings(model_dir, "char_bopomofo_dict.json")?,
        })
    }

    pub(crate) fn polyphonic_readings(&self) -> &[(char, String)] {
        &self.polyphonic
    }

    // RULE-009
    pub(crate) fn single_reading(&self, c: char) -> Option<String> {
        self.monophonic
            .get(&c)
            .or_else(|| self.fallback.get(&c))
            .cloned()
    }
}
