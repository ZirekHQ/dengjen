//! Pins RULE-175 (cancellation token is one-way and shared by clones).
use dengjen_core::CancellationToken;

#[test]
fn rule175_new_token_is_not_cancelled() {
    assert!(!CancellationToken::new().is_cancelled());
}

#[test]
fn rule175_default_token_is_not_cancelled() {
    assert!(!CancellationToken::default().is_cancelled());
}

#[test]
fn rule175_cancel_marks_token_cancelled() {
    let token = CancellationToken::new();
    token.cancel();
    assert!(token.is_cancelled());
}

#[test]
fn rule175_cancelling_a_clone_is_visible_on_the_original() {
    let token = CancellationToken::new();
    let clone = token.clone();
    clone.cancel();
    assert!(token.is_cancelled());
}

#[test]
fn rule175_cancelling_the_original_is_visible_on_a_clone_of_a_clone() {
    let token = CancellationToken::new();
    let second = token.clone().clone();
    token.cancel();
    assert!(second.is_cancelled());
}

#[test]
fn rule175_cancellation_is_one_way_and_idempotent() {
    let token = CancellationToken::new();
    token.cancel();
    token.cancel();
    assert!(token.is_cancelled());
    assert!(token.clone().is_cancelled());
}

#[test]
fn rule175_cancelling_one_token_leaves_an_independent_token_untouched() {
    let a = CancellationToken::new();
    let b = CancellationToken::new();
    a.cancel();
    assert!(a.is_cancelled());
    assert!(!b.is_cancelled());
}

#[test]
fn rule175_distinct_tokens_do_not_point_to_the_same_flag() {
    let a = CancellationToken::new();
    assert!(!a.points_to_same_flag(&CancellationToken::new()));
    assert!(!CancellationToken::default().points_to_same_flag(&CancellationToken::default()));
}

#[test]
fn rule175_a_token_and_its_clone_point_to_the_same_flag() {
    let token = CancellationToken::new();
    let clone = token.clone();
    assert!(token.points_to_same_flag(&clone));
    assert!(clone.points_to_same_flag(&token));
    assert!(token.points_to_same_flag(&token));
}

#[test]
fn rule175_cancel_from_another_thread_is_observed() {
    let token = CancellationToken::new();
    let remote = token.clone();
    std::thread::spawn(move || remote.cancel()).join().unwrap();
    assert!(token.is_cancelled());
}
