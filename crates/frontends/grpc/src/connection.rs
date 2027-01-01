//! Limits on connections that have not sent an accepted request yet.

use std::collections::BTreeMap;
use std::future::Future;
use std::io::{self, ErrorKind, IoSlice};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::oneshot;
use tokio::time::Sleep;
use tonic::transport::server::Connected;

/// How long a connection may wait for its first accepted request.
const FIRST_REQUEST_LIMIT: Duration = Duration::from_secs(30);

/// How many connections may wait for their first accepted request at the same time.
const WAITING_CAP: usize = 64;

/// The connections that wait for their first accepted request, in arrival order.
#[derive(Clone)]
pub(crate) struct WaitingConnections {
    list: Arc<Mutex<WaitingList>>,
    limit: Duration,
    cap: usize,
}

#[derive(Default)]
struct WaitingList {
    next_id: u64,
    /// Sending tells a connection that it is accepted; dropping the sender evicts it.
    connections: BTreeMap<u64, oneshot::Sender<()>>,
}

impl Default for WaitingConnections {
    fn default() -> Self {
        Self::new(FIRST_REQUEST_LIMIT, WAITING_CAP)
    }
}

impl WaitingConnections {
    fn new(limit: Duration, cap: usize) -> Self {
        Self {
            list: Arc::default(),
            limit,
            cap,
        }
    }

    /// Adds `io` to the waiting connections and evicts the oldest ones above the cap.
    ///
    /// Reads and writes on an evicted connection, or on one that passes the time limit, fail
    /// with [`ErrorKind::TimedOut`].
    pub(crate) fn guard<S>(&self, io: S) -> GuardedStream<S> {
        let (sender, accepted) = oneshot::channel();
        let mark = AcceptedMark {
            waiting: self.clone(),
            id: self.add(sender),
        };
        let limit = Box::pin(tokio::time::sleep(self.limit));
        GuardedStream {
            io,
            mark,
            state: State::Waiting { accepted, limit },
        }
    }

    fn add(&self, sender: oneshot::Sender<()>) -> u64 {
        let mut list = self.lock();
        let id = list.next_id;
        list.next_id += 1;
        list.connections.insert(id, sender);
        while list.connections.len() > self.cap {
            list.connections.pop_first();
        }
        id
    }

    fn remove(&self, id: u64) -> bool {
        self.lock().connections.remove(&id).is_some()
    }

    fn accept(&self, id: u64) {
        let mut list = self.lock();
        if let Some(connection) = list.connections.remove(&id) {
            // Sent under the lock: a connection missing from the list already has its answer.
            let _ = connection.send(());
        }
    }

    fn lock(&self) -> MutexGuard<'_, WaitingList> {
        self.list.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Identifies the connection of a request in the request's extensions.
#[derive(Clone)]
pub(crate) struct AcceptedMark {
    waiting: WaitingConnections,
    id: u64,
}

impl AcceptedMark {
    /// Exempts the connection from the time limit and the cap for the rest of its life.
    pub(crate) fn set(&self) {
        self.waiting.accept(self.id);
    }
}

enum State {
    Waiting {
        accepted: oneshot::Receiver<()>,
        limit: Pin<Box<Sleep>>,
    },
    Accepted,
    Refused,
}

/// A connection that [`WaitingConnections`] can close until its [`AcceptedMark`] is set.
pub(crate) struct GuardedStream<S> {
    io: S,
    mark: AcceptedMark,
    state: State,
}

impl<S> GuardedStream<S> {
    fn poll_guard(&mut self, cx: &mut Context<'_>) -> io::Result<()> {
        if let Some(is_accepted) = self.poll_decision(cx) {
            self.state = if is_accepted {
                State::Accepted
            } else {
                State::Refused
            };
        }
        match self.state {
            State::Refused => Err(io::Error::new(
                ErrorKind::TimedOut,
                "no accepted request arrived in time",
            )),
            State::Waiting { .. } | State::Accepted => Ok(()),
        }
    }

    /// Whether the connection is accepted, once that is known; `None` when nothing changed.
    fn poll_decision(&mut self, cx: &mut Context<'_>) -> Option<bool> {
        let State::Waiting { accepted, limit } = &mut self.state else {
            return None;
        };
        if let Poll::Ready(answer) = Pin::new(&mut *accepted).poll(cx) {
            return Some(answer.is_ok());
        }
        if limit.as_mut().poll(cx).is_pending() {
            return None;
        }
        let timed_out = self.mark.waiting.remove(self.mark.id);
        Some(!timed_out && accepted.try_recv().is_ok())
    }
}

impl<S> Drop for GuardedStream<S> {
    fn drop(&mut self) {
        self.mark.waiting.remove(self.mark.id);
    }
}

impl<S> Connected for GuardedStream<S> {
    type ConnectInfo = AcceptedMark;

    fn connect_info(&self) -> AcceptedMark {
        self.mark.clone()
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for GuardedStream<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        self.poll_guard(cx)?;
        Pin::new(&mut self.io).poll_read(cx, buf)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for GuardedStream<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.poll_guard(cx)?;
        Pin::new(&mut self.io).poll_write(cx, buf)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        self.poll_guard(cx)?;
        Pin::new(&mut self.io).poll_write_vectored(cx, bufs)
    }

    fn is_write_vectored(&self) -> bool {
        self.io.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{duplex, AsyncReadExt, AsyncWriteExt, DuplexStream};
    use tokio::time::{sleep, timeout, Instant};

    const LIMIT: Duration = Duration::from_secs(2);
    const LONG: Duration = Duration::from_secs(30);

    fn connect(waiting: &WaitingConnections) -> (GuardedStream<DuplexStream>, DuplexStream) {
        let (server, client) = duplex(16);
        (waiting.guard(server), client)
    }

    async fn read_error(stream: &mut GuardedStream<DuplexStream>) -> ErrorKind {
        let read = timeout(LONG, stream.read_u8()).await;
        read.expect("the connection stays open")
            .expect_err("data")
            .kind()
    }

    #[tokio::test]
    async fn a_silent_connection_fails_at_the_limit() {
        let waiting = WaitingConnections::new(LIMIT, 2);
        let start = Instant::now();
        let (mut stream, _client) = connect(&waiting);

        assert_eq!(read_error(&mut stream).await, ErrorKind::TimedOut);

        assert!(start.elapsed() >= LIMIT);
        assert_eq!(read_error(&mut stream).await, ErrorKind::TimedOut);
    }

    #[tokio::test]
    async fn received_data_does_not_extend_the_limit() {
        let waiting = WaitingConnections::new(LIMIT, 2);
        let (mut stream, mut client) = connect(&waiting);
        sleep(LIMIT / 2).await;
        client.write_u8(7).await.expect("send");
        assert_eq!(stream.read_u8().await.expect("read"), 7);
        let start = Instant::now();

        assert_eq!(read_error(&mut stream).await, ErrorKind::TimedOut);

        assert!(start.elapsed() < LIMIT);
    }

    #[tokio::test]
    async fn a_write_that_the_client_does_not_read_fails_at_the_limit() {
        let waiting = WaitingConnections::new(LIMIT, 2);
        let (mut stream, _client) = connect(&waiting);

        let write = timeout(LONG, stream.write_all(&[0; 64])).await;

        let error = write.expect("the write stays blocked").expect_err("sent");
        assert_eq!(error.kind(), ErrorKind::TimedOut);
    }

    #[tokio::test]
    async fn an_accepted_connection_transfers_data_after_the_limit() {
        let waiting = WaitingConnections::new(LIMIT, 2);
        let (mut stream, mut client) = connect(&waiting);
        stream.connect_info().set();

        sleep(LIMIT * 2).await;

        client.write_u8(7).await.expect("send");
        assert_eq!(stream.read_u8().await.expect("read"), 7);
        stream.write_u8(8).await.expect("reply");
        assert_eq!(client.read_u8().await.expect("receive"), 8);
    }

    #[tokio::test]
    async fn a_reply_that_crosses_the_limit_arrives_whole() {
        let waiting = WaitingConnections::new(LIMIT, 2);
        let (mut stream, mut client) = connect(&waiting);
        client.write_u8(0).await.expect("request");
        stream.read_u8().await.expect("read the request");
        stream.connect_info().set();

        tokio::spawn(async move {
            for part in 1..=10 {
                stream.write_u8(part).await.expect("reply");
                sleep(LIMIT / 4).await;
            }
        });

        let mut reply = Vec::new();
        client.read_to_end(&mut reply).await.expect("receive");
        assert_eq!(reply, (1..=10).collect::<Vec<u8>>());
    }

    #[tokio::test]
    async fn a_new_connection_above_the_cap_evicts_the_oldest_at_once() {
        let waiting = WaitingConnections::new(LIMIT, 2);
        let start = Instant::now();
        let (mut first, _first_client) = connect(&waiting);
        let (mut second, _second_client) = connect(&waiting);
        let (_third, _third_client) = connect(&waiting);

        assert_eq!(read_error(&mut first).await, ErrorKind::TimedOut);
        assert!(start.elapsed() < LIMIT);

        assert_eq!(read_error(&mut second).await, ErrorKind::TimedOut);
        assert!(start.elapsed() >= LIMIT);
    }

    #[tokio::test]
    async fn an_eviction_ends_a_read_that_already_waits() {
        let waiting = WaitingConnections::new(LIMIT, 1);
        let start = Instant::now();
        let (mut first, _first_client) = connect(&waiting);
        let read = tokio::spawn(async move { read_error(&mut first).await });
        tokio::task::yield_now().await;

        let (_second, _second_client) = connect(&waiting);

        assert_eq!(read.await.expect("read task"), ErrorKind::TimedOut);
        assert!(start.elapsed() < LIMIT);
    }

    #[tokio::test]
    async fn accepted_and_closed_connections_do_not_count_toward_the_cap() {
        let waiting = WaitingConnections::new(LIMIT, 1);
        let (mut accepted, mut accepted_client) = connect(&waiting);
        accepted.connect_info().set();
        drop(connect(&waiting));
        assert!(waiting.lock().connections.is_empty());
        let (mut last, mut last_client) = connect(&waiting);

        accepted_client.write_u8(7).await.expect("send");
        last_client.write_u8(8).await.expect("send");

        assert_eq!(accepted.read_u8().await.expect("accepted"), 7);
        assert_eq!(last.read_u8().await.expect("last"), 8);
        assert_eq!(waiting.lock().connections.len(), 1);
    }
}
