//! What the window does with each speech event.
//! Events name their reading; events from an earlier reading change nothing.

use crate::reader::{Event, ReadingId};

/// The window's view of the reading in progress: its id, the sentence last heard, and whether
/// a skipped sentence has been shown yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    id: ReadingId,
    current: Option<usize>,
    warned: bool,
}

impl Session {
    pub fn new(id: ReadingId) -> Self {
        Self {
            id,
            current: None,
            warned: false,
        }
    }

    pub fn id(&self) -> ReadingId {
        self.id
    }

    /// The sentence the reading is at: the one it was asked to start from, then each one
    /// reported as audible.
    pub fn current(&self) -> Option<usize> {
        self.current
    }

    /// Continues the same text as reading `id` from sentence `start`, so a skip before `start`
    /// is heard counts from it; the next skipped sentence shows a toast again.
    pub fn restart(&mut self, id: ReadingId, start: usize) {
        self.id = id;
        self.current = Some(start);
        self.warned = false;
    }
}

/// What the window does for one event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reaction {
    Ignore,
    /// Highlight this sentence of the reading.
    Highlight(usize),
    /// The reading is over.
    End,
    Toast(String),
    /// End the reading, if any, and show this error.
    Fail(String),
}

/// The reaction to `event`, updating `session` for events of its reading.
pub fn react(session: Option<&mut Session>, event: Event) -> Reaction {
    match event {
        Event::Started { reading, sentence } => {
            this(session, reading).map_or(Reaction::Ignore, |session| {
                session.current = Some(sentence);
                Reaction::Highlight(sentence)
            })
        }
        Event::Finished { reading } => {
            this(session, reading).map_or(Reaction::Ignore, |_| Reaction::End)
        }
        Event::Skipped {
            reading,
            sentence,
            error,
        } => this(session, reading)
            .map_or(Reaction::Ignore, |session| warn(session, sentence, &error)),
        Event::Aborted { reading, error } => {
            this(session, reading).map_or(Reaction::Ignore, |_| Reaction::Fail(error))
        }
        Event::Saved(path) => Reaction::Toast(format!("Saved {}", path.display())),
        Event::SaveFailed(error) => Reaction::Toast(error),
        Event::Failed(error) => Reaction::Fail(error),
    }
}

fn this(session: Option<&mut Session>, reading: ReadingId) -> Option<&mut Session> {
    session.filter(|session| session.id == reading)
}

/// A toast for the first skipped sentence of a reading only.
fn warn(session: &mut Session, sentence: usize, error: &str) -> Reaction {
    if std::mem::replace(&mut session.warned, true) {
        return Reaction::Ignore;
    }
    Reaction::Toast(format!(
        "Sentence {} was skipped: {error}",
        sentence.saturating_add(1)
    ))
}
