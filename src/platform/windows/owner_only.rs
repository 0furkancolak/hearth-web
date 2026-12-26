//! Files and directories that only the current user can open. The rules are given while creating
//! them, so that nobody can open them in between.

use std::{
    fs::File,
    io::{self, ErrorKind},
    mem::size_of,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    ptr::null_mut,
    slice,
};

use windows_sys::Win32::{
    Foundation::{INVALID_HANDLE_VALUE, LocalFree},
    Security::{
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
        },
        GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
    },
    Storage::FileSystem::{
        CreateDirectoryW, CreateFileW, FILE_APPEND_DATA, FILE_ATTRIBUTE_NORMAL, FILE_READ_ATTRIBUTES,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_ALWAYS, SYNCHRONIZE,
    },
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

/// Passes the rule on to everything that is created inside a directory.
const INHERITED: &str = "OICI";
const NOT_INHERITED: &str = "";
/// More than a `TOKEN_USER` together with the longest identifier, counted in units that align it.
const USER_BUFFER_LENGTH: usize = 32;

/// Opens a log for appending. Visitors' addresses are nobody else's business.
pub fn open_private_log(path: &Path) -> io::Result<File> {
    let (path, rules) = (system_path(path)?, Rules::for_current_user(NOT_INHERITED)?);
    // SAFETY: the path ends with a zero, and the rules live until the call is over.
    let handle = unsafe {
        CreateFileW(
            path.as_ptr(),
            FILE_APPEND_DATA | FILE_READ_ATTRIBUTES | SYNCHRONIZE,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            &rules.attributes(),
            OPEN_ALWAYS,
            FILE_ATTRIBUTE_NORMAL,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the handle was just opened and belongs to nobody else.
    Ok(unsafe { File::from_raw_handle(handle) })
}

pub fn create_directory(path: &Path) -> io::Result<()> {
    let (path, rules) = (system_path(path)?, Rules::for_current_user(INHERITED)?);
    // SAFETY: the path ends with a zero, and the rules live until the call is over.
    check(unsafe { CreateDirectoryW(path.as_ptr(), &rules.attributes()) })
}

/// Access rules in memory that belongs to the system.
struct Rules {
    descriptor: PSECURITY_DESCRIPTOR,
}

impl Rules {
    fn for_current_user(inheritance: &str) -> io::Result<Self> {
        // `P` keeps out the rules of the directory above, and `FA` is full access.
        let text = format!("D:P(A;{inheritance};FA;;;{})", current_user()?);
        let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
        let mut descriptor = null_mut();
        // SAFETY: the text ends with a zero, and the length is optional.
        check(unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                text.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                null_mut(),
            )
        })?;
        Ok(Self { descriptor })
    }

    fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.descriptor,
            bInheritHandle: 0,
        }
    }
}

impl Drop for Rules {
    fn drop(&mut self) {
        // SAFETY: the system allocated this memory for us, and it is freed only here.
        unsafe { LocalFree(self.descriptor) };
    }
}

/// The identifier of the user, such as `S-1-5-21-...-1001`.
fn current_user() -> io::Result<String> {
    let mut token = null_mut();
    // SAFETY: the handle of the own process is always valid, and `token` receives the new one.
    check(unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) })?;
    // SAFETY: the handle was just opened and belongs to nobody else.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };

    let mut buffer = [0_u64; USER_BUFFER_LENGTH];
    let mut used = 0;
    // SAFETY: the buffer is writable for the given number of bytes.
    check(unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size_of_val(&buffer) as u32,
            &mut used,
        )
    })?;
    let mut text = null_mut();
    // SAFETY: the call above stored a `TOKEN_USER` in the buffer, whose identifier lies there too.
    check(unsafe { ConvertSidToStringSidW((*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut text) })?;
    // SAFETY: the system returned a text that ends with a zero and that is freed only here.
    unsafe {
        let length = (0..).take_while(|&index| *text.add(index) != 0).count();
        let identifier = String::from_utf16_lossy(slice::from_raw_parts(text, length));
        LocalFree(text.cast());
        Ok(identifier)
    }
}

/// The path with a final zero. The canonical parent allows paths of any length.
fn system_path(path: &Path) -> io::Result<Vec<u16>> {
    let name = path.file_name().ok_or(ErrorKind::InvalidInput)?;
    let parent = path.parent().filter(|parent| !parent.as_os_str().is_empty());
    let full: PathBuf = parent.unwrap_or(Path::new(".")).canonicalize()?.join(name);
    let mut units: Vec<u16> = full.as_os_str().encode_wide().collect();
    if units.contains(&0) {
        return Err(ErrorKind::InvalidInput.into());
    }
    units.push(0);
    Ok(units)
}

fn check(succeeded: i32) -> io::Result<()> {
    if succeeded == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}
