//! Resource caps for the gRPC server, configurable through environment variables.

pub(crate) const MAX_VOICES_VAR: &str = "DENGJEN_GRPC_MAX_VOICES";
pub(crate) const MAX_TEXT_BYTES_VAR: &str = "DENGJEN_GRPC_MAX_TEXT_BYTES";
pub(crate) const MAX_CONCURRENT_SYNTHESIS_VAR: &str = "DENGJEN_GRPC_MAX_CONCURRENT_SYNTHESIS";
pub(crate) const MAX_CONCURRENT_RECOGNITION_VAR: &str = "DENGJEN_GRPC_MAX_CONCURRENT_RECOGNITION";
pub(crate) const MAX_MESSAGE_BYTES_VAR: &str = "DENGJEN_GRPC_MAX_MESSAGE_BYTES";
pub(crate) const MAX_CONCURRENT_INSTALLS_VAR: &str = "DENGJEN_GRPC_MAX_CONCURRENT_INSTALLS";
pub(crate) const MAX_VOICE_BYTES_VAR: &str = "DENGJEN_GRPC_MAX_VOICE_BYTES";

const DEFAULT_MAX_VOICES: usize = 16;
const DEFAULT_MAX_TEXT_BYTES: usize = 64 * 1024;
const DEFAULT_MAX_CONCURRENT_SYNTHESIS: usize = 4;
const DEFAULT_MAX_CONCURRENT_RECOGNITION: usize = 1;
const DEFAULT_MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;
const DEFAULT_MAX_CONCURRENT_INSTALLS: usize = 1;
const DEFAULT_MAX_VOICE_BYTES: u64 = 1024 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Limits {
    pub max_voices: usize,
    pub max_text_bytes: usize,
    pub max_concurrent_synthesis: usize,
    pub max_concurrent_recognition: usize,
    pub max_message_bytes: usize,
    pub max_concurrent_installs: usize,
    /// Largest voice, by the size its catalogue entry declares, that `InstallVoice` accepts.
    /// A key missing from the catalogue is not limited by this.
    pub max_voice_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_voices: DEFAULT_MAX_VOICES,
            max_text_bytes: DEFAULT_MAX_TEXT_BYTES,
            max_concurrent_synthesis: DEFAULT_MAX_CONCURRENT_SYNTHESIS,
            max_concurrent_recognition: DEFAULT_MAX_CONCURRENT_RECOGNITION,
            max_message_bytes: DEFAULT_MAX_MESSAGE_BYTES,
            max_concurrent_installs: DEFAULT_MAX_CONCURRENT_INSTALLS,
            max_voice_bytes: DEFAULT_MAX_VOICE_BYTES,
        }
    }
}

fn positive_or(lookup: &impl Fn(&str) -> Option<String>, name: &str, default: usize) -> usize {
    lookup(name)
        .and_then(|raw| raw.trim().parse::<usize>().ok())
        .filter(|&value| value > 0)
        .unwrap_or(default)
}

/// Like [`positive_or`], for a count of semaphore slots, which `Semaphore::new` caps.
fn slots_or(lookup: &impl Fn(&str) -> Option<String>, name: &str, default: usize) -> usize {
    let slots = positive_or(lookup, name, default);
    if slots > tokio::sync::Semaphore::MAX_PERMITS {
        default
    } else {
        slots
    }
}

impl Limits {
    /// Reads each cap from `lookup`; unset, unparsable or zero values keep the default.
    pub(crate) fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Self {
        let defaults = Self::default();
        Self {
            max_voices: positive_or(&lookup, MAX_VOICES_VAR, defaults.max_voices),
            max_text_bytes: positive_or(&lookup, MAX_TEXT_BYTES_VAR, defaults.max_text_bytes),
            max_concurrent_synthesis: slots_or(
                &lookup,
                MAX_CONCURRENT_SYNTHESIS_VAR,
                defaults.max_concurrent_synthesis,
            ),
            max_concurrent_recognition: slots_or(
                &lookup,
                MAX_CONCURRENT_RECOGNITION_VAR,
                defaults.max_concurrent_recognition,
            ),
            max_message_bytes: positive_or(
                &lookup,
                MAX_MESSAGE_BYTES_VAR,
                defaults.max_message_bytes,
            ),
            max_concurrent_installs: slots_or(
                &lookup,
                MAX_CONCURRENT_INSTALLS_VAR,
                defaults.max_concurrent_installs,
            ),
            max_voice_bytes: lookup(MAX_VOICE_BYTES_VAR)
                .and_then(|raw| raw.trim().parse::<u64>().ok())
                .filter(|&value| value > 0)
                .unwrap_or(defaults.max_voice_bytes),
        }
    }

    pub(crate) fn from_env() -> Self {
        Self::from_lookup(|name| std::env::var(name).ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn lookup_from(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |name| map.get(name).cloned()
    }

    #[test]
    fn unset_variables_keep_the_defaults() {
        assert_eq!(Limits::from_lookup(lookup_from(&[])), Limits::default());
    }

    #[test]
    fn set_variables_override_the_matching_cap_only() {
        let limits = Limits::from_lookup(lookup_from(&[
            (MAX_VOICES_VAR, "3"),
            (MAX_TEXT_BYTES_VAR, " 10 "),
        ]));
        assert_eq!(limits.max_voices, 3);
        assert_eq!(limits.max_text_bytes, 10);
        assert_eq!(
            limits.max_concurrent_synthesis,
            Limits::default().max_concurrent_synthesis
        );
        assert_eq!(
            limits.max_message_bytes,
            Limits::default().max_message_bytes
        );
    }

    #[test]
    fn zero_and_unparsable_values_fall_back_to_the_default() {
        let limits = Limits::from_lookup(lookup_from(&[
            (MAX_VOICES_VAR, "0"),
            (MAX_CONCURRENT_SYNTHESIS_VAR, "many"),
            (MAX_MESSAGE_BYTES_VAR, "-4"),
        ]));
        assert_eq!(limits, Limits::default());
    }

    #[test]
    fn recognition_cap_defaults_to_one() {
        assert_eq!(Limits::default().max_concurrent_recognition, 1);
    }

    #[test]
    fn recognition_cap_reads_its_own_variable() {
        let limits = Limits::from_lookup(lookup_from(&[(MAX_CONCURRENT_RECOGNITION_VAR, "3")]));
        assert_eq!(limits.max_concurrent_recognition, 3);
        assert_eq!(
            limits.max_concurrent_synthesis,
            Limits::default().max_concurrent_synthesis
        );
    }

    #[test]
    fn zero_recognition_cap_falls_back_to_the_default() {
        let limits = Limits::from_lookup(lookup_from(&[(MAX_CONCURRENT_RECOGNITION_VAR, "0")]));
        assert_eq!(limits.max_concurrent_recognition, 1);
    }

    #[test]
    fn voice_size_cap_defaults_to_one_gibibyte_and_reads_its_own_variable() {
        let set = Limits::from_lookup(lookup_from(&[(MAX_VOICE_BYTES_VAR, " 5000000000 ")]));
        let zero = Limits::from_lookup(lookup_from(&[(MAX_VOICE_BYTES_VAR, "0")]));

        assert_eq!(Limits::default().max_voice_bytes, 1024 * 1024 * 1024);
        assert_eq!(set.max_voice_bytes, 5_000_000_000);
        assert_eq!(zero.max_voice_bytes, Limits::default().max_voice_bytes);
    }

    #[test]
    fn slot_counts_beyond_what_a_semaphore_holds_fall_back_to_the_default() {
        let too_many = usize::MAX.to_string();
        let limits = Limits::from_lookup(lookup_from(&[
            (MAX_CONCURRENT_SYNTHESIS_VAR, &too_many),
            (MAX_CONCURRENT_RECOGNITION_VAR, &too_many),
            (MAX_CONCURRENT_INSTALLS_VAR, &too_many),
        ]));

        assert_eq!(limits, Limits::default());
        let largest = tokio::sync::Semaphore::MAX_PERMITS.to_string();
        let accepted = Limits::from_lookup(lookup_from(&[(MAX_CONCURRENT_INSTALLS_VAR, &largest)]));
        assert_eq!(
            accepted.max_concurrent_installs,
            tokio::sync::Semaphore::MAX_PERMITS
        );
    }

    #[test]
    fn install_cap_defaults_to_one() {
        assert_eq!(Limits::default().max_concurrent_installs, 1);
    }

    #[test]
    fn install_cap_reads_its_own_variable_and_ignores_zero() {
        let set = Limits::from_lookup(lookup_from(&[(MAX_CONCURRENT_INSTALLS_VAR, "3")]));
        let zero = Limits::from_lookup(lookup_from(&[(MAX_CONCURRENT_INSTALLS_VAR, "0")]));

        assert_eq!(set.max_concurrent_installs, 3);
        assert_eq!(
            set.max_concurrent_synthesis,
            Limits::default().max_concurrent_synthesis
        );
        assert_eq!(zero.max_concurrent_installs, 1);
    }
}
