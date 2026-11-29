//! The caller side of a Pen 2 service stream: spawn `goat2-pen pipe --node <id> --noise <key> --home <dir>
//! @<service>` and accept only its exact ready line (pen/protocol/CONTRACT.md "Exact dial and the ready line").
//! Ported from v1 `packages/pen-protocol/src/ready.ts` (awaitPenReady) @ 916b5ccc1b2: the same 128-byte cap,
//! 25 s deadline, fail-closed stdout rule, kill-and-wait on every failure and a bounded stderr tail.

use std::path::Path;
use std::pin::Pin;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, ReadBuf};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

use super::home::{NodeError, PenNode};
use super::key::{decode_key32, valid_service_name};

/// The ready line is read up to its LF with this cap (ready.ts:6).
pub const READY_CAP: usize = 128;
/// From spawn to a verified ready line: Pen's 15 s dial and 10 s handshake (ready.ts:7).
pub const READY_DEADLINE: Duration = Duration::from_secs(25);
/// What stays of the child's stderr after the ready line, for error text (ready.ts:9).
pub const STDERR_TAIL: usize = 4096;

/// The member to dial, as the snapshot watch reported it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceTarget {
    pub node_id: String,
    pub noise_pub: String,
}

/// Why no stream opened (ready.ts:11 PenReadyFailure). Each one left no child running.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("{0}")]
    Node(#[from] NodeError),
    #[error("invalid {0}")]
    Invalid(&'static str),
    #[error("the pipe did not start: {0}")]
    Spawn(std::io::Error),
    #[error("the pipe's first stderr line is not the ready line for the requested member")]
    Line,
    #[error("the pipe wrote to stdout before its ready line")]
    Stdout,
    #[error("the pipe ended before its ready line")]
    Exit,
    #[error("no ready line within the deadline")]
    Deadline,
}

/// An open service stream: read the service's bytes, write the caller's; shutdown half-closes. Dropping it
/// closes stdin and leaves the end to the pipe and the node (CONTRACT "Registration": a holder that kills its
/// child leaves the end to the node).
pub struct ServiceStream {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: ChildStdout,
    tail: Arc<Mutex<Vec<u8>>>,
}

impl ServiceStream {
    /// The pipe's stderr after the ready line: at most the last 4 KiB.
    pub fn stderr_tail(&self) -> String {
        String::from_utf8_lossy(&self.tail.lock().expect("tail")).into_owned()
    }

    /// The pipe's exit, once it has ended (exit 0: every forwarded byte answered as the contract says).
    pub async fn wait(&mut self) -> std::io::Result<std::process::ExitStatus> {
        self.stdin.take();
        self.child.wait().await
    }
}

impl AsyncRead for ServiceStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.stdout).poll_read(cx, buf)
    }
}

impl AsyncWrite for ServiceStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        match self.stdin.as_mut() {
            Some(s) => Pin::new(s).poll_write(cx, data),
            None => Poll::Ready(Err(std::io::ErrorKind::BrokenPipe.into())),
        }
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.stdin.as_mut() {
            Some(s) => Pin::new(s).poll_flush(cx),
            None => Poll::Ready(Ok(())),
        }
    }
    /// Closes the child's stdin: the pipe half-closes the stream (CONTRACT "Exact dial").
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        if let Some(s) = self.stdin.as_mut() {
            std::task::ready!(Pin::new(s).poll_flush(cx))?;
        }
        self.stdin.take();
        Poll::Ready(Ok(()))
    }
}

/// Opens `service` on `target` through `binary` (this channel's goat2-pen or goat2-dev-pen) for the node in
/// `node`'s folder, checked for its channel first.
pub async fn open_service(
    node: &PenNode,
    binary: &Path,
    target: &ServiceTarget,
    service: &str,
) -> Result<ServiceStream, OpenError> {
    open_with(node, binary, target, service, READY_DEADLINE).await
}

pub(crate) async fn open_with(
    node: &PenNode,
    binary: &Path,
    target: &ServiceTarget,
    service: &str,
    deadline: Duration,
) -> Result<ServiceStream, OpenError> {
    if !valid_service_name(service) {
        return Err(OpenError::Invalid("service name"));
    }
    let id_ok = target.node_id.len() == 26
        && target
            .node_id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || (b'2'..=b'7').contains(&c));
    if !id_ok {
        return Err(OpenError::Invalid("node id"));
    }
    if decode_key32(&target.noise_pub).is_none() {
        return Err(OpenError::Invalid("noise key"));
    }
    node.check_channel()?;
    let mut child = Command::new(binary)
        .arg("pipe")
        .arg("--node")
        .arg(&target.node_id)
        .arg("--noise")
        .arg(&target.noise_pub)
        .arg("--home")
        .arg(&node.dir)
        .arg(format!("@{service}"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(OpenError::Spawn)?;
    let (stdin, mut stdout, mut stderr) = (
        child.stdin.take().expect("piped"),
        child.stdout.take().expect("piped"),
        child.stderr.take().expect("piped"),
    );
    let want = format!("pen-ready v1 {} {}\n", target.node_id, target.noise_pub);
    let ready = tokio::time::timeout(deadline, read_ready(&mut stdout, &mut stderr, &want)).await;
    let rest = match ready {
        Ok(Ok(rest)) => rest,
        Ok(Err(e)) => return Err(kill(child, e).await),
        Err(_) => return Err(kill(child, OpenError::Deadline).await),
    };
    let tail = Arc::new(Mutex::new(rest));
    let drain = tail.clone();
    tokio::spawn(async move {
        let mut chunk = [0u8; 1024];
        while let Ok(n) = stderr.read(&mut chunk).await {
            if n == 0 {
                break;
            }
            let mut t = drain.lock().expect("tail");
            t.extend_from_slice(&chunk[..n]);
            let over = t.len().saturating_sub(STDERR_TAIL);
            t.drain(..over);
        }
    });
    Ok(ServiceStream {
        child,
        stdin: Some(stdin),
        stdout,
        tail,
    })
}

/// Kills the child and waits until it has exited before the failure is reported (ready.ts:84-95).
async fn kill(mut child: Child, e: OpenError) -> OpenError {
    let _ = child.kill().await;
    e
}

/// Reads stderr up to its first LF (128-byte cap) while watching stdout; returns the stderr bytes after the
/// accepted line.
async fn read_ready(
    stdout: &mut ChildStdout,
    stderr: &mut tokio::process::ChildStderr,
    want: &str,
) -> Result<Vec<u8>, OpenError> {
    let mut head = Vec::with_capacity(READY_CAP);
    let mut chunk = [0u8; READY_CAP];
    let mut probe = [0u8; 1];
    loop {
        tokio::select! {
            biased;
            n = stdout.read(&mut probe) => {
                return Err(match n {
                    Ok(1..) => OpenError::Stdout,
                    _ => OpenError::Exit,
                });
            }
            n = stderr.read(&mut chunk[..READY_CAP - head.len()]) => {
                let n = n.map_err(|_| OpenError::Exit)?;
                if n == 0 {
                    return Err(OpenError::Exit);
                }
                head.extend_from_slice(&chunk[..n]);
            }
        }
        if let Some(lf) = head.iter().position(|&c| c == b'\n') {
            if &head[..=lf] != want.as_bytes() {
                return Err(OpenError::Line);
            }
            // A stdout byte already waiting was written before the line was accepted (ready.ts:116-120).
            if stdout_waiting(stdout).await {
                return Err(OpenError::Stdout);
            }
            return Ok(head.split_off(lf + 1));
        }
        if head.len() >= READY_CAP {
            return Err(OpenError::Line);
        }
    }
}

/// True when stdout already holds a byte or has ended, without waiting for either.
async fn stdout_waiting(stdout: &mut ChildStdout) -> bool {
    let mut probe = [0u8; 1];
    std::future::poll_fn(|cx| {
        let mut buf = ReadBuf::new(&mut probe);
        match Pin::new(&mut *stdout).poll_read(cx, &mut buf) {
            Poll::Ready(Ok(())) => Poll::Ready(true),
            Poll::Ready(Err(_)) => Poll::Ready(true),
            Poll::Pending => Poll::Ready(false),
        }
    })
    .await
}

#[cfg(all(test, unix))]
#[path = "dial_tests.rs"]
mod tests;
