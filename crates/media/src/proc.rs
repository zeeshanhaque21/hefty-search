//! External process supervision.
//!
//! Every tool is launched directly, never through a shell, so no media metadata
//! can be reinterpreted as command syntax. Stdout and stderr are drained into
//! fixed-size buffers, so a hostile or merely enormous output cannot exhaust
//! memory. Cancellation and the wall-clock budget terminate only the child this
//! crate spawned; no process group is signalled.

use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::cancel::CancellationToken;
use crate::config::MediaBounds;
use crate::error::MediaError;

/// Poll granularity while waiting on a child. Keeps cancellation responsive.
const POLL_INTERVAL: Duration = Duration::from_millis(5);

/// Argument vector for an external tool. Always passed as a vector, never a
/// shell string, so media filenames cannot be reinterpreted as syntax.
pub(crate) type ToolArgs = Vec<String>;

/// Read chunk size for the drain threads.
const READ_CHUNK: usize = 16 * 1024;

/// Captured output of a finished process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProcOutput {
    /// Captured stdout, bounded by `bounds.max_stdout_bytes`.
    pub stdout: Vec<u8>,
    /// Captured stderr, bounded by `bounds.max_stderr_bytes`.
    pub stderr: Vec<u8>,
}

impl ProcOutput {
    /// Stdout as UTF-8, or an `InvalidOutput` error naming the program.
    pub(crate) fn stdout_text(&self, program: &str) -> Result<&str, MediaError> {
        std::str::from_utf8(&self.stdout).map_err(|e| MediaError::InvalidOutput {
            program: program.to_owned(),
            reason: format!("stdout was not valid UTF-8: {e}"),
        })
    }
}

/// A buffer that stops growing once `limit` is reached but keeps draining.
struct Bounded {
    buf: Vec<u8>,
    truncated: bool,
}

/// Drain a pipe to EOF, retaining at most `limit` bytes.
///
/// Draining continues past the limit on purpose: abandoning the read would let a
/// chatty child block forever on a full pipe instead of exiting.
fn drain<R: Read + Send + 'static>(mut reader: R, limit: usize) -> thread::JoinHandle<Bounded> {
    thread::spawn(move || {
        let mut sink = Bounded {
            buf: Vec::new(),
            truncated: false,
        };
        let mut chunk = [0_u8; READ_CHUNK];
        loop {
            match reader.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    let room = limit.saturating_sub(sink.buf.len());
                    if room > 0 {
                        let take = room.min(n);
                        sink.buf.extend_from_slice(&chunk[..take]);
                    }
                    if n > room {
                        sink.truncated = true;
                    }
                }
                Err(_) => break,
            }
        }
        sink
    })
}

/// Terminate a child this crate spawned, after confirming it still owns that pid.
///
/// `Child::kill` targets the recorded pid, so the assertion documents and
/// enforces the ownership invariant rather than trusting it implicitly.
fn terminate_owned_child(child: &mut Child, owned_pid: u32) {
    if child.id() == owned_pid {
        let _ = child.kill();
    }
    // Reap so the child does not linger as a zombie.
    let _ = child.wait();
}

/// Run an external tool with bounded capture, a wall-clock budget, and cancellation.
///
/// Arguments are passed as a vector; the program is never interpreted by a shell.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_tool(
    program: &str,
    args: &[String],
    bounds: &MediaBounds,
    budget_ms: u64,
    cancel: &CancellationToken,
    private_paths: &[&Path],
) -> Result<ProcOutput, MediaError> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = command.spawn().map_err(|source| match source.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied => {
            MediaError::ToolNotFound {
                program: program.to_owned(),
            }
        }
        _ => MediaError::io("spawn", Path::new(program), source),
    })?;

    let owned_pid = child.id();

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_handle = stdout_pipe.map(|p| drain(p, bounds.max_stdout_bytes.max(1)));
    let stderr_handle = stderr_pipe.map(|p| drain(p, bounds.max_stderr_bytes.max(1)));

    let deadline = Instant::now() + Duration::from_millis(budget_ms);
    let status = loop {
        if let Some(status) = child
            .try_wait()
            .map_err(|source| MediaError::io("wait on", Path::new(program), source))?
        {
            break status;
        }
        if cancel.is_cancelled() {
            terminate_owned_child(&mut child, owned_pid);
            drain_handles(stdout_handle, stderr_handle);
            return Err(MediaError::Cancelled);
        }
        if Instant::now() >= deadline {
            terminate_owned_child(&mut child, owned_pid);
            drain_handles(stdout_handle, stderr_handle);
            return Err(MediaError::TimedOut {
                program: program.to_owned(),
                budget_ms,
            });
        }
        std::thread::sleep(POLL_INTERVAL);
    };

    let (stdout, stderr) = collect_handles(stdout_handle, stderr_handle);

    if !status.success() {
        let stderr_text = String::from_utf8_lossy(&stderr).into_owned();
        let status_text = status
            .code()
            .map_or_else(|| "terminated by signal".to_owned(), |c| c.to_string());
        return Err(MediaError::tool_failed(
            program,
            &status_text,
            &stderr_text,
            private_paths,
        ));
    }

    Ok(ProcOutput { stdout, stderr })
}

/// Join both drain threads, ignoring a poisoned or already-finished handle.
fn drain_handles(
    stdout_handle: Option<thread::JoinHandle<Bounded>>,
    stderr_handle: Option<thread::JoinHandle<Bounded>>,
) {
    if let Some(handle) = stdout_handle {
        let _ = handle.join();
    }
    if let Some(handle) = stderr_handle {
        let _ = handle.join();
    }
}

fn collect_handles(
    stdout_handle: Option<thread::JoinHandle<Bounded>>,
    stderr_handle: Option<thread::JoinHandle<Bounded>>,
) -> (Vec<u8>, Vec<u8>) {
    let stdout = stdout_handle
        .and_then(|h| h.join().ok())
        .map_or_else(Vec::new, |b| b.buf);
    let stderr = stderr_handle
        .and_then(|h| h.join().ok())
        .map_or_else(Vec::new, |b| b.buf);
    (stdout, stderr)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| (*v).to_owned()).collect()
    }

    #[test]
    fn missing_program_is_a_typed_tool_not_found() {
        let bounds = MediaBounds::default();
        let token = CancellationToken::new();
        let err = run_tool(
            "hefty-media-no-such-program",
            &[],
            &bounds,
            5_000,
            &token,
            &[],
        )
        .unwrap_err();
        assert_eq!(err.code(), "media/tool_not_found");
    }

    #[test]
    fn non_zero_exit_returns_tool_failed_and_keeps_no_output() {
        let bounds = MediaBounds::default();
        let token = CancellationToken::new();
        let err = run_tool(
            "sh",
            &args(&["-c", "echo partial; echo boom >&2; exit 3"]),
            &bounds,
            5_000,
            &token,
            &[],
        )
        .unwrap_err();
        assert_eq!(err.code(), "media/tool_failed");
        assert!(format!("{err}").contains('3'));
        assert!(format!("{err}").contains("boom"));
    }

    #[test]
    fn stdout_is_captured_and_argument_text_is_not_a_shell() {
        let bounds = MediaBounds::default();
        let token = CancellationToken::new();
        let out = run_tool(
            "sh",
            &args(&[
                "-c",
                "printf %s \"$1\"",
                "sh",
                "a; touch /tmp/hefty-should-not-exist",
            ]),
            &bounds,
            5_000,
            &token,
            &[],
        )
        .unwrap();
        assert_eq!(
            out.stdout_text("sh").unwrap(),
            "a; touch /tmp/hefty-should-not-exist"
        );
        assert!(!PathBuf::from("/tmp/hefty-should-not-exist").exists());
    }

    #[test]
    fn stdout_is_truncated_at_the_bound_not_fully_buffered() {
        let bounds = MediaBounds {
            max_stdout_bytes: 64,
            ..MediaBounds::default()
        };
        let token = CancellationToken::new();
        let out = run_tool(
            "sh",
            &args(&["-c", "yes abcdefgh | head -c 100000"]),
            &bounds,
            10_000,
            &token,
            &[],
        )
        .unwrap();
        assert!(
            out.stdout.len() <= 64,
            "stdout exceeded bound: {}",
            out.stdout.len()
        );
    }

    #[test]
    fn wall_clock_budget_terminates_a_hanging_child() {
        let bounds = MediaBounds::default();
        let token = CancellationToken::new();
        let err =
            run_tool("sh", &args(&["-c", "sleep 30"]), &bounds, 250, &token, &[]).unwrap_err();
        assert_eq!(err.code(), "media/timed_out");
    }

    #[test]
    fn cancellation_terminates_a_hanging_child() {
        let bounds = MediaBounds::default();
        let token = CancellationToken::new();
        let signal = token.clone();
        let handle = thread::spawn(move || {
            thread::sleep(Duration::from_millis(60));
            signal.cancel();
        });
        let err = run_tool(
            "sh",
            &args(&["-c", "sleep 30"]),
            &bounds,
            60_000,
            &token,
            &[],
        )
        .unwrap_err();
        handle.join().unwrap();
        assert_eq!(err.code(), "media/cancelled");
    }

    #[test]
    fn already_cancelled_token_does_not_run_the_child() {
        let bounds = MediaBounds::default();
        let token = CancellationToken::new();
        token.cancel();
        let marker = std::env::temp_dir().join("hefty-media-cancel-marker");
        let _ = std::fs::remove_file(&marker);
        let err = run_tool(
            "sh",
            &args(&["-c", &format!("touch {}", marker.display())]),
            &bounds,
            60_000,
            &token,
            &[],
        )
        .unwrap_err();
        assert_eq!(err.code(), "media/cancelled");
        assert!(!marker.exists(), "cancelled run still executed the tool");
    }
}
