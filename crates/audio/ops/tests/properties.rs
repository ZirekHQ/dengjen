use dengjen_audio_ops::AudioSamples;
use proptest::prelude::*;

fn samples(max_len: usize) -> impl Strategy<Value = Vec<f32>> {
    prop::collection::vec(-1000.0f32..1000.0f32, 0..=max_len)
}

proptest! {
    #[test]
    fn rule015_length_matches_the_clamped_overlap_formula(
        head in samples(20),
        tail in samples(20),
        overlap_len in 0usize..30,
    ) {
        let expected = head.len() + tail.len() - overlap_len.min(head.len()).min(tail.len());
        let mut head = AudioSamples::from(head);
        head.overlap_with(&mut AudioSamples::from(tail), overlap_len);
        prop_assert_eq!(head.len(), expected);
    }

    #[test]
    fn rule015_zero_overlap_is_a_plain_append(head in samples(20), tail in samples(20)) {
        let expected: Vec<f32> = head.iter().chain(&tail).copied().collect();
        let mut head = AudioSamples::from(head);
        head.overlap_with(&mut AudioSamples::from(tail), 0);
        prop_assert_eq!(head.into_vec(), expected);
    }

    #[test]
    fn rule015_two_silent_buffers_stay_silent(
        head_len in 0usize..20,
        tail_len in 0usize..20,
        overlap_len in 0usize..30,
    ) {
        let mut head = AudioSamples::from(vec![0.0f32; head_len]);
        head.overlap_with(&mut AudioSamples::from(vec![0.0f32; tail_len]), overlap_len);
        prop_assert!(head.into_vec().into_iter().all(|s| s == 0.0));
    }

    #[test]
    fn rule017_strip_never_grows_and_leaves_samples_outside_the_range_untouched(
        data in samples(30),
        start in 0usize..30,
        len in 0usize..30,
        threshold in 0.0f32..2.0,
    ) {
        let end = (start + len).min(data.len());
        let start = start.min(end);
        let mut expected = data[..start].to_vec();
        expected.extend(data[start..end].iter().copied().filter(|s| s.abs() > threshold));
        expected.extend_from_slice(&data[end..]);

        let mut buffer = AudioSamples::from(data);
        buffer.strip_silence(start..end, threshold);

        prop_assert_eq!(buffer.into_vec(), expected);
    }
}
