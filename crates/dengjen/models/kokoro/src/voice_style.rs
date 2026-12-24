//! Voice style tables.

use crate::voice_files::{Confinement, VoiceFile};
use dengjen_tts_core::{DengjenError, DengjenResult};
use ndarray::{Array2, Axis};
use std::collections::HashMap;
use std::path::{Component, Path};

const STYLE_WIDTH: usize = 256;
/// The rows of a style table, which is also the most tokens the network accepts between its
/// boundary tokens.
pub(crate) const STYLE_ROWS: usize = 510;
const VALUE_BYTES: usize = size_of::<f32>();
const FILE_BYTES: usize = STYLE_ROWS * STYLE_WIDTH * VALUE_BYTES;

/// One style table per voice, with one row per token count.
pub struct VoiceStyles {
    tables: HashMap<String, Array2<f32>>,
}

impl VoiceStyles {
    /// Reads `<voice>.bin` from `voices_dir` for each voice. No file may be a symlink out of
    /// `voices_dir`.
    ///
    /// # Errors
    ///
    /// - [`DengjenError::InvalidConfiguration`] if a file is a link that leaves `voices_dir`, or
    ///   its path is not valid UTF-8.
    /// - [`DengjenError::FailedToLoadResource`] if a voice name is not a plain file name, or a file
    ///   cannot be read or has the wrong size.
    pub fn load(voices_dir: &Path, voices: &[String]) -> DengjenResult<Self> {
        Self::read(Confinement::OwnFolder, voices_dir, voices)
    }

    pub(crate) fn read(
        confinement: Confinement<'_>,
        voices_dir: &Path,
        voices: &[String],
    ) -> DengjenResult<Self> {
        let tables = voices
            .iter()
            .map(|voice| {
                let file_name = style_file_name(voice)?;
                let table = read_table(&confinement.file(voices_dir.join(file_name)))?;
                Ok((voice.clone(), table))
            })
            .collect::<DengjenResult<_>>()?;
        Ok(Self { tables })
    }

    /// The style row of `voice_name` for a sequence of `token_len` tokens, with shape `[1, 256]`.
    ///
    /// Row `token_len - 1` holds that style. A length of 0 uses the first row, and a length above
    /// the size of the table uses the last row.
    ///
    /// # Errors
    ///
    /// [`DengjenError::OperationError`] if the voice was not loaded.
    pub fn style_for(&self, voice_name: &str, token_len: usize) -> DengjenResult<Array2<f32>> {
        let table = self.tables.get(voice_name).ok_or_else(|| {
            DengjenError::OperationError(format!("Unknown Kokoro voice: `{voice_name}`"))
        })?;
        let row = token_len.saturating_sub(1).min(STYLE_ROWS - 1);
        Ok(table.row(row).insert_axis(Axis(0)).to_owned())
    }
}

fn style_file_name(voice: &str) -> DengjenResult<String> {
    if is_plain_file_name(voice) {
        return Ok(format!("{voice}.bin"));
    }
    Err(DengjenError::FailedToLoadResource(format!(
        "Kokoro voice name `{voice}` must be a plain file name without path separators"
    )))
}

fn is_plain_file_name(name: &str) -> bool {
    let mut components = Path::new(name).components();
    matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(only)), None) if only == name
    )
}

fn read_table(file: &VoiceFile<'_>) -> DengjenResult<Array2<f32>> {
    let bytes = file.read("Failed to read Kokoro voice style file")?;
    if bytes.len() != FILE_BYTES {
        return Err(wrong_size(file.path(), bytes.len()));
    }
    let (values, _) = bytes.as_chunks::<VALUE_BYTES>();
    let values = values.iter().copied().map(f32::from_le_bytes).collect();
    Array2::from_shape_vec((STYLE_ROWS, STYLE_WIDTH), values)
        .map_err(|cause| DengjenError::with_message(cause.to_string()))
}

fn wrong_size(path: &Path, len: usize) -> DengjenError {
    DengjenError::FailedToLoadResource(format!(
        "Kokoro voice style file `{}` is {len} bytes, expected {FILE_BYTES} ({STYLE_ROWS} rows x {STYLE_WIDTH} dims x {VALUE_BYTES} bytes)",
        path.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbered_rows() -> Vec<u8> {
        (0..STYLE_ROWS)
            .flat_map(|row| [row as f32; STYLE_WIDTH])
            .flat_map(f32::to_le_bytes)
            .collect()
    }

    fn styles() -> VoiceStyles {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("af_x.bin"), numbered_rows()).unwrap();
        VoiceStyles::load(folder.path(), &["af_x".to_string()]).unwrap()
    }

    #[test]
    fn the_row_is_the_token_count_minus_one_within_the_table() {
        let styles = styles();
        for (token_len, row) in [(0, 0.0), (1, 0.0), (42, 41.0), (510, 509.0), (9999, 509.0)] {
            let style = styles.style_for("af_x", token_len).unwrap();
            assert_eq!(style, Array2::from_elem((1, STYLE_WIDTH), row));
        }
    }

    #[test]
    fn a_voice_that_was_not_loaded_is_an_operation_error() {
        let error = styles().style_for("bf_y", 5).unwrap_err();
        assert!(
            matches!(&error, DengjenError::OperationError(text) if text == "Unknown Kokoro voice: `bf_y`"),
            "{error:?}"
        );
    }

    #[test]
    fn a_voice_name_with_a_path_in_it_is_refused() {
        for name in [
            "../outside",
            "/etc/passwd",
            "sub/voice",
            "..",
            ".",
            "a/",
            "",
        ] {
            assert!(style_file_name(name).is_err(), "{name}");
        }
    }
}
