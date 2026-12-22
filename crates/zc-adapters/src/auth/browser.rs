//! Port of `apps/zcode-cli/packages/adapters/src/auth/browser.ts` (90 lines): opens a URL in
//! the user's browser (`open` on darwin, `cmd.exe /c start "" <url>` on win32, `xdg-open`
//! elsewhere).
//!
//! Differences:
//! - The spawn is the seam [`BrowserSpawner`] (the original's `spawnProcess` option); tests and
//!   probes inject a fake, only the program uses [`SystemBrowserSpawner`]. The fake answers
//!   what the child did within the settle window ([`SpawnSettle`]); the original races the
//!   child's `spawn` and `error` events against a 1 s timer.
//! - [`SystemBrowserSpawner`] uses `std::process::Command::spawn`, which reports a failed exec
//!   synchronously (an exec failure is the `error` event); the child runs in its own process
//!   group with null stdio (`detached: true, stdio: "ignore"`) and is never waited for. Its
//!   reason text is the Rust `io::Error` text, not Node's (read, not probed).
//!
//! Probe: lanes/t22/auth_probe.ts (browser rows: 7 of 7 equal in the tests below).

/// What a spawned child did within the settle window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpawnSettle {
    /// The `spawn` event.
    Spawned,
    /// The `error` event with its message.
    Error(String),
    /// Neither (the timer settles as opened).
    Silent,
}

/// The seam of `spawnProcess`: `Err` is a synchronous throw.
pub trait BrowserSpawner: Send + Sync {
    fn spawn(&self, executable: &str, args: &[String]) -> Result<SpawnSettle, String>;
}

/// `BrowserOpenResult`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserOpenResult {
    pub command: String,
    pub opened: bool,
    pub reason: Option<String>,
}

/// The real spawner (only the program uses it).
pub struct SystemBrowserSpawner;

impl BrowserSpawner for SystemBrowserSpawner {
    fn spawn(&self, executable: &str, args: &[String]) -> Result<SpawnSettle, String> {
        use std::process::{Command, Stdio};
        let mut command = Command::new(executable);
        command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        match command.spawn() {
            // Never waited for: the child is reaped by init once this process exits, as an
            // unref'd detached child in Node.
            Ok(_child) => Ok(SpawnSettle::Spawned),
            Err(error) => Ok(SpawnSettle::Error(error.to_string())),
        }
    }
}

/// `browserOpenCommand(platform, url)`.
pub fn browser_open_command(platform: &str, url: &str) -> (String, Vec<String>) {
    match platform {
        "darwin" => ("open".into(), vec![url.into()]),
        "win32" => (
            "cmd.exe".into(),
            vec!["/c".into(), "start".into(), String::new(), url.into()],
        ),
        _ => ("xdg-open".into(), vec![url.into()]),
    }
}

/// `openUrlInBrowser(url, { platform, spawnProcess })`; `platform` is the Node platform name.
pub fn open_url_in_browser(
    url: &str,
    platform: &str,
    spawner: &dyn BrowserSpawner,
) -> BrowserOpenResult {
    let (executable, args) = browser_open_command(platform, url);
    let (opened, reason) = match spawner.spawn(&executable, &args) {
        Ok(SpawnSettle::Spawned | SpawnSettle::Silent) => (true, None),
        Ok(SpawnSettle::Error(reason)) | Err(reason) => (false, Some(reason)),
    };
    BrowserOpenResult {
        command: executable,
        opened,
        reason,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Fake {
        answer: Result<SpawnSettle, String>,
        seen: Mutex<Vec<(String, Vec<String>)>>,
    }

    impl BrowserSpawner for Fake {
        fn spawn(&self, executable: &str, args: &[String]) -> Result<SpawnSettle, String> {
            self.seen
                .lock()
                .unwrap()
                .push((executable.to_string(), args.to_vec()));
            self.answer.clone()
        }
    }

    #[test]
    fn rows_of_the_probe() {
        let url = "http://127.0.0.1:1/x";
        let rows = [
            (
                "linux",
                Ok(SpawnSettle::Spawned),
                "xdg-open",
                vec![url],
                true,
                None,
            ),
            (
                "darwin",
                Ok(SpawnSettle::Error("ENOENT xdg".into())),
                "open",
                vec![url],
                false,
                Some("ENOENT xdg"),
            ),
            (
                "win32",
                Ok(SpawnSettle::Silent),
                "cmd.exe",
                vec!["/c", "start", "", url],
                true,
                None,
            ),
            (
                "linux",
                Err("spawn threw".to_string()),
                "xdg-open",
                vec![url],
                false,
                Some("spawn threw"),
            ),
        ];
        for (platform, answer, exe, args, opened, reason) in rows {
            let fake = Fake {
                answer,
                seen: Mutex::new(Vec::new()),
            };
            let result = open_url_in_browser(url, platform, &fake);
            assert_eq!(
                result,
                BrowserOpenResult {
                    command: exe.into(),
                    opened,
                    reason: reason.map(str::to_string)
                }
            );
            assert_eq!(
                fake.seen.lock().unwrap()[0],
                (
                    exe.to_string(),
                    args.iter().map(|s| s.to_string()).collect::<Vec<_>>()
                )
            );
        }
    }
}
