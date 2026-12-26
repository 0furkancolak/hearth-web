use std::{io, os::windows::process::CommandExt, path::Path, process::Command};

use windows_sys::Win32::System::{
    Console::{CTRL_BREAK_EVENT, GenerateConsoleCtrlEvent},
    Threading::CREATE_NEW_PROCESS_GROUP,
};

/// Every way of asking the server to stop that can be aimed at one program.
pub const STOP_REQUESTS: [fn(u32); 1] = [terminate];

/// Without a group of its own, an event for the server would also stop the tests.
pub fn prepare(command: &mut Command) {
    command.creation_flags(CREATE_NEW_PROCESS_GROUP);
}

/// Windows can send Ctrl+Break to one process group, but Ctrl+C only to a whole console.
pub fn terminate(process: u32) {
    // SAFETY: the call takes two numbers and touches no memory of this process.
    let sent = unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, process) };
    assert_ne!(sent, 0, "{}", io::Error::last_os_error());
}

/// The changed file is the request.
pub fn ask_for_reload(_process: u32) {}

/// Exactly one rule, for the user who runs the tests.
pub fn assert_private(path: &Path) {
    let output = Command::new("icacls").arg(path).output().unwrap();
    let rules = String::from_utf8_lossy(&output.stdout).to_lowercase();
    let user = std::env::var("USERNAME").unwrap().to_lowercase();
    assert_eq!(rules.matches(":(").count(), 1, "{rules}");
    assert!(rules.contains(&format!("\\{user}:(")), "{rules}");
}
