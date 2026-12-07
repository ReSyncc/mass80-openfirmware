//! The handshake (README "Confirmed", 2.): `status` on a fresh connection, read on the raw stream before
//! any client exists, so a connection the bridge does not keep (another `api_major`) is closed for good
//! when it is dropped. A connection it keeps becomes an `m80_ipc::Client` with whatever was read past
//! the answer handed back first ([`Prefixed`]).

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use m80_ipc::local::BoxStream;
use serde_json::Value;
use tokio::io::{
    AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader, ReadBuf,
};

/// The longest handshake answer read (a `status` is a few KiB).
const MAX_LINE: usize = 1 << 20;

/// Sends `status` and waits for its answer; returns the result and the stream to keep using. Bound it
/// with a timeout: it waits as long as the service does.
pub async fn handshake(stream: BoxStream) -> io::Result<(Value, BoxStream)> {
    let mut rd = BufReader::new(stream);
    rd.get_mut()
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":0,\"method\":\"status\",\"params\":{}}\n")
        .await?;
    rd.get_mut().flush().await?;
    let mut line = Vec::new();
    loop {
        line.clear();
        let n = (&mut rd)
            .take(MAX_LINE as u64)
            .read_until(b'\n', &mut line)
            .await?;
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let msg: Value = match serde_json::from_slice(&line) {
            Ok(v) => v,
            Err(_) if line.len() >= MAX_LINE => return Err(io::ErrorKind::InvalidData.into()),
            Err(_) => continue,
        };
        // A notification (no id) before the answer is skipped.
        if msg.get("id") != Some(&Value::from(0)) {
            continue;
        }
        if let Some(e) = msg.get("error") {
            return Err(io::Error::other(format!("status failed: {e}")));
        }
        let result = msg.get("result").cloned().unwrap_or(Value::Null);
        if !result.is_object() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let rest = rd.buffer().to_vec();
        let inner = rd.into_inner();
        let stream: BoxStream = if rest.is_empty() {
            inner
        } else {
            Box::new(Prefixed {
                rest,
                pos: 0,
                inner,
            })
        };
        return Ok((result, stream));
    }
}

/// A stream that first yields bytes already read from it.
struct Prefixed {
    rest: Vec<u8>,
    pos: usize,
    inner: BoxStream,
}

impl AsyncRead for Prefixed {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if self.pos < self.rest.len() {
            let n = (self.rest.len() - self.pos).min(buf.remaining());
            let start = self.pos;
            buf.put_slice(&self.rest[start..start + n]);
            self.pos += n;
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl AsyncWrite for Prefixed {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}
