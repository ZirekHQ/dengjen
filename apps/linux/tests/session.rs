// How the window reacts to speech events: events name their reading, events from an earlier
// reading change nothing, Stop ends the reading in the window at once, and only the first
// skipped sentence of a reading shows a toast.
use std::path::PathBuf;

use dengjen_gtk::reader::{Event, ReadingId};
use dengjen_gtk::session::{react, Reaction, Session};
use dengjen_gtk::text::skip_target;

const OLD: ReadingId = ReadingId(1);
const NOW: ReadingId = ReadingId(2);

fn started(reading: ReadingId, sentence: usize) -> Event {
    Event::Started { reading, sentence }
}

fn skipped(reading: ReadingId, sentence: usize, error: &str) -> Event {
    Event::Skipped {
        reading,
        sentence,
        error: error.to_owned(),
    }
}

#[test]
fn reading_ids_count_up() {
    assert_eq!(ReadingId::default().next(), ReadingId(1));
    assert_eq!(ReadingId(1).next(), ReadingId(2));
}

#[test]
fn a_new_session_has_no_current_sentence() {
    let session = Session::new(NOW);
    assert_eq!(session.id(), NOW);
    assert_eq!(session.current(), None);
}

#[test]
fn started_of_this_reading_highlights_the_sentence() {
    let mut session = Session::new(NOW);
    assert_eq!(
        react(Some(&mut session), started(NOW, 3)),
        Reaction::Highlight(3)
    );
    assert_eq!(session.current(), Some(3));
}

#[test]
fn started_of_an_earlier_reading_is_ignored() {
    let mut session = Session::new(NOW);
    react(Some(&mut session), started(NOW, 1));
    assert_eq!(react(Some(&mut session), started(OLD, 4)), Reaction::Ignore);
    assert_eq!(session.current(), Some(1));
}

#[test]
fn reading_events_without_a_session_are_ignored() {
    assert_eq!(react(None, started(NOW, 0)), Reaction::Ignore);
    assert_eq!(
        react(None, Event::Finished { reading: NOW }),
        Reaction::Ignore
    );
    assert_eq!(react(None, skipped(NOW, 0, "bad")), Reaction::Ignore);
}

#[test]
fn finished_of_this_reading_ends_it() {
    let mut session = Session::new(NOW);
    assert_eq!(
        react(Some(&mut session), Event::Finished { reading: NOW }),
        Reaction::End
    );
}

// The Finished that a replaced or stopped reading sends later is ignored,
// so the window never ends a reading twice
#[test]
fn finished_of_an_earlier_reading_is_ignored() {
    let mut session = Session::new(NOW);
    assert_eq!(
        react(Some(&mut session), Event::Finished { reading: OLD }),
        Reaction::Ignore
    );
}

#[test]
fn the_first_skipped_sentence_shows_a_toast() {
    let mut session = Session::new(NOW);
    assert_eq!(
        react(Some(&mut session), skipped(NOW, 2, "unsupported text")),
        Reaction::Toast("Sentence 3 was skipped: unsupported text".to_owned())
    );
}

#[test]
fn later_skipped_sentences_of_the_reading_are_quiet() {
    let mut session = Session::new(NOW);
    react(Some(&mut session), skipped(NOW, 0, "a"));
    assert_eq!(
        react(Some(&mut session), skipped(NOW, 1, "b")),
        Reaction::Ignore
    );
    assert_eq!(
        react(Some(&mut session), started(NOW, 2)),
        Reaction::Highlight(2)
    );
}

#[test]
fn a_skip_from_an_earlier_reading_is_ignored() {
    let mut session = Session::new(NOW);
    assert_eq!(
        react(Some(&mut session), skipped(OLD, 0, "a")),
        Reaction::Ignore
    );
    assert_eq!(
        react(Some(&mut session), skipped(NOW, 0, "b")),
        Reaction::Toast("Sentence 1 was skipped: b".to_owned())
    );
}

// Previous and Next restart under a new
// id at the sentence they asked for, and warn again on the next skip
#[test]
fn a_restart_takes_the_new_id_and_the_start_sentence() {
    let mut session = Session::new(OLD);
    react(Some(&mut session), started(OLD, 4));
    react(Some(&mut session), skipped(OLD, 5, "a"));
    session.restart(NOW, 5);
    assert_eq!(session.id(), NOW);
    assert_eq!(session.current(), Some(5));
    assert_eq!(react(Some(&mut session), started(OLD, 6)), Reaction::Ignore);
    assert_eq!(
        react(Some(&mut session), skipped(NOW, 5, "a")),
        Reaction::Toast("Sentence 6 was skipped: a".to_owned())
    );
}

// A second Next before the first is heard counts
// from the sentence the first one asked for
#[test]
fn a_quick_second_next_counts_from_the_first_next() {
    let mut session = Session::new(OLD);
    react(Some(&mut session), started(OLD, 2));
    let first = skip_target(session.current(), 1, 10).expect("sentence 3 exists");
    session.restart(NOW, first);
    assert_eq!(skip_target(session.current(), 1, 10), Some(4));
}

#[test]
fn save_events_show_toasts() {
    let path = PathBuf::from("/home/u/a.wav");
    assert_eq!(
        react(None, Event::Saved(path.clone())),
        Reaction::Toast("Saved /home/u/a.wav".to_owned())
    );
    let mut session = Session::new(NOW);
    assert_eq!(
        react(
            Some(&mut session),
            Event::SaveFailed("disk full".to_owned())
        ),
        Reaction::Toast("disk full".to_owned())
    );
    assert_eq!(session.current(), None);
}

#[test]
fn only_the_current_reading_can_be_aborted() {
    let mut session = Session::new(NOW);
    let aborted = |reading| Event::Aborted {
        reading,
        error: "Reading stopped: x".to_owned(),
    };
    assert_eq!(react(Some(&mut session), aborted(OLD)), Reaction::Ignore);
    assert_eq!(
        react(Some(&mut session), aborted(NOW)),
        Reaction::Fail("Reading stopped: x".to_owned())
    );
}

#[test]
fn failed_ends_the_reading_and_shows_the_error() {
    let mut session = Session::new(NOW);
    assert_eq!(
        react(
            Some(&mut session),
            Event::Failed("no audio output: x".to_owned())
        ),
        Reaction::Fail("no audio output: x".to_owned())
    );
    assert_eq!(
        react(None, Event::Failed("no audio output: x".to_owned())),
        Reaction::Fail("no audio output: x".to_owned())
    );
}
