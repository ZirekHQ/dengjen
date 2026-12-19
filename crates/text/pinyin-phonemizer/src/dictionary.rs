use dengjen_tts_core::{DengjenError, DengjenResult};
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

fn read_file(path: &Path) -> DengjenResult<String> {
    std::fs::read_to_string(path).map_err(|e| read_error(path, e))
}

fn read_pairs(path: &Path) -> DengjenResult<Vec<(char, String)>> {
    read_file(path)?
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

fn read_first_readings(path: &Path) -> DengjenResult<HashMap<char, String>> {
    let listed: HashMap<String, Vec<String>> =
        serde_json::from_str(&read_file(path)?).map_err(|e| read_error(path, e))?;
    Ok(listed
        .into_iter()
        .filter_map(|(key, readings)| Some((key.chars().next()?, readings.into_iter().next()?)))
        .collect())
}

impl Dictionary {
    // RULE-202
    pub(crate) fn load(model_dir: &Path) -> DengjenResult<Self> {
        Ok(Self {
            monophonic: read_pairs(&model_dir.join("MONOPHONIC_CHARS.txt"))?
                .into_iter()
                .collect(),
            polyphonic: read_pairs(&model_dir.join("POLYPHONIC_CHARS.txt"))?,
            fallback: read_first_readings(&model_dir.join("char_bopomofo_dict.json"))?,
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
