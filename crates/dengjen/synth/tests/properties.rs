//! Property tests over the fake model.
mod common;

use common::*;
use proptest::prelude::*;

fn sentences(bodies: &[Vec<f32>]) -> Fake {
    Fake::new(bodies.iter().cloned().map(Sentence::audio).collect()).with_format(1000, 1)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn rule174_lazy_parallel_and_batched_agree_for_any_sentence_list(
        bodies in prop::collection::vec(prop::collection::vec(-1.0f32..1.0, 1..60), 0..6),
        size in 1usize..5,
    ) {
        let (s, _) = sentences(&bodies).synth();
        let reference = lazy(&s, None);
        prop_assert_eq!(reference.len(), bodies.len());
        prop_assert_eq!(&flat(&parallel(&s, None)), &flat(&reference));
        prop_assert_eq!(&flat(&batched(&s, None, size)), &flat(&reference));
    }

    #[test]
    fn rule035_appended_silence_adds_exactly_ms_times_rate_samples(
        ms in 0u32..3000,
        rate in prop::sample::select(vec![8000usize, 16000, 22050]),
    ) {
        let (s, _) = Fake::new(vec![Sentence::audio(loud(100))]).with_format(rate, 1).synth();
        let body = flat(&lazy(&s, neutral())).len();
        let out = flat(&lazy(&s, cfg(None, None, None, Some(ms))));
        prop_assert_eq!(out.len(), body + (u64::from(ms) * rate as u64 / 1000) as usize);
    }

    #[test]
    fn rule037_chunk_sizes_follow_the_growth_formula(base in 1usize..5000, count in 1usize..9) {
        let (s, state) = Fake::new((0..count).map(|_| Sentence::audio(loud(20))).collect())
            .with_format(1000, 1)
            .synth();
        realtime(&s, None, base);
        let expected: Vec<usize> = (0..count).map(|i| (base + base * i.min(4)).min(1_000_000)).collect();
        prop_assert_eq!(state.chunk_sizes(), expected);
    }

    #[test]
    fn rule034_volume_percent_matches_the_processor_and_clamps_at_100(volume in 1u8..=255) {
        let input = sine(400, 1000);
        let (s, _) = Fake::new(vec![Sentence::audio(input.clone())]).with_format(1000, 1).synth();
        let out = flat(&lazy(&s, cfg(None, Some(volume), None, None)));
        let gain = f32::from(volume.min(100)) / 100.0;
        let expected = sonic(&shaped(&input, 1000, 1), 1000, 1, 1.0, gain, 1.0);
        prop_assert_eq!(out, expected);
    }
}
