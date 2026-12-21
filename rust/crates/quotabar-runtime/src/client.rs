//! Thread-driven `codex app-server --stdio` client with process-tree lifecycle
//! management and bounded exponential backoff restart.
//!
//! Uses only `std::thread` and `std::sync::mpsc` — zero async runtime dependencies.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{ChildStdin, ChildStdout};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use quotabar_model::TimeZoneOffset;

use crate::error::RuntimeError;
use crate::process_tree::ManagedProcess;
use crate::protocol::{AppServerProtocol, LineBuffer, ProtocolOutput, RuntimeEvent};

/// Default bounded restart backoff schedule in milliseconds (`500ms`, `2s`, `5s`).
pub const DEFAULT_RESTART_DELAYS_MS: &[u64] = &[500, 2_000, 5_000];

/// Configuration for spawning and supervising an isolated `codex app-server` subprocess.
#[derive(Debug, Clone)]
pub struct AppServerConfig {
    /// Path to the bundled official `codex` executable.
    pub executable: PathBuf,
    /// Arguments passed to the executable (defaults to `["app-server", "--stdio"]`).
    pub arguments: Vec<String>,
    /// Environment variable overrides (such as isolated `CODEX_HOME`).
    pub environment_overrides: BTreeMap<String, String>,
    /// Optional working directory for the child process.
    pub working_directory: Option<PathBuf>,
    /// Bounded restart delay schedule in milliseconds.
    pub restart_delays_ms: Vec<u64>,
    /// Graceful wait duration in milliseconds after closing stdin before signaling the child tree.
    pub shutdown_grace_ms: u64,
    /// Local timezone offset used for daily token-usage bucket normalization.
    pub timezone_offset: TimeZoneOffset,
}

impl AppServerConfig {
    /// Creates a default configuration targeting `executable` with `["app-server", "--stdio"]`.
    #[must_use]
    pub fn new(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
            arguments: vec!["app-server".to_owned(), "--stdio".to_owned()],
            environment_overrides: BTreeMap::new(),
            working_directory: None,
            restart_delays_ms: DEFAULT_RESTART_DELAYS_MS.to_vec(),
            shutdown_grace_ms: 1_500,
            timezone_offset: TimeZoneOffset::UTC,
        }
    }
}

/// Callback invoked whenever the runtime emits a [`RuntimeEvent`].
pub type EventCallback = Arc<dyn Fn(RuntimeEvent) + Send + Sync>;

enum ActorMessage {
    Start {
        reply: mpsc::Sender<Result<(), RuntimeError>>,
    },
    Refresh {
        reply: mpsc::Sender<Result<(), RuntimeError>>,
    },
    ReadAccount {
        reply: mpsc::Sender<Result<(), RuntimeError>>,
    },
    Login {
        reply: mpsc::Sender<Result<(), RuntimeError>>,
    },
    CancelLogin {
        reply: mpsc::Sender<Result<(), RuntimeError>>,
    },
    Logout {
        reply: mpsc::Sender<Result<(), RuntimeError>>,
    },
    SetTimezoneOffset(TimeZoneOffset),
    ExpireRequests {
        cutoff_ms: i64,
        reply: mpsc::Sender<()>,
    },
    Stop {
        reply: mpsc::Sender<()>,
    },
    IncomingLine {
        generation: u64,
        line: String,
    },
    TransportFinished {
        generation: u64,
    },
    PerformRestart {
        expected_generation: u64,
    },
}

struct ActiveSession {
    process: ManagedProcess,
    stdin: Option<ChildStdin>,
    stdout_thread: Option<JoinHandle<()>>,
    stderr_thread: Option<JoinHandle<()>>,
}

impl ActiveSession {
    fn write_line(&mut self, line: &str) -> Result<(), RuntimeError> {
        if line.contains('\n') || line.contains('\r') {
            return Err(RuntimeError::InvalidLine);
        }
        let Some(stdin) = self.stdin.as_mut() else {
            return Err(RuntimeError::TransportUnavailable);
        };
        stdin.write_all(line.as_bytes())?;
        stdin.write_all(b"\n")?;
        stdin.flush()?;
        Ok(())
    }

    fn shutdown(mut self, grace: Duration) {
        // Close stdin first to signal graceful EOF to `codex app-server --stdio`.
        drop(self.stdin.take());
        self.process.terminate_tree(grace);
        if let Some(handle) = self.stdout_thread.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.stderr_thread.take() {
            let _ = handle.join();
        }
    }
}

/// Thread-safe handle to a supervised `codex app-server --stdio` subprocess.
pub struct AppServerClient {
    tx: mpsc::Sender<ActorMessage>,
    restart_attempts: Arc<AtomicU32>,
    running: Arc<AtomicBool>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl AppServerClient {
    /// Creates a new client with `config` and an optional push callback for [`RuntimeEvent`]s.
    ///
    /// Also returns an [`mpsc::Receiver<RuntimeEvent>`] that receives every emitted event in order.
    #[must_use]
    pub fn new(
        config: AppServerConfig,
        callback: Option<EventCallback>,
    ) -> (Self, mpsc::Receiver<RuntimeEvent>) {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let restart_attempts = Arc::new(AtomicU32::new(0));
        let running = Arc::new(AtomicBool::new(false));

        let actor_tx = cmd_tx.clone();
        let actor_restarts = Arc::clone(&restart_attempts);
        let actor_running = Arc::clone(&running);

        let handle = thread::Builder::new()
            .name("quotabar-runtime-actor".to_owned())
            .spawn(move || {
                let mut actor = RuntimeActor {
                    config,
                    protocol: AppServerProtocol::new(TimeZoneOffset::UTC),
                    session: None,
                    generation: 0,
                    restart_index: 0,
                    stopping: false,
                    self_tx: actor_tx,
                    event_tx,
                    callback,
                    restart_attempts: actor_restarts,
                    running: actor_running,
                };
                actor
                    .protocol
                    .set_timezone_offset(actor.config.timezone_offset);
                actor.run(&cmd_rx);
            });

        let worker = handle.ok();
        (
            Self {
                tx: cmd_tx,
                restart_attempts,
                running,
                worker: Mutex::new(worker),
            },
            event_rx,
        )
    }

    /// Starts the supervised child process and initiates the `initialize` handshake.
    ///
    /// # Errors
    /// Returns [`RuntimeError`] if spawning fails or the actor thread has already stopped.
    pub fn start(&self) -> Result<(), RuntimeError> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(ActorMessage::Start { reply: reply_tx })
            .map_err(|_| RuntimeError::TransportUnavailable)?;
        reply_rx
            .recv()
            .map_err(|_| RuntimeError::TransportUnavailable)?
    }

    /// Requests a coalesced refresh of rate limits and daily token usage.
    ///
    /// # Errors
    /// Returns [`RuntimeError`] if not initialized, suppressed, or transport write fails.
    pub fn refresh(&self) -> Result<(), RuntimeError> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(ActorMessage::Refresh { reply: reply_tx })
            .map_err(|_| RuntimeError::TransportUnavailable)?;
        reply_rx
            .recv()
            .map_err(|_| RuntimeError::TransportUnavailable)?
    }

    /// Requests account identity (`account/read`), deferring until initialization completes if needed.
    ///
    /// # Errors
    /// Returns [`RuntimeError`] if the runtime is not started or transport write fails.
    pub fn read_account(&self) -> Result<(), RuntimeError> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(ActorMessage::ReadAccount { reply: reply_tx })
            .map_err(|_| RuntimeError::TransportUnavailable)?;
        reply_rx
            .recv()
            .map_err(|_| RuntimeError::TransportUnavailable)?
    }

    /// Initiates official browser sign-in (`account/login/start`).
    ///
    /// # Errors
    /// Returns [`RuntimeError`] if not initialized or transport write fails.
    pub fn login(&self) -> Result<(), RuntimeError> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(ActorMessage::Login { reply: reply_tx })
            .map_err(|_| RuntimeError::TransportUnavailable)?;
        reply_rx
            .recv()
            .map_err(|_| RuntimeError::TransportUnavailable)?
    }

    /// Cancels an active login flow if one is pending.
    ///
    /// # Errors
    /// Returns [`RuntimeError`] if transport write fails.
    pub fn cancel_login(&self) -> Result<(), RuntimeError> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(ActorMessage::CancelLogin { reply: reply_tx })
            .map_err(|_| RuntimeError::TransportUnavailable)?;
        reply_rx
            .recv()
            .map_err(|_| RuntimeError::TransportUnavailable)?
    }

    /// Logs out the isolated account (`account/logout`).
    ///
    /// # Errors
    /// Returns [`RuntimeError`] if transport write fails.
    pub fn logout(&self) -> Result<(), RuntimeError> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(ActorMessage::Logout { reply: reply_tx })
            .map_err(|_| RuntimeError::TransportUnavailable)?;
        reply_rx
            .recv()
            .map_err(|_| RuntimeError::TransportUnavailable)?
    }

    /// Updates the timezone offset applied to subsequent protocol messages.
    pub fn set_timezone_offset(&self, offset: TimeZoneOffset) {
        let _ = self.tx.send(ActorMessage::SetTimezoneOffset(offset));
    }

    /// Expires pending requests sent strictly before `cutoff_ms` (Unix epoch milliseconds).
    pub fn expire_requests_before(&self, cutoff_ms: i64) {
        let (reply_tx, reply_rx) = mpsc::channel();
        if self
            .tx
            .send(ActorMessage::ExpireRequests {
                cutoff_ms,
                reply: reply_tx,
            })
            .is_ok()
        {
            let _ = reply_rx.recv();
        }
    }

    /// Stops the child process tree cleanly and joins the supervisor thread.
    pub fn stop(&self) {
        let (reply_tx, reply_rx) = mpsc::channel();
        if self.tx.send(ActorMessage::Stop { reply: reply_tx }).is_ok() {
            let _ = reply_rx.recv();
        }
        if let Ok(mut guard) = self.worker.lock()
            && let Some(handle) = guard.take()
        {
            let _ = handle.join();
        }
    }

    /// Returns the number of automatic restart attempts scheduled since `start()`.
    #[must_use]
    pub fn restart_attempt_count(&self) -> u32 {
        self.restart_attempts.load(Ordering::Acquire)
    }

    /// Returns whether an active child process session is currently attached.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Acquire)
    }
}

impl Drop for AppServerClient {
    fn drop(&mut self) {
        self.stop();
    }
}

struct RuntimeActor {
    config: AppServerConfig,
    protocol: AppServerProtocol,
    session: Option<ActiveSession>,
    generation: u64,
    restart_index: usize,
    stopping: bool,
    self_tx: mpsc::Sender<ActorMessage>,
    event_tx: mpsc::Sender<RuntimeEvent>,
    callback: Option<EventCallback>,
    restart_attempts: Arc<AtomicU32>,
    running: Arc<AtomicBool>,
}

impl RuntimeActor {
    fn run(&mut self, rx: &mpsc::Receiver<ActorMessage>) {
        while let Ok(msg) = rx.recv() {
            match msg {
                ActorMessage::Start { reply } => {
                    let result = if self.session.is_some() {
                        Ok(())
                    } else {
                        self.stopping = false;
                        self.restart_index = 0;
                        self.restart_attempts.store(0, Ordering::Release);
                        self.start_session()
                    };
                    let _ = reply.send(result);
                }
                ActorMessage::Refresh { reply } => {
                    let result = self
                        .protocol
                        .refresh(now_unix_millis())
                        .and_then(|out| self.apply_output(out));
                    let _ = reply.send(result);
                }
                ActorMessage::ReadAccount { reply } => {
                    let active = self.session.is_some();
                    let result = self
                        .protocol
                        .read_account(now_unix_millis(), active)
                        .and_then(|out| self.apply_output(out));
                    let _ = reply.send(result);
                }
                ActorMessage::Login { reply } => {
                    let result = self
                        .protocol
                        .login(now_unix_millis())
                        .and_then(|out| self.apply_output(out));
                    let _ = reply.send(result);
                }
                ActorMessage::CancelLogin { reply } => {
                    let out = self.protocol.cancel_login(now_unix_millis());
                    let result = self.apply_output(out);
                    let _ = reply.send(result);
                }
                ActorMessage::Logout { reply } => {
                    let out = self.protocol.logout(now_unix_millis());
                    let result = self.apply_output(out);
                    let _ = reply.send(result);
                }
                ActorMessage::SetTimezoneOffset(offset) => {
                    self.protocol.set_timezone_offset(offset);
                }
                ActorMessage::ExpireRequests { cutoff_ms, reply } => {
                    let out = self.protocol.expire_requests(cutoff_ms);
                    let _ = self.apply_output(out);
                    let _ = reply.send(());
                }
                ActorMessage::Stop { reply } => {
                    self.stopping = true;
                    self.generation = self.generation.saturating_add(1);
                    self.protocol.reset_on_stop();
                    self.shutdown_active_session();
                    let _ = reply.send(());
                    break;
                }
                ActorMessage::IncomingLine { generation, line } => {
                    if generation != self.generation || self.stopping {
                        continue;
                    }
                    self.handle_incoming_line(&line);
                }
                ActorMessage::TransportFinished { generation } => {
                    if generation != self.generation || self.stopping {
                        continue;
                    }
                    self.shutdown_active_session();
                    let out = self.protocol.on_transport_exit();
                    for event in out.events {
                        self.emit(event);
                    }
                    self.schedule_restart();
                }
                ActorMessage::PerformRestart {
                    expected_generation,
                } => {
                    if self.stopping
                        || self.session.is_some()
                        || self.generation != expected_generation
                    {
                        continue;
                    }
                    if self.start_session().is_err() {
                        self.schedule_restart();
                    }
                }
            }
        }
        self.shutdown_active_session();
    }

    fn handle_incoming_line(&mut self, line: &str) {
        let was_initialized = self.protocol.is_initialized();
        let out = self.protocol.handle_line(line, now_unix_millis());
        if !was_initialized && self.protocol.is_initialized() {
            self.restart_index = 0;
            self.restart_attempts.store(0, Ordering::Release);
        }
        let _ = self.apply_output(out);
    }

    fn start_session(&mut self) -> Result<(), RuntimeError> {
        let (process, pipes) = ManagedProcess::spawn(
            &self.config.executable,
            &self.config.arguments,
            &self.config.environment_overrides,
            self.config.working_directory.as_deref(),
        )?;

        self.generation = self.generation.saturating_add(1);
        let session_generation = self.generation;

        let stdout_tx = self.self_tx.clone();
        let stdout_thread = thread::Builder::new()
            .name("quotabar-runtime-stdout".to_owned())
            .spawn(move || read_stdout_loop(pipes.stdout, session_generation, &stdout_tx))
            .ok();

        let stderr_thread = thread::Builder::new()
            .name("quotabar-runtime-stderr".to_owned())
            .spawn(move || {
                let mut stderr = pipes.stderr;
                let mut sink = [0_u8; 4096];
                while let Ok(n) = stderr.read(&mut sink) {
                    if n == 0 {
                        break;
                    }
                }
            })
            .ok();

        self.session = Some(ActiveSession {
            process,
            stdin: Some(pipes.stdin),
            stdout_thread,
            stderr_thread,
        });
        self.running.store(true, Ordering::Release);

        let out = self.protocol.begin_session(now_unix_millis());
        self.apply_output(out)
    }

    fn apply_output(&mut self, output: ProtocolOutput) -> Result<(), RuntimeError> {
        for event in output.events {
            self.emit(event);
        }
        if output.should_restart {
            self.restart_after_failure();
            return Ok(());
        }
        for line in output.outgoing_lines {
            let write_result = match self.session.as_mut() {
                Some(session) => session.write_line(&line),
                None => Err(RuntimeError::TransportUnavailable),
            };
            if let Err(err) = write_result {
                self.restart_after_failure();
                return Err(err);
            }
        }
        Ok(())
    }

    fn restart_after_failure(&mut self) {
        self.generation = self.generation.saturating_add(1);
        self.protocol.reset_on_stop();
        self.shutdown_active_session();
        self.schedule_restart();
    }

    fn schedule_restart(&mut self) {
        if self.stopping || self.restart_index >= self.config.restart_delays_ms.len() {
            return;
        }
        let delay_ms = self.config.restart_delays_ms[self.restart_index];
        self.restart_index += 1;
        self.restart_attempts.fetch_add(1, Ordering::AcqRel);
        let expected_generation = self.generation;
        let tx = self.self_tx.clone();
        let _ = thread::Builder::new()
            .name("quotabar-runtime-backoff".to_owned())
            .spawn(move || {
                if delay_ms > 0 {
                    thread::sleep(Duration::from_millis(delay_ms));
                }
                let _ = tx.send(ActorMessage::PerformRestart {
                    expected_generation,
                });
            });
    }

    fn shutdown_active_session(&mut self) {
        self.running.store(false, Ordering::Release);
        if let Some(session) = self.session.take() {
            let grace = Duration::from_millis(self.config.shutdown_grace_ms);
            session.shutdown(grace);
        }
    }

    fn emit(&self, event: RuntimeEvent) {
        if let Some(cb) = self.callback.as_ref() {
            cb(event.clone());
        }
        let _ = self.event_tx.send(event);
    }
}

fn read_stdout_loop(mut stdout: ChildStdout, generation: u64, tx: &mpsc::Sender<ActorMessage>) {
    let mut buffer = LineBuffer::new();
    let mut chunk = [0; 8192];
    loop {
        let bytes_read = match stdout.read(&mut chunk) {
            Ok(0) => break,
            Ok(bytes_read) => bytes_read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        let Ok(lines) = buffer.append(&chunk[..bytes_read]) else {
            break;
        };
        for line in lines {
            if tx
                .send(ActorMessage::IncomingLine { generation, line })
                .is_err()
            {
                return;
            }
        }
    }
    let _ = tx.send(ActorMessage::TransportFinished { generation });
}

fn now_unix_millis() -> i64 {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}
