//! Reads the server's commands and data blocks on their own thread, so that a `STOP` is seen
//! while speech plays, and holds each to [`MAX_INPUT_BYTES`].

use std::collections::VecDeque;
use std::io::{self, BufRead, Read};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use crate::protocol::{Command, Interrupt};
use crate::MAX_INPUT_BYTES;

pub(crate) enum Block {
    Lines(Vec<String>),
    TooLong,
}

/// A command goes out before its block is read: the server sends the block only after the reply
/// to the command.
enum Event {
    Command(Command),
    Block(Block),
}

pub(crate) struct Input {
    receiver: Receiver<io::Result<Event>>,
    queued: VecDeque<io::Result<Event>>,
}

impl Input {
    pub(crate) fn spawn(mut source: impl BufRead + Send + 'static) -> io::Result<Self> {
        let (sender, receiver) = mpsc::channel();
        thread::Builder::new()
            .name("sd_dengjen-stdin".to_owned())
            .spawn(move || {
                if let Err(error) = forward(&mut source, &sender) {
                    // A closed channel means that the session is over.
                    let _ = sender.send(Err(error));
                }
            })?;
        Ok(Self {
            receiver,
            queued: VecDeque::new(),
        })
    }

    /// Waits for the next command. `None` is the end of the input.
    pub(crate) fn next_command(&mut self) -> io::Result<Option<Command>> {
        while let Some(event) = self.next_event()? {
            if let Event::Command(command) = event {
                return Ok(Some(command));
            }
        }
        Ok(None)
    }

    /// Waits for the block of the command just read. `None` when the input ends inside it.
    pub(crate) fn next_block(&mut self) -> io::Result<Option<Block>> {
        Ok(self.next_event()?.and_then(|event| match event {
            Event::Block(block) => Some(block),
            Event::Command(_) => None,
        }))
    }

    fn next_event(&mut self) -> io::Result<Option<Event>> {
        self.queued
            .pop_front()
            .or_else(|| self.receiver.recv().ok())
            .transpose()
    }

    /// The first interrupt already received, even behind other commands. Consumes `STOP` and
    /// `PAUSE`; `QUIT` stays queued for the session to answer.
    pub(crate) fn interrupt(&mut self) -> Option<Interrupt> {
        self.queued.extend(self.receiver.try_iter());
        let (index, interrupt) =
            self.queued
                .iter()
                .enumerate()
                .find_map(|(index, event)| match event {
                    Ok(Event::Command(Command::Interrupt(interrupt))) => Some((index, *interrupt)),
                    _ => None,
                })?;
        if interrupt != Interrupt::Quit {
            self.queued.remove(index);
        }
        Some(interrupt)
    }
}

/// Sends events until the input ends or the session drops the receiver.
fn forward(source: &mut impl BufRead, sender: &Sender<io::Result<Event>>) -> io::Result<()> {
    while let Some(line) = read_line(source)? {
        let command = line
            .text
            .map_or(Command::Unknown, |text| Command::parse(&text));
        let has_block = command.opens_block();
        let mut open = sender.send(Ok(Event::Command(command))).is_ok();
        if open && has_block {
            open = read_block(source)?
                .is_some_and(|block| sender.send(Ok(Event::Block(block))).is_ok());
        }
        if !open {
            break;
        }
    }
    Ok(())
}

/// `text` is `None` when the line is over the limit. `bytes` excludes only the final `\n`.
struct Line {
    text: Option<String>,
    bytes: usize,
}

fn read_line(source: &mut impl BufRead) -> io::Result<Option<Line>> {
    let mut raw = Vec::new();
    let limit = MAX_INPUT_BYTES as u64 + 1;
    if source.by_ref().take(limit).read_until(b'\n', &mut raw)? == 0 {
        return Ok(None);
    }
    let bytes = raw.strip_suffix(b"\n").unwrap_or(&raw).len();
    if bytes > MAX_INPUT_BYTES {
        source.skip_until(b'\n')?;
        return Ok(Some(Line { text: None, bytes }));
    }
    let text = String::from_utf8_lossy(&raw);
    let text = Some(text.trim_end_matches(['\n', '\r']).to_owned());
    Ok(Some(Line { text, bytes }))
}

/// Reads up to the lone `.` and strips one leading `.` from each line. `None` when the input ends
/// first. A block over the limit is still read to its end, so the next command stays in step.
fn read_block(source: &mut impl BufRead) -> io::Result<Option<Block>> {
    let mut lines = Vec::new();
    // Every line takes one byte more for its line break, but the last line has none.
    let mut room = Some(MAX_INPUT_BYTES + 1);
    while let Some(line) = read_line(source)? {
        if line.text.as_deref() == Some(".") {
            return Ok(Some(room.map_or(Block::TooLong, |_| Block::Lines(lines))));
        }
        room = room.and_then(|room| room.checked_sub(line.bytes + 1));
        match line.text.filter(|_| room.is_some()) {
            Some(text) => lines.push(unescaped(text)),
            None => lines.clear(),
        }
    }
    Ok(None)
}

fn unescaped(line: String) -> String {
    match line.strip_prefix('.') {
        Some(rest) => rest.to_owned(),
        None => line,
    }
}
