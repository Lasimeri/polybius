//! Port of `apps/zcode-cli/packages/adapters/src/mcp/windows-job-object.ts` (200 lines): puts
//! an MCP server process into a Windows job object with kill-on-close.
//!
//! What the original does off Windows (probed, `lanes/t22/windows_job_probe.out`): nothing,
//! `undefined`, no API call; this port answers [`WindowsJobObjectAttach::NotAttached`] the same
//! way. The attach logic over a [`WindowsJobObjectApi`] (pid check, create, assign, close on
//! failure, terminate and close once) is ported and probed with a fake API.
//!
//! Difference: the native API of the original (`koffi` over kernel32: `CreateJobObjectW`,
//! `SetInformationJobObject`, `OpenProcess`, `AssignProcessToJobObject`,
//! `TerminateJobObject`, `CloseHandle`) is not written; this program runs on Linux. On
//! `win32` without an injected API the answer is [`WindowsJobObjectAttach::NotSupported`]
//! ("not supported on this system") instead of the original's silent `undefined` after a
//! failed `koffi` load.

/// An opaque job handle of a [`WindowsJobObjectApi`].
pub type WindowsJobHandle = u64;

/// The kernel32 operations the attach uses.
pub trait WindowsJobObjectApi: Send + Sync {
    fn create(&self) -> Option<WindowsJobHandle>;
    /// `Err` is a thrown native error.
    fn assign(&self, job: WindowsJobHandle, pid: i64) -> Result<bool, String>;
    fn terminate(&self, job: WindowsJobHandle);
    fn close(&self, job: WindowsJobHandle);
}

/// The controller of an attached process.
pub struct WindowsJobObjectController<'a> {
    api: &'a dyn WindowsJobObjectApi,
    job: WindowsJobHandle,
    closed: bool,
}

impl WindowsJobObjectController<'_> {
    pub fn terminate(&self) {
        if !self.closed {
            self.api.terminate(self.job);
        }
    }

    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.api.close(self.job);
    }
}

/// The answer of [`attach_process_to_windows_job_object`].
pub enum WindowsJobObjectAttach<'a> {
    Attached(WindowsJobObjectController<'a>),
    /// `undefined` of the original: not Windows, a bad pid, or the API refused.
    NotAttached,
    /// Windows without an API: the native kernel32 binding is not supported on this system.
    NotSupported,
}

/// The options of [`attach_process_to_windows_job_object`].
#[derive(Default)]
pub struct AttachOptions<'a> {
    pub api: Option<&'a dyn WindowsJobObjectApi>,
    /// The Node platform name; absent, this process's platform.
    pub platform: Option<String>,
}

pub fn attach_process_to_windows_job_object<'a>(
    pid: i64,
    options: AttachOptions<'a>,
) -> WindowsJobObjectAttach<'a> {
    let platform = options
        .platform
        .unwrap_or_else(|| crate::network::subprocess_env::node_platform().to_string());
    if platform != "win32" || pid <= 0 {
        return WindowsJobObjectAttach::NotAttached;
    }
    let Some(api) = options.api else {
        return WindowsJobObjectAttach::NotSupported;
    };
    let Some(job) = api.create() else {
        return WindowsJobObjectAttach::NotAttached;
    };
    match api.assign(job, pid) {
        Ok(true) => WindowsJobObjectAttach::Attached(WindowsJobObjectController {
            api,
            job,
            closed: false,
        }),
        // A failed close of the native handle must not block the existing taskkill fallback.
        Ok(false) | Err(_) => {
            api.close(job);
            WindowsJobObjectAttach::NotAttached
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const PROBE: &str = include_str!("../../../../lanes/t22/windows_job_probe.out");

    struct FakeApi {
        assign_ok: bool,
        create_ok: bool,
        throw_assign: bool,
        calls: Mutex<Vec<String>>,
    }

    impl FakeApi {
        fn new(assign_ok: bool, create_ok: bool, throw_assign: bool) -> Self {
            FakeApi {
                assign_ok,
                create_ok,
                throw_assign,
                calls: Mutex::new(Vec::new()),
            }
        }
        fn push(&self, call: String) {
            self.calls
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(call);
        }
        fn take(&self) -> Vec<String> {
            std::mem::take(&mut *self.calls.lock().unwrap_or_else(|p| p.into_inner()))
        }
    }

    impl WindowsJobObjectApi for FakeApi {
        fn create(&self) -> Option<WindowsJobHandle> {
            self.push("create".into());
            self.create_ok.then_some(1)
        }
        fn assign(&self, _job: WindowsJobHandle, pid: i64) -> Result<bool, String> {
            self.push(format!("assign {pid}"));
            if self.throw_assign {
                return Err("x".into());
            }
            Ok(self.assign_ok)
        }
        fn terminate(&self, _job: WindowsJobHandle) {
            self.push("terminate".into());
        }
        fn close(&self, _job: WindowsJobHandle) {
            self.push("close".into());
        }
    }

    fn expect(name: &str) -> (bool, Vec<String>) {
        let prefix = format!("job\t{name}\t");
        let line = PROBE
            .lines()
            .find(|l| l.starts_with(&prefix))
            .expect("probe row");
        let mut fields = line[prefix.len()..].split('\t');
        let kind = fields.next().unwrap_or_default();
        let calls: Vec<String> =
            serde_json::from_str(fields.next().unwrap_or_default()).expect("calls JSON");
        (kind == "\"object\"", calls)
    }

    fn run(name: &str, pid: i64, platform: Option<&str>, api: &FakeApi) {
        let got = attach_process_to_windows_job_object(
            pid,
            AttachOptions {
                api: Some(api),
                platform: platform.map(str::to_string),
            },
        );
        let attached = matches!(got, WindowsJobObjectAttach::Attached(_));
        assert_eq!((attached, api.take()), expect(name), "{name}");
    }

    #[test]
    fn attach_matches_probe() {
        run(
            "linux",
            100,
            Some("linux"),
            &FakeApi::new(true, true, false),
        );
        run(
            "default platform",
            100,
            None,
            &FakeApi::new(true, true, false),
        );
        run(
            "win32 bad pid",
            0,
            Some("win32"),
            &FakeApi::new(true, true, false),
        );
        run(
            "win32 assign fails",
            7,
            Some("win32"),
            &FakeApi::new(false, true, false),
        );
        run(
            "win32 create fails",
            7,
            Some("win32"),
            &FakeApi::new(true, false, false),
        );
        run(
            "win32 assign throws",
            7,
            Some("win32"),
            &FakeApi::new(true, true, true),
        );
        let api = FakeApi::new(true, true, false);
        let got = attach_process_to_windows_job_object(
            7,
            AttachOptions {
                api: Some(&api),
                platform: Some("win32".into()),
            },
        );
        let WindowsJobObjectAttach::Attached(mut controller) = got else {
            panic!("attached");
        };
        controller.terminate();
        controller.close();
        controller.close();
        controller.terminate();
        assert_eq!(
            (true, api.take()),
            expect("win32 ok then terminate close close terminate")
        );
        let none = attach_process_to_windows_job_object(
            7,
            AttachOptions {
                api: None,
                platform: Some("win32".into()),
            },
        );
        assert!(matches!(none, WindowsJobObjectAttach::NotSupported));
    }
}
