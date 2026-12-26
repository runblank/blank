//! Limits on the connections a machine's public door accepts.

use axum::serve::Listener;
use std::{
    future::Future,
    io,
    net::SocketAddr,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::{TcpListener, TcpStream},
    sync::{OwnedSemaphorePermit, Semaphore},
    time::{Sleep, sleep},
};
const MOST_CONNECTIONS: usize = 512;
const HEADER_WAIT: Duration = Duration::from_secs(10);
const MOST_HEADERS: usize = 64 * 1024;
const HEADERS_END: u32 = u32::from_be_bytes(*b"\r\n\r\n");
pub(crate) struct Limited {
    listener: TcpListener,
    room: Arc<Semaphore>,
}
impl Limited {
    pub(crate) fn new(listener: TcpListener) -> Limited {
        Limited {
            listener,
            room: Arc::new(Semaphore::new(MOST_CONNECTIONS)),
        }
    }
}
pub(crate) struct Connection {
    stream: TcpStream,
    _place: OwnedSemaphorePermit,
    deadline: Pin<Box<Sleep>>,
    headers: bool,
    total: usize,
    tail: u32,
}
impl Connection {
    fn new(stream: TcpStream, place: OwnedSemaphorePermit) -> Connection {
        Connection {
            stream,
            _place: place,
            deadline: Box::pin(sleep(HEADER_WAIT)),
            headers: false,
            total: 0,
            tail: 0,
        }
    }

    /// Notes bytes that came from the client until the end of its request headers.
    fn read_headers(&mut self, bytes: &[u8]) -> io::Result<()> {
        for &byte in bytes {
            self.total += 1;
            self.tail = (self.tail << 8) | u32::from(byte);
            if self.tail == HEADERS_END {
                self.headers = true;
                return Ok(());
            }
        }
        if self.total > MOST_HEADERS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "the request headers are too long",
            ));
        }
        Ok(())
    }

    fn deadline_passed(&mut self, cx: &mut Context<'_>) -> bool {
        !self.headers && self.deadline.as_mut().poll(cx).is_ready()
    }
}

impl AsyncRead for Connection {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if self.deadline_passed(cx) {
            return Poll::Ready(Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "the request headers took too long",
            )));
        }
        let before = buf.filled().len();
        let result = Pin::new(&mut self.stream).poll_read(cx, buf);
        if let Poll::Ready(Ok(())) = &result
            && !self.headers
            && let Err(error) = self.read_headers(&buf.filled()[before..])
        {
            return Poll::Ready(Err(error));
        }
        result
    }
}

impl AsyncWrite for Connection {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

impl Listener for Limited {
    type Io = Connection;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            let (stream, addr) = match self.listener.accept().await {
                Ok(accepted) => accepted,
                Err(_) => {
                    sleep(Duration::from_millis(20)).await;
                    continue;
                }
            };
            let Ok(place) = self.room.clone().try_acquire_owned() else {
                drop(stream);
                sleep(Duration::from_millis(5)).await;
                continue;
            };
            let _ = stream.set_nodelay(true);
            return (Connection::new(stream, place), addr);
        }
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        self.listener.local_addr()
    }
}
