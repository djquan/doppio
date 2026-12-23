//! Reads other people's markup in a process of its own, which is stopped when it takes too much.
//!
//! What it costs to parse HTML cannot be told from the HTML: a few kilobytes can ask for
//! gigabytes or hours, in more ways than a check beforehand can know. A thread cannot be
//! stopped, a process can.

use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;

/// The argument that makes this program parse one document and exit.
pub const COMMAND: &str = "parse";

/// What one process may take before it is stopped.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub time: Duration,
    pub memory_kb: u64,
}

/// Large real pages take well under a second.
pub const MARKUP: Limits = Limits {
    time: Duration::from_secs(10),
    memory_kb: 384 * 1024,
};

/// A whole PDF or book.
pub const WHOLE_FILE: Limits = Limits {
    time: Duration::from_secs(60),
    memory_kb: 640 * 1024,
};

/// One picture out of a PDF or a book.
pub const PICTURE: Limits = Limits {
    time: Duration::from_secs(20),
    memory_kb: 384 * 1024,
};

const ANSWER_BYTES: u64 = 128 * 1024 * 1024;
const LOOK_EVERY: Duration = Duration::from_millis(20);

#[derive(Debug, Clone)]
pub struct Parser {
    program: PathBuf,
}

impl Parser {
    /// `program` is a `doppio` binary.
    pub fn new(program: PathBuf) -> Self {
        Self { program }
    }

    pub fn this_program() -> Self {
        Self::new(std::env::current_exe().unwrap_or_else(|_| PathBuf::from("/proc/self/exe")))
    }

    /// The answer to `job` about `input`, or `None` if the parser crashed or was stopped.
    /// Dropping the future stops it too.
    pub async fn run<J: Serialize, A: DeserializeOwned>(
        &self,
        job: &J,
        input: &[u8],
        limits: Limits,
    ) -> Option<A> {
        serde_json::from_slice(&self.run_bytes(job, input, limits).await?)
            .inspect_err(|err| tracing::error!(%err, "the parser gave a strange answer"))
            .ok()
    }

    pub async fn run_bytes<J: Serialize>(
        &self,
        job: &J,
        input: &[u8],
        limits: Limits,
    ) -> Option<Vec<u8>> {
        let mut header = serde_json::to_vec(job).ok()?;
        header.push(b'\n');
        let mut child = Command::new(&self.program)
            .arg(COMMAND)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .inspect_err(|err| tracing::error!(%err, "the parser could not start"))
            .ok()?;
        let pid = child.id()?;
        let (mut stdin, stdout) = (child.stdin.take()?, child.stdout.take()?);
        let send = async move {
            stdin.write_all(&header).await?;
            stdin.write_all(input).await
        };
        let receive = async move {
            let mut answer = Vec::new();
            stdout.take(ANSWER_BYTES).read_to_end(&mut answer).await?;
            io::Result::Ok(answer)
        };
        let work = async {
            let (sent, answer) = tokio::join!(send, receive);
            let status = child.wait().await.ok()?;
            (sent.is_ok() && status.success())
                .then_some(answer.ok())
                .flatten()
        };
        let answer = tokio::select! {
            answer = work => answer,
            () = tokio::time::sleep(limits.time) => None,
            () = outgrown(pid, limits.memory_kb) => None,
        };
        if answer.is_none() {
            tracing::warn!(bytes = input.len(), "a document could not be parsed");
        }
        answer
    }
}

/// Ends when the process holds more memory than it may.
async fn outgrown(pid: u32, memory_kb: u64) {
    let status = format!("/proc/{pid}/status");
    loop {
        tokio::time::sleep(LOOK_EVERY).await;
        let resident = tokio::fs::read_to_string(&status)
            .await
            .ok()
            .and_then(|text| resident_kb(&text));
        match resident {
            Some(kb) if kb > memory_kb => return,
            Some(_) => {}
            // It has ended, or this system does not say.
            None => std::future::pending().await,
        }
    }
}

fn resident_kb(status: &str) -> Option<u64> {
    let line = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))?;
    line.split_whitespace().next()?.parse().ok()
}

/// The other end of `Parser::run`: reads one job and its input from stdin, and writes what
/// `work` makes of them to stdout.
pub fn answer_one<J: DeserializeOwned>(
    work: impl FnOnce(J, &[u8]) -> io::Result<Vec<u8>>,
) -> io::Result<()> {
    // If the machine runs out of memory first, this is what should go, not the server.
    let _ = std::fs::write("/proc/self/oom_score_adj", "1000");
    // Nobody is left to stop this process if the server was killed.
    std::thread::spawn(|| {
        std::thread::sleep(WHOLE_FILE.time * 2);
        std::process::exit(1);
    });
    let mut given = Vec::new();
    io::stdin().read_to_end(&mut given)?;
    let end = given
        .iter()
        .position(|byte| *byte == b'\n')
        .ok_or(io::ErrorKind::UnexpectedEof)?;
    let job = serde_json::from_slice(&given[..end])?;
    let answer = work(job, &given[end + 1..])?;
    io::stdout().write_all(&answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resident_memory_is_read_from_the_status_of_a_process() {
        assert_eq!(
            resident_kb("VmHWM:\t  900 kB\nVmRSS:\t  812 kB\n"),
            Some(812)
        );
        assert_eq!(resident_kb("State:\tZ (zombie)\n"), None);
    }
}
