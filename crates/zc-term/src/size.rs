//! The size of the terminal window.

use std::io;
use std::os::fd::RawFd;

/// Size assumed when the terminal cannot be asked and the environment says nothing.
pub const DEFAULT_SIZE: (u16, u16) = (80, 24);

/// Asks the terminal `fd` for its size with `TIOCGWINSZ`: `(cols, rows)`. Fails when `fd` is not
/// a terminal or reports a zero size (some serial consoles and ptys that were never sized do).
pub fn try_terminal_size(fd: RawFd) -> io::Result<(u16, u16)> {
    let mut size = libc::winsize {
        ws_row: 0,
        ws_col: 0,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    // SAFETY: `size` is a live winsize the ioctl writes into; TIOCGWINSZ takes exactly a pointer
    // to one.
    let rc = unsafe { libc::ioctl(fd, libc::TIOCGWINSZ as _, &mut size) };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    if size.ws_col == 0 || size.ws_row == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the terminal reports size 0",
        ));
    }
    Ok((size.ws_col, size.ws_row))
}

/// Size from the `COLUMNS` and `LINES` variables' values; a missing or invalid value is replaced
/// by the corresponding part of [`DEFAULT_SIZE`].
pub fn size_from_env_values(columns: Option<&str>, lines: Option<&str>) -> (u16, u16) {
    let parse = |value: Option<&str>, default: u16| {
        value
            .and_then(|text| text.trim().parse::<u16>().ok())
            .filter(|&n| n > 0)
            .unwrap_or(default)
    };
    (parse(columns, DEFAULT_SIZE.0), parse(lines, DEFAULT_SIZE.1))
}

/// The terminal's size `(cols, rows)`: from `TIOCGWINSZ` on `fd`, else from `COLUMNS` and
/// `LINES`, else 80 x 24. Never returns a zero dimension.
pub fn terminal_size(fd: RawFd) -> (u16, u16) {
    match try_terminal_size(fd) {
        Ok(size) => size,
        Err(_) => size_from_env_values(
            std::env::var("COLUMNS").ok().as_deref(),
            std::env::var("LINES").ok().as_deref(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raw::testpty::Pty;
    use std::os::fd::AsRawFd;

    #[test]
    fn env_values_fall_back_per_dimension() {
        assert_eq!(size_from_env_values(Some("120"), Some("40")), (120, 40));
        assert_eq!(size_from_env_values(Some(" 100 "), None), (100, 24));
        assert_eq!(size_from_env_values(None, Some("50")), (80, 50));
        assert_eq!(size_from_env_values(Some("abc"), Some("0")), DEFAULT_SIZE);
        assert_eq!(
            size_from_env_values(Some("-5"), Some("70000")),
            DEFAULT_SIZE
        );
        assert_eq!(size_from_env_values(None, None), DEFAULT_SIZE);
    }

    #[test]
    fn a_pty_reports_the_size_set_on_it() {
        let Some(pty) = Pty::open() else { return };
        // A fresh pty has size 0: the strict form fails, the lenient form falls back.
        assert!(try_terminal_size(pty.slave.as_raw_fd()).is_err());
        pty.set_size(132, 43);
        assert_eq!(
            try_terminal_size(pty.slave.as_raw_fd()).expect("sized"),
            (132, 43)
        );
        assert_eq!(terminal_size(pty.slave.as_raw_fd()), (132, 43));
        pty.set_size(1, 1);
        assert_eq!(terminal_size(pty.master.as_raw_fd()), (1, 1));
    }

    #[test]
    fn a_pipe_is_not_a_terminal() {
        let mut fds = [0 as libc::c_int; 2];
        // SAFETY: `fds` is a live array of two ints, as `pipe` requires.
        assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
        let error = try_terminal_size(fds[0]).expect_err("not a terminal");
        assert_eq!(error.raw_os_error(), Some(libc::ENOTTY));
        let (cols, rows) = terminal_size(fds[0]);
        assert!(cols > 0 && rows > 0);
        // SAFETY: both descriptors were opened above and are closed once.
        unsafe {
            libc::close(fds[0]);
            libc::close(fds[1]);
        }
    }
}
