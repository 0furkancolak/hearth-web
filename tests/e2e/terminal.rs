use std::{
    io,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::process::CommandExt,
    },
    process::Command,
    ptr::null_mut,
};

use crate::{client::get, process::ServerProcess, settings::workspace};

/// Both ends of a new pseudo terminal.
struct Terminal {
    window: OwnedFd,
    device: OwnedFd,
}

impl Terminal {
    fn open() -> Self {
        let (mut window, mut device) = (-1, -1);
        // SAFETY: the first two pointers are valid and the others may be null.
        let result = unsafe { libc::openpty(&mut window, &mut device, null_mut(), null_mut(), null_mut()) };
        assert_eq!(result, 0);
        // SAFETY: `openpty` succeeded, so both descriptors are open and belong to nobody else.
        unsafe {
            libc::fcntl(window, libc::F_SETFD, libc::FD_CLOEXEC);
            Self { window: OwnedFd::from_raw_fd(window), device: OwnedFd::from_raw_fd(device) }
        }
    }

    /// Makes the program the first process of this terminal.
    fn control(&self, command: &mut Command) {
        let device = self.device.as_raw_fd();
        let take_terminal = move || {
            // SAFETY: both calls are safe between fork and exec, and the descriptor is inherited.
            let taken = unsafe {
                libc::setsid() != -1 && libc::ioctl(device, libc::TIOCSCTTY as libc::c_ulong, 0) != -1
            };
            if taken { Ok(()) } else { Err(io::Error::last_os_error()) }
        };
        // SAFETY: the closure only makes system calls that are allowed after a fork.
        unsafe { command.pre_exec(take_terminal) };
    }
}

#[test]
fn closing_the_terminal_stops_a_server_with_a_settings_file() {
    let directory = workspace("[[site]]\nroot = 'one'\n");
    let terminal = Terminal::open();
    let mut command = Command::new(env!("CARGO_BIN_EXE_hearth-web"));
    command.arg("--config").arg(directory.path().join("hearth.toml"));
    terminal.control(&mut command);
    let mut server = ServerProcess::spawn(&mut command);
    server.signal(libc::SIGHUP);
    server.wait_for_output("again");
    assert_eq!(get(server.address, "/").text(), "one");
    drop(terminal.window);
    assert!(server.wait().success());
}
