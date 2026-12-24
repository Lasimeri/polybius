//! Waiting on file descriptors: a thin, safe layer over `poll(2)`.
//!
//! The port has no async runtime, so a thread that must react to several descriptors at once
//! (a terminal and a signal pipe, a child's two output pipes and a wake-up pipe) blocks in
//! [`poll_fds`]. The module also holds the descriptor helpers the other OS-side modules share:
//! [`pipe_cloexec`], [`set_nonblocking`], [`set_cloexec`] and the sticky wake-up pipe [`Waker`].
//!
//! Unix only (Linux and macOS); Windows is out of scope for the port for now.

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::time::{Duration, Instant};

use libc::c_int;

use crate::error::{RtError, RtResult};

/// What a caller wants to wait for on one descriptor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Interest {
    /// Data to read, end of file, or an incoming connection.
    Read,
    /// Room to write.
    Write,
    /// Either of the above.
    ReadWrite,
}

impl Interest {
    fn events(self) -> libc::c_short {
        match self {
            Interest::Read => libc::POLLIN,
            Interest::Write => libc::POLLOUT,
            Interest::ReadWrite => libc::POLLIN | libc::POLLOUT,
        }
    }
}

/// One descriptor that [`poll_fds`] found ready (or in a state worth reporting).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ready {
    /// Position of the descriptor in the slice given to [`poll_fds`].
    pub index: usize,
    /// The descriptor itself.
    pub fd: RawFd,
    /// `POLLIN`: data can be read without blocking.
    pub readable: bool,
    /// `POLLOUT`: data can be written without blocking.
    pub writable: bool,
    /// `POLLHUP`: the peer closed its end. Buffered data may still be readable; a read returns
    /// it and then end of file.
    pub hangup: bool,
    /// `POLLERR`: an error is pending on the descriptor.
    pub error: bool,
    /// `POLLNVAL`: the descriptor is not open.
    pub invalid: bool,
}

impl Ready {
    /// True when a read would not block: data, end of file, or an error to collect.
    pub fn can_read(&self) -> bool {
        self.readable || self.hangup || self.error
    }

    /// True when a write would not block (it may fail with an error, never wait).
    pub fn can_write(&self) -> bool {
        self.writable || self.error
    }
}

/// Rounds a duration up to whole milliseconds, so that a sub-millisecond wait never spins.
fn millis_ceiling(duration: Duration) -> c_int {
    let whole = duration.as_millis();
    let rounded = if duration.subsec_nanos().is_multiple_of(1_000_000) {
        whole
    } else {
        whole + 1
    };
    rounded.min(c_int::MAX as u128) as c_int
}

/// Waits until one of `fds` is ready or `timeout` passes (`None` waits for ever).
///
/// Returns the ready entries in the order of `fds`; an empty vector means the timeout passed.
/// An interrupted wait (`EINTR`) is retried with the remaining time, so a signal handler running
/// on this thread never shortens the wait. Entries with a negative descriptor are ignored.
pub fn poll_fds(fds: &[(RawFd, Interest)], timeout: Option<Duration>) -> RtResult<Vec<Ready>> {
    let mut entries: Vec<libc::pollfd> = fds
        .iter()
        .map(|&(fd, interest)| libc::pollfd {
            fd,
            events: interest.events(),
            revents: 0,
        })
        .collect();
    let deadline = timeout.map(|limit| Instant::now() + limit);
    loop {
        let wait = match deadline {
            None => -1,
            Some(at) => millis_ceiling(at.saturating_duration_since(Instant::now())),
        };
        // SAFETY: `entries` is a live, initialised Vec of `pollfd`; the pointer and the count
        // passed describe exactly that allocation and `poll` writes only the `revents` fields.
        let rc = unsafe { libc::poll(entries.as_mut_ptr(), entries.len() as libc::nfds_t, wait) };
        if rc >= 0 {
            break;
        }
        let err = io::Error::last_os_error();
        if err.kind() != io::ErrorKind::Interrupted {
            return Err(RtError::Io(err));
        }
    }
    let ready = entries
        .iter()
        .zip(fds)
        .enumerate()
        .filter(|(_, (entry, _))| entry.revents != 0)
        .map(|(index, (entry, &(fd, _)))| Ready {
            index,
            fd,
            readable: entry.revents & libc::POLLIN != 0,
            writable: entry.revents & libc::POLLOUT != 0,
            hangup: entry.revents & libc::POLLHUP != 0,
            error: entry.revents & libc::POLLERR != 0,
            invalid: entry.revents & libc::POLLNVAL != 0,
        })
        .collect();
    Ok(ready)
}

/// Switches `O_NONBLOCK` on a descriptor. The flag belongs to the open file description, so it
/// is shared with every duplicate of the descriptor (not with the other end of a pipe).
pub fn set_nonblocking(fd: RawFd, on: bool) -> RtResult<()> {
    // SAFETY: `fcntl` with `F_GETFL` reads the flags of a descriptor and touches no memory.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 {
        return Err(RtError::Io(io::Error::last_os_error()));
    }
    let wanted = if on {
        flags | libc::O_NONBLOCK
    } else {
        flags & !libc::O_NONBLOCK
    };
    if wanted == flags {
        return Ok(());
    }
    // SAFETY: `fcntl` with `F_SETFL` and an integer argument touches no memory.
    if unsafe { libc::fcntl(fd, libc::F_SETFL, wanted) } < 0 {
        return Err(RtError::Io(io::Error::last_os_error()));
    }
    Ok(())
}

/// Sets `FD_CLOEXEC` on a descriptor, so that it is not inherited across `exec`.
pub fn set_cloexec(fd: RawFd) -> RtResult<()> {
    // SAFETY: `fcntl` with `F_GETFD` reads the descriptor flags and touches no memory.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
    if flags < 0 {
        return Err(RtError::Io(io::Error::last_os_error()));
    }
    // SAFETY: `fcntl` with `F_SETFD` and an integer argument touches no memory.
    if unsafe { libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) } < 0 {
        return Err(RtError::Io(io::Error::last_os_error()));
    }
    Ok(())
}

/// Creates a pipe whose two ends are close-on-exec. Returns `(read end, write end)`.
pub fn pipe_cloexec() -> RtResult<(OwnedFd, OwnedFd)> {
    let mut fds = [0 as c_int; 2];
    #[cfg(any(target_os = "linux", target_os = "android"))]
    // SAFETY: `fds` is a writable array of two `c_int`, exactly what `pipe2` fills in.
    let rc = unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) };
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    // SAFETY: `fds` is a writable array of two `c_int`, exactly what `pipe` fills in.
    let rc = unsafe { libc::pipe(fds.as_mut_ptr()) };
    if rc != 0 {
        return Err(RtError::Io(io::Error::last_os_error()));
    }
    // SAFETY: the call above succeeded, so both descriptors are open and owned by nobody else.
    let (read, write) = unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) };
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    {
        set_cloexec(read.as_raw_fd())?;
        set_cloexec(write.as_raw_fd())?;
    }
    Ok((read, write))
}

/// A wake-up pipe: any thread calls [`Waker::wake`], any number of threads that poll
/// [`Waker::fd`] for [`Interest::Read`] see it ready.
///
/// The state is sticky: once woken the descriptor stays readable until [`Waker::drain`] is
/// called, so a waiter that arrives late still sees the wake-up. Both ends are non-blocking and
/// close-on-exec.
#[derive(Debug)]
pub struct Waker {
    read: OwnedFd,
    write: OwnedFd,
}

impl Waker {
    /// Creates a waker that is not woken.
    pub fn new() -> RtResult<Waker> {
        let (read, write) = pipe_cloexec()?;
        set_nonblocking(read.as_raw_fd(), true)?;
        set_nonblocking(write.as_raw_fd(), true)?;
        Ok(Waker { read, write })
    }

    /// The descriptor to poll for readability.
    pub fn fd(&self) -> RawFd {
        self.read.as_raw_fd()
    }

    /// Wakes every poller. Never blocks; waking an already woken waker is a no-op.
    pub fn wake(&self) {
        let byte = 1u8;
        loop {
            // SAFETY: the pointer is to one live byte and the length passed is 1; the write end
            // is a valid open descriptor owned by `self`.
            let rc = unsafe { libc::write(self.write.as_raw_fd(), (&raw const byte).cast(), 1) };
            if rc >= 0 || io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                return;
            }
        }
    }

    /// Clears the woken state (a later [`Waker::wake`] wakes again).
    pub fn drain(&self) {
        let mut sink = [0u8; 64];
        loop {
            // SAFETY: `sink` is a live writable buffer of the length passed; the read end is a
            // valid open descriptor owned by `self`.
            let rc =
                unsafe { libc::read(self.read.as_raw_fd(), sink.as_mut_ptr().cast(), sink.len()) };
            if rc > 0 {
                continue;
            }
            if rc < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return;
        }
    }

    /// True while the waker is woken and not drained.
    pub fn is_woken(&self) -> bool {
        match poll_fds(&[(self.fd(), Interest::Read)], Some(Duration::ZERO)) {
            Ok(ready) => ready.iter().any(Ready::can_read),
            Err(_) => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::sync::mpsc;

    fn raw_pipe() -> (std::fs::File, std::fs::File) {
        let (read, write) = pipe_cloexec().unwrap();
        (std::fs::File::from(read), std::fs::File::from(write))
    }

    #[test]
    fn empty_pipe_times_out_then_reports_data() {
        let (reader, mut writer) = raw_pipe();
        let fd = reader.as_raw_fd();
        let started = Instant::now();
        let none = poll_fds(&[(fd, Interest::Read)], Some(Duration::from_millis(30))).unwrap();
        assert!(none.is_empty());
        assert!(started.elapsed() >= Duration::from_millis(29));
        writer.write_all(b"x").unwrap();
        let ready = poll_fds(&[(fd, Interest::Read)], Some(Duration::from_secs(5))).unwrap();
        assert_eq!(ready.len(), 1);
        assert_eq!((ready[0].index, ready[0].fd), (0, fd));
        assert!(
            ready[0].readable && ready[0].can_read() && !ready[0].writable && !ready[0].invalid
        );
    }

    #[test]
    fn write_interest_and_index_order_across_several_descriptors() {
        let (idle_reader, _idle_writer) = raw_pipe();
        let (busy_reader, mut busy_writer) = raw_pipe();
        busy_writer.write_all(b"hello").unwrap();
        let set = [
            (idle_reader.as_raw_fd(), Interest::Read),
            (busy_writer.as_raw_fd(), Interest::Write),
            (busy_reader.as_raw_fd(), Interest::ReadWrite),
        ];
        let ready = poll_fds(&set, Some(Duration::from_secs(5))).unwrap();
        let indexes: Vec<usize> = ready.iter().map(|entry| entry.index).collect();
        assert_eq!(indexes, vec![1, 2]);
        assert!(ready[0].writable && ready[0].can_write());
        assert!(ready[1].readable && !ready[1].writable);
    }

    #[test]
    fn hangup_and_end_of_file_are_reported_as_readable() {
        let (mut reader, writer) = raw_pipe();
        let fd = reader.as_raw_fd();
        drop(writer);
        let ready = poll_fds(&[(fd, Interest::Read)], Some(Duration::from_secs(5))).unwrap();
        assert_eq!(ready.len(), 1);
        assert!(ready[0].hangup && ready[0].can_read());
        let mut sink = Vec::new();
        assert_eq!(reader.read_to_end(&mut sink).unwrap(), 0);
    }

    #[test]
    fn closed_descriptor_is_invalid_and_negative_is_ignored() {
        // Not the number of a pipe closed here: the kernel hands out the lowest free number, so a
        // test on another thread may own it again before the poll. The largest number lies above
        // every limit of open files a kernel accepts, so no thread can ever own it.
        let never_open = RawFd::MAX;
        let ready = poll_fds(
            &[(-1, Interest::Read), (never_open, Interest::Read)],
            Some(Duration::ZERO),
        )
        .unwrap();
        assert_eq!(ready.len(), 1);
        assert!(ready[0].invalid && ready[0].index == 1);
        assert!(
            poll_fds(&[], Some(Duration::from_millis(1)))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn interrupted_wait_is_retried_for_the_remaining_time() {
        use crate::signal::SignalPipe;
        let _pipe = SignalPipe::install(&[libc::SIGUSR2]).unwrap();
        let (reader, mut writer) = raw_pipe();
        let (tid_tx, tid_rx) = mpsc::channel();
        let fd = reader.as_raw_fd();
        let worker = std::thread::spawn(move || {
            // SAFETY: `pthread_self` takes no arguments and only returns this thread's id.
            tid_tx.send(unsafe { libc::pthread_self() }).unwrap();
            let started = Instant::now();
            let ready =
                poll_fds(&[(fd, Interest::Read)], Some(Duration::from_millis(120))).unwrap();
            (ready.len(), started.elapsed())
        });
        let tid = tid_rx.recv().unwrap();
        std::thread::sleep(Duration::from_millis(30));
        // SAFETY: `tid` is the id of a thread that is still blocked in `poll_fds`, so it is live;
        // SIGUSR2 has a handler installed by the `SignalPipe` above.
        assert_eq!(unsafe { libc::pthread_kill(tid, libc::SIGUSR2) }, 0);
        let (count, elapsed) = worker.join().unwrap();
        assert_eq!(count, 0);
        assert!(
            elapsed >= Duration::from_millis(119),
            "poll gave up early: {elapsed:?}"
        );
        writer.write_all(b"y").unwrap();
        assert_eq!(
            poll_fds(&[(fd, Interest::Read)], Some(Duration::ZERO))
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn waker_is_sticky_until_drained_and_wakes_a_blocked_poller() {
        let waker = std::sync::Arc::new(Waker::new().unwrap());
        assert!(!waker.is_woken());
        let remote = waker.clone();
        let poller = std::thread::spawn(move || {
            poll_fds(
                &[(remote.fd(), Interest::Read)],
                Some(Duration::from_secs(5)),
            )
            .unwrap()
            .len()
        });
        std::thread::sleep(Duration::from_millis(20));
        waker.wake();
        waker.wake();
        assert_eq!(poller.join().unwrap(), 1);
        assert!(waker.is_woken());
        waker.drain();
        assert!(!waker.is_woken());
        waker.wake();
        assert!(waker.is_woken());
    }

    #[test]
    fn descriptor_flags_toggle() {
        let (reader, _writer) = raw_pipe();
        let fd = reader.as_raw_fd();
        // SAFETY: `F_GETFL` and `F_GETFD` only read flags of an open descriptor.
        let (status, descriptor) = unsafe {
            (
                libc::fcntl(fd, libc::F_GETFL),
                libc::fcntl(fd, libc::F_GETFD),
            )
        };
        assert_eq!(status & libc::O_NONBLOCK, 0);
        assert_ne!(descriptor & libc::FD_CLOEXEC, 0);
        set_nonblocking(fd, true).unwrap();
        // SAFETY: as above.
        assert_ne!(
            unsafe { libc::fcntl(fd, libc::F_GETFL) } & libc::O_NONBLOCK,
            0
        );
        set_nonblocking(fd, false).unwrap();
        // SAFETY: as above.
        assert_eq!(
            unsafe { libc::fcntl(fd, libc::F_GETFL) } & libc::O_NONBLOCK,
            0
        );
        set_cloexec(fd).unwrap();
        assert!(set_nonblocking(-1, true).is_err());
    }

    #[test]
    fn rounding_never_spins_on_a_sub_millisecond_wait() {
        assert_eq!(millis_ceiling(Duration::ZERO), 0);
        assert_eq!(millis_ceiling(Duration::from_micros(1)), 1);
        assert_eq!(millis_ceiling(Duration::from_millis(7)), 7);
        assert_eq!(millis_ceiling(Duration::from_micros(7_001)), 8);
        assert_eq!(
            millis_ceiling(Duration::from_secs(u64::MAX / 2)),
            c_int::MAX
        );
    }
}
