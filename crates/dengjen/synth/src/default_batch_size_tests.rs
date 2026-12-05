use super::*;

#[test]
fn default_batch_size_is_between_one_and_four_inclusive() {
    let n = default_batch_size().get();
    assert!((1..=4).contains(&n), "expected 1..=4, got {n}");
}
