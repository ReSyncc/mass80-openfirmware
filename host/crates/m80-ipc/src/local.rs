//! Local stream transport: Unix domain sockets on macOS/Linux, named pipes on Windows. Uses only
//! Tokio's native APIs (no extra dependency).
//!
//! Security: on Unix the socket's parent directory is created with mode 0700 when we create it,
//! and the socket file is chmod 0600, so only the owning user can connect. On Windows the pipe
//! rejects remote clients; its DACL is the default for the user's token (owner, SYSTEM and
//! administrators) — **untested**.

use std::io;

use tokio::io::{AsyncRead, AsyncWrite};

/// A connected local stream.
pub trait LocalStream: AsyncRead + AsyncWrite + Send + Unpin + 'static {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin + 'static> LocalStream for T {}

/// Boxed local stream.
pub type BoxStream = Box<dyn LocalStream>;

/// Connects to the service endpoint at `path`.
pub async fn connect(path: &str) -> io::Result<BoxStream> {
    imp::connect(path).await
}

/// Listening endpoint.
#[derive(Debug)]
pub struct Listener {
    inner: imp::Listener,
}

impl Listener {
    /// Binds `path`. On Unix a stale socket file is removed first, but if another process is
    /// accepting on it, binding fails with `AddrInUse`.
    pub async fn bind(path: &str) -> io::Result<Listener> {
        Ok(Listener {
            inner: imp::Listener::bind(path).await?,
        })
    }

    /// Waits for the next client.
    pub async fn accept(&mut self) -> io::Result<BoxStream> {
        self.inner.accept().await
    }

    /// The endpoint path.
    pub fn path(&self) -> &str {
        self.inner.path()
    }
}

#[cfg(unix)]
mod imp {
    use super::*;
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    use std::path::Path;
    use tokio::net::{UnixListener, UnixStream};

    pub async fn connect(path: &str) -> io::Result<BoxStream> {
        Ok(Box::new(UnixStream::connect(path).await?))
    }

    #[derive(Debug)]
    pub struct Listener {
        listener: UnixListener,
        path: String,
    }

    impl Listener {
        pub async fn bind(path: &str) -> io::Result<Listener> {
            let p = Path::new(path);
            if let Some(dir) = p.parent() {
                if !dir.as_os_str().is_empty() && !dir.exists() {
                    std::fs::DirBuilder::new()
                        .recursive(true)
                        .mode(0o700)
                        .create(dir)?;
                }
            }
            if p.exists() {
                if UnixStream::connect(p).await.is_ok() {
                    return Err(io::Error::new(
                        io::ErrorKind::AddrInUse,
                        format!("{path} is in use by another process"),
                    ));
                }
                std::fs::remove_file(p)?;
            }
            let listener = UnixListener::bind(p)?;
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o600))?;
            Ok(Listener {
                listener,
                path: path.to_owned(),
            })
        }

        pub async fn accept(&mut self) -> io::Result<BoxStream> {
            let (s, _) = self.listener.accept().await?;
            Ok(Box::new(s))
        }

        pub fn path(&self) -> &str {
            &self.path
        }
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(windows)]
mod imp {
    //! Named pipes. **Untested** (developed on macOS); compiles for `x86_64-pc-windows-msvc`.
    use super::*;
    use std::time::Duration;
    use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions};

    /// `ERROR_PIPE_BUSY`.
    const PIPE_BUSY: i32 = 231;

    pub async fn connect(path: &str) -> io::Result<BoxStream> {
        for _ in 0..50 {
            match ClientOptions::new().open(path) {
                Ok(c) => return Ok(Box::new(c)),
                Err(e) if e.raw_os_error() == Some(PIPE_BUSY) => {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::new(io::ErrorKind::TimedOut, "named pipe busy"))
    }

    #[derive(Debug)]
    pub struct Listener {
        next: NamedPipeServer,
        path: String,
    }

    impl Listener {
        pub async fn bind(path: &str) -> io::Result<Listener> {
            // first_pipe_instance makes a second service instance fail here.
            let next = ServerOptions::new()
                .first_pipe_instance(true)
                .reject_remote_clients(true)
                .create(path)?;
            Ok(Listener {
                next,
                path: path.to_owned(),
            })
        }

        pub async fn accept(&mut self) -> io::Result<BoxStream> {
            self.next.connect().await?;
            let fresh = ServerOptions::new()
                .reject_remote_clients(true)
                .create(&self.path)?;
            let connected = std::mem::replace(&mut self.next, fresh);
            Ok(Box::new(connected))
        }

        pub fn path(&self) -> &str {
            &self.path
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn bind_accept_permissions_and_stale_cleanup() {
        let t = tempfile::tempdir().unwrap();
        let path = t.path().join("sub/test.sock");
        let path = path.to_str().unwrap().to_owned();
        let mut l = Listener::bind(&path).await.unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let dir_mode = std::fs::metadata(t.path().join("sub"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(dir_mode, 0o700);

        let client = tokio::spawn({
            let path = path.clone();
            async move {
                let mut c = connect(&path).await.unwrap();
                c.write_all(b"hi\n").await.unwrap();
            }
        });
        let mut s = l.accept().await.unwrap();
        let mut buf = [0u8; 3];
        s.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, b"hi\n");
        client.await.unwrap();

        // A live listener blocks a second bind (the probe connection is harmless).
        let err = Listener::bind(&path).await.unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AddrInUse);

        drop(l);
        assert!(
            !std::path::Path::new(&path).exists(),
            "socket removed on drop"
        );

        // A stale socket file (no listener) is replaced.
        std::fs::write(&path, b"").unwrap();
        let _l = Listener::bind(&path).await.unwrap();
    }
}
