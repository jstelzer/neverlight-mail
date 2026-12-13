//! Finding the helper for this OS and running it.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

use crate::connection::{Connection, Events, Requests};
use crate::error::HelperError;
use crate::protocol::{FromHelper, ModeName, ToHelper};

/// The helper's program name on every OS; each OS's is built on its own
/// engine (WPE WebKit on Linux, WKWebView on macOS).
pub const HELPER: &str = "nl-html-view";

/// Where to look, in order: beside the running program, then where this
/// OS installs it, then `PATH`.
pub fn search_path() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        dirs.push(dir);
    }
    dirs.extend(os_dirs());
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    dirs
}

/// The macOS app carries the helper (#36).
#[cfg(target_os = "macos")]
fn os_dirs() -> Vec<PathBuf> {
    const IN_APP: &str = "NeverlightMail.app/Contents/Helpers";
    let mut dirs = vec![Path::new("/Applications").join(IN_APP)];
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(Path::new(&home).join("Applications").join(IN_APP));
    }
    dirs
}

/// Linux: installed beside the client, or on `PATH`.
#[cfg(not(target_os = "macos"))]
fn os_dirs() -> Vec<PathBuf> {
    Vec::new()
}

/// The helper, if one is installed where this OS looks.
pub fn locate() -> Option<PathBuf> {
    locate_in(&search_path())
}

/// The first executable [`HELPER`] in `dirs`.
pub fn locate_in(dirs: &[PathBuf]) -> Option<PathBuf> {
    dirs.iter()
        .map(|dir| dir.join(HELPER))
        .find(|path| is_executable(path))
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// A running helper. Dropping it kills the process.
#[derive(Debug)]
pub struct Helper {
    child: Child,
    connection: Connection<BufReader<ChildStdout>, ChildStdin>,
}

impl Helper {
    /// Start `program` and wait for its hello. Its stderr goes to the log,
    /// never to the terminal a TUI is drawing on.
    pub async fn start(program: &Path) -> Result<Helper, HelperError> {
        let mut child = Command::new(program)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(HelperError::Io(std::io::Error::other(
                "the helper's pipes weren't opened",
            )));
        };
        if let Some(stderr) = child.stderr.take() {
            tokio::spawn(async move {
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    log::warn!("{HELPER}: {line}");
                }
            });
        }
        let connection = Connection::open(BufReader::new(stdout), stdin).await?;
        Ok(Helper { child, connection })
    }

    pub fn modes(&self) -> &[ModeName] {
        self.connection.modes()
    }

    pub fn offers(&self, mode: ModeName) -> bool {
        self.connection.offers(mode)
    }

    pub async fn send(&mut self, message: &ToHelper) -> Result<(), HelperError> {
        self.connection.send(message).await
    }

    /// The next event; `None` once the helper has exited.
    pub async fn recv(&mut self) -> Result<Option<FromHelper>, HelperError> {
        self.connection.recv().await
    }

    /// Ask it to close and wait for it to exit.
    pub async fn close(mut self) -> Result<(), HelperError> {
        self.connection.send(&ToHelper::Close).await?;
        self.child.wait().await?;
        Ok(())
    }

    /// The two halves, to send from one task and read in another (see
    /// [`Events`]). The process lives as long as the sending half.
    pub fn split(self) -> (HelperRequests, Events<BufReader<ChildStdout>>) {
        let (requests, events) = self.connection.split();
        (
            HelperRequests {
                child: self.child,
                requests,
            },
            events,
        )
    }
}

/// A running helper's sending half. Dropping it kills the process, which
/// ends its [`Events`].
#[derive(Debug)]
pub struct HelperRequests {
    child: Child,
    requests: Requests<ChildStdin>,
}

impl HelperRequests {
    pub fn offers(&self, mode: ModeName) -> bool {
        self.requests.offers(mode)
    }

    pub async fn send(&mut self, message: &ToHelper) -> Result<(), HelperError> {
        self.requests.send(message).await
    }

    /// Ask it to close and wait for it to exit.
    pub async fn close(mut self) -> Result<(), HelperError> {
        self.requests.send(&ToHelper::Close).await?;
        self.child.wait().await?;
        Ok(())
    }
}
