//! Port of `packages/services/src/storage/contract.example.ts` (30 lines): the smallest frame of a
//! screen that shows the storage page.
//!
//! [`StorageSection::clean_trajectories`] ASKS THE SERVICE TO REMOVE A USER'S RECORDED MODEL CALLS,
//! those of the home root. This file removes nothing itself, and NO TEST RUNS A REAL SERVICE.
//!
//! [`use_storage_section`] is the original's `useStorageSection`; [`StorageSection`] is the port's
//! name for the object that it returns, with `leave` and `cleanTrajectories`. Whoever enters the
//! section subscribes to the progress and starts a scan, whoever leaves it cancels both, and a
//! clean is followed by a new scan. The methods of the service take no token, so these take none.
//!
//! A DEBT FOR WHOEVER BUILDS THE SCREEN: a snapshot of a new job that is fired before the job's id
//! is stored is dropped, because the id is known only from the answer of `start_scan`. The original
//! drops it too; here the gap is wider, because a scan on another thread can fire between the
//! answer and the storing. IF THE LAST SNAPSHOT OF A JOB FALLS INTO THAT GAP, THE SECTION NEVER
//! SHOWS ITS END. `get_snapshot` of the service would tell.
//!
//! RECORDED DEVIATION: where the first `start_scan` fails, the listener is disposed before the error
//! is answered. The original leaves it subscribed. The caller of a failed call has nothing to
//! dispose it with, and the listener would hold the caller's `render` for the life of the service.
//! Nobody can see the difference: without a stored id nothing is rendered.
//!
//! One lock, over the id of the current job. Nothing is called under it: neither `render` nor the
//! service. The listener holds the id's cell and `render`, never the section or the service. As the
//! rule of [`zc_rpc::foundation`] says, it can be called once more after its dispose has returned
//! on another thread.
//!
//! An id that is an empty text cancels nothing, as in the original.
//!
//! No Debug: [`StorageSection`] holds a service and a handle. Proven by four tests against a double
//! of the service.

use std::sync::{Arc, Mutex};

use zc_rpc::foundation::Disposable;
use zc_shared::errors::SharedError;

use super::contract::{
    IStorageService, StorageCategoryId, StorageCleanRequest, StorageRootId, StorageUsageSnapshot,
};

/// The id of the current job, `None` until the first scan has answered.
#[derive(Clone, Default)]
struct CurrentJob(Arc<Mutex<Option<String>>>);

impl CurrentJob {
    fn set(&self, job_id: String) {
        *self.0.lock().unwrap_or_else(|p| p.into_inner()) = Some(job_id);
    }

    fn get(&self) -> Option<String> {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }
}

/// The section while it is shown.
pub struct StorageSection {
    storage: Arc<dyn IStorageService>,
    current_job: CurrentJob,
    subscription: Disposable,
}

/// Enters the section: subscribes to the progress and starts a scan. `render` gets the snapshots
/// of the current job alone.
pub fn use_storage_section(
    storage: Arc<dyn IStorageService>,
    render: impl Fn(&StorageUsageSnapshot) + Send + Sync + 'static,
) -> Result<StorageSection, SharedError> {
    let current_job = CurrentJob::default();
    let shown_job = current_job.clone();
    let subscription = storage.on_scan_progress().listen(move |snapshot| {
        // Only the current job's snapshots are used; what an older job still sends is dropped.
        if shown_job.get().as_ref() == Some(&snapshot.job_id) {
            render(snapshot);
        }
    });
    let section = StorageSection {
        storage,
        current_job,
        subscription,
    };
    if let Err(error) = section.start() {
        section.subscription.dispose();
        return Err(error);
    }
    Ok(section)
}

impl StorageSection {
    fn start(&self) -> Result<(), SharedError> {
        let started = self.storage.start_scan()?;
        self.current_job.set(started.job_id);
        Ok(())
    }

    /// Leaves the section: no snapshot is rendered any more, and the current scan is cancelled.
    pub fn leave(&self) -> Result<(), SharedError> {
        self.subscription.dispose();
        match self.current_job.get() {
            Some(job_id) if !job_id.is_empty() => self.storage.cancel_scan(&job_id),
            _ => Ok(()),
        }
    }

    /// Has the recorded model calls of the home root removed, then scans anew.
    pub fn clean_trajectories(&self) -> Result<(), SharedError> {
        self.storage.clean(StorageCleanRequest {
            root_id: StorageRootId::Home,
            category_id: StorageCategoryId::ModelTrajectory,
        })?;
        self.start()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use zc_rpc::foundation::{Emitter, Event, IDisposable};
    use zc_shared::storage::StorageStartScanResult;

    use super::super::contract::{StorageCleanResult, StorageManagementApi, StorageScanStatus};
    use super::*;

    type Log = Arc<Mutex<Vec<String>>>;

    fn say(log: &Log, line: impl Into<String>) {
        log.lock().unwrap().push(line.into());
    }

    fn snapshot(job_id: &str) -> StorageUsageSnapshot {
        StorageUsageSnapshot {
            job_id: job_id.to_owned(),
            status: StorageScanStatus::Scanning,
            started_at: 1,
            finished_at: None,
            roots: Vec::new(),
            errors: Vec::new(),
        }
    }

    /// A handle that says every dispose, not only the first.
    struct LoggedHandle {
        handle: Disposable,
        log: Log,
    }

    impl IDisposable for LoggedHandle {
        fn dispose(&self) {
            say(&self.log, "dispose");
            self.handle.dispose();
        }
    }

    /// A service that scans and cleans nothing and logs its calls. A scan that starts fires one
    /// snapshot of its job before its id is answered.
    struct RecordingService {
        progress: Emitter<StorageUsageSnapshot>,
        log: Log,
        starts: Mutex<VecDeque<Result<&'static str, SharedError>>>,
        failing: Option<&'static str>,
    }

    impl RecordingService {
        fn new(
            starts: impl IntoIterator<Item = Result<&'static str, SharedError>>,
            failing: Option<&'static str>,
        ) -> Arc<Self> {
            Arc::new(RecordingService {
                progress: Emitter::new(),
                log: Log::default(),
                starts: Mutex::new(starts.into_iter().collect()),
                failing,
            })
        }

        fn answer(&self, call: &str) -> Result<(), SharedError> {
            match self.failing {
                Some(failing) if failing == call => Err(SharedError::message(call)),
                _ => Ok(()),
            }
        }

        fn calls(&self) -> Vec<String> {
            std::mem::take(&mut *self.log.lock().unwrap())
        }
    }

    impl StorageManagementApi for RecordingService {
        fn start_scan(&self) -> Result<StorageStartScanResult, SharedError> {
            say(&self.log, "start");
            let start = self.starts.lock().unwrap().pop_front();
            let job_id = start.expect("the case names every start")?;
            self.progress.fire(&snapshot(job_id));
            Ok(StorageStartScanResult {
                job_id: job_id.to_owned(),
            })
        }

        fn cancel_scan(&self, job_id: &str) -> Result<(), SharedError> {
            say(&self.log, format!("cancel {job_id}"));
            self.answer("cancel")
        }

        fn get_snapshot(&self) -> Result<Option<StorageUsageSnapshot>, SharedError> {
            panic!("the example asks for no snapshot")
        }

        fn clean(&self, request: StorageCleanRequest) -> Result<StorageCleanResult, SharedError> {
            let expected = StorageCleanRequest {
                root_id: StorageRootId::Home,
                category_id: StorageCategoryId::ModelTrajectory,
            };
            assert_eq!(request, expected);
            say(&self.log, "clean");
            self.answer("clean")?;
            Ok(StorageCleanResult {
                freed_bytes: 0,
                deleted_count: 0,
                skipped_count: 0,
                failures: Vec::new(),
            })
        }
    }

    impl IStorageService for RecordingService {
        fn on_scan_progress(&self) -> Event<StorageUsageSnapshot> {
            let event = self.progress.event();
            let log = self.log.clone();
            Event::new(move |listener| {
                say(&log, "subscribe");
                Arc::new(LoggedHandle {
                    handle: event.subscribe(listener),
                    log: log.clone(),
                })
            })
        }

        fn dispose(&self) {
            panic!("the example does not end the service")
        }
    }

    /// Enters the section; the second answer lists the jobs whose snapshots were rendered.
    fn enter(service: &Arc<RecordingService>) -> (Result<StorageSection, SharedError>, Log) {
        let rendered = Log::default();
        let log = rendered.clone();
        let section = use_storage_section(service.clone(), move |shown| say(&log, &shown.job_id));
        (section, rendered)
    }

    #[test]
    fn only_snapshots_of_the_current_job_are_rendered() {
        let service = RecordingService::new([Ok("job-1"), Ok("job-2")], None);
        let (section, rendered) = enter(&service);
        let section = section.unwrap_or_else(|error| panic!("the section is entered: {error}"));
        assert_eq!(service.calls(), ["subscribe", "start"]);
        assert!(rendered.lock().unwrap().is_empty(), "fired before the id");

        service.progress.fire(&snapshot("job-0"));
        service.progress.fire(&snapshot("job-1"));
        assert_eq!(*rendered.lock().unwrap(), ["job-1"]);

        assert_eq!(section.clean_trajectories(), Ok(()));
        assert_eq!(service.calls(), ["clean", "start"]);
        service.progress.fire(&snapshot("job-1"));
        service.progress.fire(&snapshot("job-2"));
        assert_eq!(*rendered.lock().unwrap(), ["job-1", "job-2"]);
    }

    #[test]
    fn leaving_disposes_the_listener_and_cancels_the_current_job() {
        let failed = Err(SharedError::message("cancel"));
        let cases = [
            (
                "a job",
                "job-1",
                None,
                Ok(()),
                vec!["dispose", "cancel job-1"],
            ),
            ("an empty id", "", None, Ok(()), vec!["dispose"]),
            (
                "a cancel that fails",
                "job-1",
                Some("cancel"),
                failed,
                vec!["dispose", "cancel job-1"],
            ),
        ];
        for (case, job_id, failing, expected, calls) in cases {
            let service = RecordingService::new([Ok(job_id)], failing);
            let (section, rendered) = enter(&service);
            let section = section.unwrap_or_else(|error| panic!("{case}: not entered: {error}"));
            service.calls();

            assert_eq!(section.leave(), expected, "{case}");

            assert_eq!(service.calls(), calls, "{case}");
            service.progress.fire(&snapshot(job_id));
            assert!(rendered.lock().unwrap().is_empty(), "{case}: rendered");
        }
    }

    #[test]
    fn a_clean_that_fails_starts_no_scan_and_keeps_the_current_job() {
        let service = RecordingService::new([Ok("job-1")], Some("clean"));
        let (section, rendered) = enter(&service);
        let section = section.unwrap_or_else(|error| panic!("the section is entered: {error}"));
        service.calls();

        let answer = section.clean_trajectories();

        assert_eq!(answer, Err(SharedError::message("clean")));
        assert_eq!(service.calls(), ["clean"]);
        service.progress.fire(&snapshot("job-1"));
        assert_eq!(*rendered.lock().unwrap(), ["job-1"]);
    }

    #[test]
    fn a_first_scan_that_fails_leaves_no_listener() {
        let error = SharedError::message("no scan");
        let service = RecordingService::new([Err(error.clone())], None);

        let (section, _) = enter(&service);

        assert_eq!(section.err(), Some(error));
        assert_eq!(service.calls(), ["subscribe", "start", "dispose"]);
    }
}
