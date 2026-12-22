use crate::{Error, Ui};
use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitCode, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

const GRACE: Duration = Duration::from_secs(2);

#[derive(Default)]
struct Stop {
    cancelled: AtomicBool,
    /// The steps and the cleanup also take this lock.
    running: Mutex<Option<u32>>,
    reaped: Condvar,
}

impl Stop {
    fn cancel(&self, cleanup: impl FnOnce()) {
        self.cancelled.store(true, Ordering::SeqCst);
        let mut running = self
            .running
            .lock()
            .expect("no thread panics while it holds the running tool");
        if let Some(pid) = *running {
            signal_group(pid, libc::SIGTERM);
            let (held, waited) = self
                .reaped
                .wait_timeout_while(running, GRACE, |running| running.is_some())
                .expect("no thread panics while it holds the running tool");
            running = held;
            if let (true, Some(pid)) = (waited.timed_out(), *running) {
                signal_group(pid, libc::SIGKILL);
            }
        }
        while running.is_some() {
            running = self
                .reaped
                .wait(running)
                .expect("no thread panics while it holds the running tool");
        }
        cleanup();
    }
}

/// A tool never reads the program's standard input or writes on the program's standard output because those two streams carry the plugin protocol.
pub struct Runner {
    stop: Arc<Stop>,
}

impl Runner {
    /// A cancel can stop a tool before its result returns. `cleanup` therefore reads the program's changes from the system.
    /// The runner owns the cancel of `ui`.
    pub fn new(ui: &Ui, cleanup: impl FnOnce() + Send + 'static) -> Self {
        let stop = Arc::new(Stop::default());
        let held = Arc::clone(&stop);
        ui.on_cancel(move || held.cancel(cleanup));
        Self { stop }
    }

    fn cancelled(&self) -> bool {
        self.stop.cancelled.load(Ordering::SeqCst)
    }

    pub fn run(&self, command: &mut Command) -> Result<(), Error> {
        let status = self.status(command)?;
        match status.success() {
            true => Ok(()),
            false => Err(failed(command, status)),
        }
    }

    /// `input` suits a short value because the runner writes all of it before it reads the output.
    pub fn output(&self, command: &mut Command, input: Option<&str>) -> Result<String, Error> {
        command.stdin(match input {
            Some(_) => Stdio::piped(),
            None => Stdio::null(),
        });
        let mut child = self.spawn(command.stdout(Stdio::piped()))?;
        let written = match (input, child.stdin.take()) {
            (Some(input), Some(mut stdin)) => stdin.write_all(input.as_bytes()),
            _ => Ok(()),
        };
        let mut said = Vec::new();
        let read = match child.stdout.take() {
            Some(mut stdout) => stdout.read_to_end(&mut said).map(drop),
            None => Ok(()),
        };
        let status = self.reap(child, command)?;
        written.and(read).map_err(|err| {
            Error::Failed(format!("could not talk to {}: {err}", described(command)))
        })?;
        match status.success() {
            true => String::from_utf8(said).map_err(|_| {
                Error::Failed(format!(
                    "{} wrote output that is not UTF-8",
                    described(command)
                ))
            }),
            false => Err(failed(command, status)),
        }
    }

    pub fn status(&self, command: &mut Command) -> Result<ExitStatus, Error> {
        let child = self.spawn(command.stdin(Stdio::null()).stdout(std::io::stderr()))?;
        self.reap(child, command)
    }

    /// A change to the host that runs no tool goes in a step so that it never overlaps the cleanup.
    /// `change` must not run a tool or ask the user a question because the cleanup waits for the step.
    pub fn step<T>(&self, change: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
        let _running = self
            .stop
            .running
            .lock()
            .expect("no thread panics while it holds the running tool");
        if self.cancelled() {
            return Err(Error::Cancelled);
        }
        change()
    }

    /// The cleanup runs its tools here because the runner refuses every tool after a cancel.
    pub fn undo(command: &mut Command) -> Result<(), Error> {
        let status = command
            .stdin(Stdio::null())
            .stdout(std::io::stderr())
            .status()
            .map_err(|err| Error::Failed(format!("{} did not start: {err}", described(command))))?;
        match status.success() {
            true => Ok(()),
            false => Err(failed(command, status)),
        }
    }

    /// After a cancel the main thread parks and the cleanup ends the program.
    pub fn exit_code(&self, result: Result<(), Error>, program: &str) -> ExitCode {
        match result {
            Ok(()) => ExitCode::SUCCESS,
            Err(Error::Cancelled) => self.stopped(),
            Err(_) if self.cancelled() => self.stopped(),
            Err(err) => {
                eprintln!("{program}: {err}");
                ExitCode::FAILURE
            }
        }
    }

    /// A return from `main` would end the program while the cleanup runs.
    fn stopped(&self) -> ! {
        loop {
            std::thread::park();
        }
    }

    fn spawn(&self, command: &mut Command) -> Result<Child, Error> {
        let mut running = self
            .stop
            .running
            .lock()
            .expect("no thread panics while it holds the running tool");
        if self.cancelled() {
            return Err(Error::Cancelled);
        }
        let child = command
            .process_group(0)
            .spawn()
            .map_err(|err| Error::Failed(format!("{} did not start: {err}", described(command))))?;
        *running = Some(child.id());
        Ok(child)
    }

    fn reap(&self, mut child: Child, command: &Command) -> Result<ExitStatus, Error> {
        let exited = wait_unreaped(child.id());
        // The tool leaves `running` while it is still unreaped.
        *self
            .stop
            .running
            .lock()
            .expect("no thread panics while it holds the running tool") = None;
        self.stop.reaped.notify_all();
        let status = exited.and_then(|()| child.wait());
        if self.cancelled() {
            return Err(Error::Cancelled);
        }
        status.map_err(|err| {
            Error::Failed(format!("could not wait for {}: {err}", described(command)))
        })
    }
}

fn wait_unreaped(pid: u32) -> std::io::Result<()> {
    let pid = libc::id_t::from(pid);
    loop {
        // SAFETY: siginfo_t holds only integers, pointers and unions of them. All-zero bytes are a valid siginfo_t.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        // SAFETY: `info` is a valid siginfo_t that lives across the call. waitid writes only into `info`.
        let waited =
            unsafe { libc::waitid(libc::P_PID, pid, &mut info, libc::WEXITED | libc::WNOWAIT) };
        if waited == 0 {
            return Ok(());
        }
        let err = std::io::Error::last_os_error();
        if err.kind() != std::io::ErrorKind::Interrupted {
            return Err(err);
        }
    }
}

/// The calling command holds the running-tool lock while the tool is unreaped. The kernel can reuse the ID of a reaped process.
fn signal_group(pid: u32, signal: libc::c_int) {
    let pid = libc::pid_t::try_from(pid).expect("Linux process IDs fit in pid_t");
    // SAFETY: kill takes two integers and reads no memory of this program.
    let sent = unsafe { libc::kill(-pid, signal) };
    if sent != 0 {
        eprintln!(
            "the plugin could not stop process group {pid}: {}",
            std::io::Error::last_os_error()
        );
    }
}

fn described(command: &Command) -> String {
    std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|part| part.to_string_lossy())
        .collect::<Vec<_>>()
        .join(" ")
}

fn failed(command: &Command, status: ExitStatus) -> Error {
    Error::Failed(format!("{} failed with {status}", described(command)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn detached() -> Runner {
        Runner {
            stop: Arc::default(),
        }
    }

    #[test]
    fn a_cancel_stops_the_running_tool_and_runs_the_cleanup() {
        let runner = detached();
        let stop = Arc::clone(&runner.stop);
        let cancel = std::thread::spawn(move || {
            // The cancel waits until the sleep tool has started. An earlier cancel finds no tool to stop.
            std::thread::sleep(Duration::from_millis(200));
            let cleaned = AtomicBool::new(false);
            stop.cancel(|| cleaned.store(true, Ordering::SeqCst));
            cleaned.load(Ordering::SeqCst)
        });
        let started = Instant::now();
        let ran = runner.run(Command::new("sleep").arg("30"));
        assert_eq!(ran, Err(Error::Cancelled));
        assert!(started.elapsed() < Duration::from_secs(10));
        assert!(cancel.join().expect("the cancel thread does not panic"));
    }

    #[test]
    fn a_tool_that_ignores_the_cancel_is_killed_in_time_for_the_cleanup() {
        let runner = detached();
        let stop = Arc::clone(&runner.stop);
        let cancel = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            let cancelled = Instant::now();
            stop.cancel(|| {});
            cancelled.elapsed()
        });
        let ran = runner.run(Command::new("sh").args(["-c", "trap '' TERM; sleep 30"]));
        assert_eq!(ran, Err(Error::Cancelled));
        let took = cancel.join().expect("the cancel thread does not panic");
        assert!(took >= GRACE && took < crate::client::CLEANUP, "{took:?}");
    }

    #[test]
    fn a_cancel_also_stops_a_process_that_the_tool_started() {
        let dir = std::env::temp_dir().join(format!("buildc-plugin-group-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("the test creates its own folder");
        let said = dir.join("pid");
        let runner = detached();
        let stop = Arc::clone(&runner.stop);
        let cancel = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            stop.cancel(|| {});
        });
        let script = format!("sleep 30 & echo $! > {}; wait", said.display());
        let ran = runner.run(Command::new("sh").args(["-c", &script]));
        cancel.join().expect("the cancel thread does not panic");
        assert_eq!(ran, Err(Error::Cancelled));
        let pid: libc::pid_t = std::fs::read_to_string(&said)
            .expect("the tool wrote the pid of its sleep")
            .trim()
            .parse()
            .expect("the pid is a number");
        std::fs::remove_dir_all(&dir).expect("the test removes its own folder");
        let since = Instant::now();
        // SAFETY: kill takes two integers and reads no memory of this program.
        while unsafe { libc::kill(pid, 0) } == 0 && since.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(20));
        }
        // SAFETY: kill takes two integers and reads no memory of this program.
        assert_ne!(unsafe { libc::kill(pid, 0) }, 0, "sleep {pid} still runs");
    }

    #[test]
    fn a_cancel_between_tools_runs_the_cleanup_at_once() {
        let runner = detached();
        let cleaned = AtomicBool::new(false);
        runner.stop.cancel(|| cleaned.store(true, Ordering::SeqCst));
        assert!(cleaned.load(Ordering::SeqCst));
    }

    #[test]
    fn the_cleanup_waits_for_a_running_step() {
        let runner = detached();
        let stop = Arc::clone(&runner.stop);
        let stepped = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&stepped);
        let cancel = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            stop.cancel(move || assert!(seen.load(Ordering::SeqCst)));
        });
        let ran = runner.step(|| {
            std::thread::sleep(Duration::from_millis(300));
            stepped.store(true, Ordering::SeqCst);
            Ok(())
        });
        assert_eq!(ran, Ok(()));
        cancel.join().expect("the cleanup ran after the step ended");
    }

    #[test]
    fn no_step_starts_after_a_cancel() {
        let runner = detached();
        runner.stop.cancelled.store(true, Ordering::SeqCst);
        assert_eq!(runner.step(|| Ok(())), Err(Error::Cancelled));
    }

    #[test]
    fn the_input_reaches_the_tool_on_its_standard_input() {
        let read = detached().output(&mut Command::new("cat"), Some("hunter2"));
        assert_eq!(read, Ok("hunter2".to_string()));
    }

    #[test]
    fn a_failed_tool_is_named_with_its_arguments_in_the_error() {
        let ran = detached().run(Command::new("false").arg("--flag"));
        assert!(matches!(ran, Err(Error::Failed(said)) if said.starts_with("false --flag failed")));
    }

    #[test]
    fn no_tool_starts_after_a_cancel() {
        let runner = detached();
        runner.stop.cancelled.store(true, Ordering::SeqCst);
        assert_eq!(runner.run(&mut Command::new("true")), Err(Error::Cancelled));
    }
}
