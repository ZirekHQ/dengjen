//! Continues a body that the overall time limit cut (RULE-213).

use std::io::{self, Read};

/// Reads `body`, and asks `reopen` for the rest from the byte reached when the overall time limit
/// ends a connection.
///
/// A connection that delivered no byte is not replaced, so a silent server ends the read.
pub(crate) struct Resuming<B, F> {
    body: B,
    position: u64,
    delivered: bool,
    reopen: F,
}

impl<B, F> Resuming<B, F> {
    /// `position` is the offset in the whole file of the first byte of `body`.
    pub(crate) fn new(body: B, position: u64, reopen: F) -> Self {
        Self {
            body,
            position,
            delivered: false,
            reopen,
        }
    }
}

fn hit_overall_limit(error: &io::Error) -> bool {
    let cause = error
        .get_ref()
        .and_then(|cause| cause.downcast_ref::<ureq::Error>());
    matches!(cause, Some(ureq::Error::Timeout(ureq::Timeout::RecvBody)))
}

impl<B: Read, F: FnMut(u64) -> Option<B>> Read for Resuming<B, F> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        loop {
            let error = match self.body.read(out) {
                Ok(read) => {
                    self.position += read as u64;
                    self.delivered |= read > 0;
                    return Ok(read);
                }
                Err(error) => error,
            };
            let resumable = hit_overall_limit(&error) && std::mem::take(&mut self.delivered);
            match resumable.then(|| (self.reopen)(self.position)).flatten() {
                Some(body) => self.body = body,
                None => return Err(error),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    type Step = Result<&'static [u8], fn() -> io::Error>;

    struct Script(VecDeque<Step>);

    impl Read for Script {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            match self.0.pop_front() {
                Some(Ok(bytes)) => {
                    out[..bytes.len()].copy_from_slice(bytes);
                    Ok(bytes.len())
                }
                Some(Err(error)) => Err(error()),
                None => Ok(0),
            }
        }
    }

    fn script(steps: &[Step]) -> Script {
        Script(steps.iter().copied().collect())
    }

    fn limit() -> io::Error {
        io::Error::other(ureq::Error::Timeout(ureq::Timeout::RecvBody))
    }

    fn reset() -> io::Error {
        io::ErrorKind::ConnectionReset.into()
    }

    fn run(first: &[Step], later: &[&[Step]]) -> (io::Result<Vec<u8>>, Vec<u64>) {
        let mut later: VecDeque<Script> = later.iter().map(|steps| script(steps)).collect();
        let (mut asked, mut bytes) = (Vec::new(), Vec::new());
        let result = Resuming::new(script(first), 10, |from| {
            asked.push(from);
            later.pop_front()
        })
        .read_to_end(&mut bytes);
        (result.map(|_| bytes), asked)
    }

    #[test]
    fn each_cut_continues_from_the_byte_reached() {
        let (result, asked) = run(
            &[Ok(b"abc"), Err(limit)],
            &[&[Ok(b"de"), Err(limit)], &[Ok(b"f")]],
        );
        assert_eq!(result.unwrap(), b"abcdef");
        assert_eq!(asked, [13, 15]);
    }

    #[test]
    fn a_connection_without_a_byte_is_not_replaced() {
        let (result, asked) = run(&[Ok(b"abc"), Err(limit)], &[&[Err(limit)], &[Ok(b"x")]]);
        assert!(hit_overall_limit(&result.unwrap_err()));
        assert_eq!(asked, [13]);
    }

    #[test]
    fn the_first_error_is_kept_when_the_rest_is_refused() {
        let (result, asked) = run(&[Ok(b"abc"), Err(limit)], &[]);
        assert!(hit_overall_limit(&result.unwrap_err()));
        assert_eq!(asked, [13]);
    }

    #[test]
    fn any_other_error_is_returned_at_once() {
        let (result, asked) = run(&[Ok(b"abc"), Err(reset)], &[&[Ok(b"x")]]);
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::ConnectionReset);
        assert_eq!(asked, Vec::<u64>::new());
    }
}
