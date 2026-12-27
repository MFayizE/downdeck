use std::ffi::CStr;
use std::fs::File;
use std::io;
use std::os::unix::io::AsRawFd as _;
use std::path::Path;

use crate::error::PlatformError;
use crate::motw::{OriginMetadata, format_macos_quarantine};
use crate::unix_common::path_to_cstring;
use crate::{FAT32_MAX_FILE_SIZE, FileSystemKind, VolumeInfo};

pub fn probe_volume(dir: &Path) -> Result<VolumeInfo, PlatformError> {
    let c_path = path_to_cstring(dir)?;
    // SAFETY: `libc::statfs` is a plain C POD struct; zero-init is valid prior to `statfs`.
    let mut stat: libc::statfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c_path` is a valid NUL-terminated path; `stat` is valid stack memory.
    let rc = unsafe { libc::statfs(c_path.as_ptr(), &raw mut stat) };
    if rc != 0 {
        return Err(PlatformError::Io(io::Error::last_os_error()));
    }

    // SAFETY: `f_fstypename` is a NUL-terminated fixed-size C array populated by `statfs`.
    let fs_name = unsafe { CStr::from_ptr(stat.f_fstypename.as_ptr()) }
        .to_string_lossy()
        .to_ascii_lowercase();

    let fs_kind = match fs_name.as_str() {
        "apfs" => FileSystemKind::Apfs,
        "exfat" => FileSystemKind::ExFat,
        "msdos" => FileSystemKind::Fat32,
        _ => FileSystemKind::Unknown,
    };

    #[allow(clippy::unnecessary_cast)]
    let available_bytes = (stat.f_bavail as u64).saturating_mul(stat.f_bsize as u64);

    let (max_file_size, supports_sparse_or_prealloc, supports_motw) = match fs_kind {
        FileSystemKind::Apfs => (None, true, true),
        FileSystemKind::Fat32 => (Some(FAT32_MAX_FILE_SIZE), false, false),
        FileSystemKind::ExFat => (None, false, false),
        _ => (None, false, true),
    };

    Ok(VolumeInfo {
        fs_kind,
        available_bytes,
        max_file_size,
        supports_sparse_or_prealloc,
        supports_motw,
    })
}

pub fn prepare_partial_file(
    file: &File,
    total_len: u64,
    fs_kind: FileSystemKind,
) -> Result<(), PlatformError> {
    if fs_kind == FileSystemKind::Apfs {
        let len = i64::try_from(total_len)
            .map_err(|_| PlatformError::InvalidInput("file length exceeds i64".to_owned()))?;
        let mut store = libc::fstore_t {
            fst_flags: libc::F_ALLOCATECONTIG,
            fst_posmode: libc::F_PEOFPOSMODE,
            fst_offset: 0,
            fst_length: len,
            fst_bytesalloc: 0,
        };
        // SAFETY: `file.as_raw_fd()` is valid and `store` matches `F_PREALLOCATE` ABI.
        let rc = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_PREALLOCATE, &raw mut store) };
        if rc != 0 {
            store.fst_flags = libc::F_ALLOCATEALL;
            // SAFETY: Fallback non-contiguous pre-allocation on APFS.
            let _ = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_PREALLOCATE, &raw mut store) };
        }
        file.set_len(total_len)?;
    }
    Ok(())
}

pub fn read_quarantine_xattr(path: &Path) -> Result<Option<Vec<u8>>, PlatformError> {
    let c_path = path_to_cstring(path)?;
    // SAFETY: Query length of `com.apple.quarantine` with null buffer and valid C strings.
    let len = unsafe {
        libc::getxattr(
            c_path.as_ptr(),
            c"com.apple.quarantine".as_ptr(),
            std::ptr::null_mut(),
            0,
            0,
            0,
        )
    };
    if len < 0 {
        let err = io::Error::last_os_error();
        if matches!(
            err.raw_os_error(),
            Some(libc::ENOATTR | libc::ENOTSUP | libc::EOPNOTSUPP)
        ) {
            return Ok(None);
        }
        return Err(PlatformError::Io(err));
    }
    if len == 0 {
        return Ok(None);
    }
    let size = usize::try_from(len)
        .unwrap_or(crate::motw::MAX_RAW_MOTW_BYTES)
        .min(crate::motw::MAX_RAW_MOTW_BYTES);
    let mut buf = vec![0u8; size];
    // SAFETY: `buf` is allocated with `size` bytes matching the length passed to `getxattr`.
    let read = unsafe {
        libc::getxattr(
            c_path.as_ptr(),
            c"com.apple.quarantine".as_ptr(),
            buf.as_mut_ptr().cast::<libc::c_void>(),
            size,
            0,
            0,
        )
    };
    if read < 0 {
        let err = io::Error::last_os_error();
        if matches!(
            err.raw_os_error(),
            Some(libc::ENOATTR | libc::ENOTSUP | libc::EOPNOTSUPP)
        ) {
            return Ok(None);
        }
        return Err(PlatformError::Io(err));
    }
    let n = usize::try_from(read).unwrap_or(0).min(buf.len());
    buf.truncate(n);
    Ok(if buf.is_empty() { None } else { Some(buf) })
}

pub fn write_raw_quarantine_xattr(path: &Path, value: &[u8]) -> Result<(), PlatformError> {
    let c_path = path_to_cstring(path)?;
    // SAFETY: `c_path` and attribute name are valid NUL-terminated C strings;
    // `value` buffer and length match the live slice.
    let rc = unsafe {
        libc::setxattr(
            c_path.as_ptr(),
            c"com.apple.quarantine".as_ptr(),
            value.as_ptr().cast::<libc::c_void>(),
            value.len(),
            0,
            0,
        )
    };
    if rc != 0 {
        let err = io::Error::last_os_error();
        if matches!(err.raw_os_error(), Some(libc::ENOTSUP | libc::EOPNOTSUPP)) {
            return Ok(());
        }
        return Err(PlatformError::Io(err));
    }
    Ok(())
}

pub fn write_quarantine_xattr(path: &Path, meta: &OriginMetadata) -> Result<(), PlatformError> {
    let value = format_macos_quarantine(meta);
    write_raw_quarantine_xattr(path, value.as_bytes())
}

pub fn rename_noreplace(src: &Path, dst: &Path) -> Result<(), PlatformError> {
    let c_src = path_to_cstring(src)?;
    let c_dst = path_to_cstring(dst)?;

    // SAFETY: `renamex_np` with valid NUL-terminated paths and `RENAME_EXCL`
    // atomically fails with `EEXIST` if `dst` already exists (including symlinks).
    let rc = unsafe { libc::renamex_np(c_src.as_ptr(), c_dst.as_ptr(), libc::RENAME_EXCL) };
    if rc != 0 {
        let err = io::Error::last_os_error();
        if err.raw_os_error() == Some(libc::EEXIST) {
            return Err(PlatformError::AlreadyExists);
        }
        return Err(PlatformError::Io(err));
    }
    Ok(())
}

/// Exchanges two files or folders of one volume in a single step, so that at no moment one is missing.
pub fn exchange(a: &Path, b: &Path) -> Result<(), PlatformError> {
    let c_a = path_to_cstring(a)?;
    let c_b = path_to_cstring(b)?;
    // SAFETY: both paths are valid and end with a zero.
    let rc = unsafe { libc::renamex_np(c_a.as_ptr(), c_b.as_ptr(), libc::RENAME_SWAP) };
    if rc != 0 {
        return Err(PlatformError::Io(io::Error::last_os_error()));
    }
    Ok(())
}

/// The path of the program that the process runs.
pub fn program_of(process: u32) -> Option<std::path::PathBuf> {
    use std::os::unix::ffi::OsStrExt as _;

    let pid = libc::c_int::try_from(process).ok()?;
    // `PROC_PIDPATHINFO_MAXSIZE`
    let mut buf = [0u8; 4096];
    // SAFETY: `buf` is writable for the size that is passed.
    let len = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast::<libc::c_void>(), 4096) };
    let path = buf.get(..usize::try_from(len).ok()?)?;
    (!path.is_empty()).then(|| std::ffi::OsStr::from_bytes(path).into())
}

// SAFETY: the signatures of `objc/runtime.h`. `objc_msgSend` is cast to the type of each method
// before it is called, as the runtime demands.
#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const libc::c_char) -> *mut libc::c_void;
    fn sel_registerName(name: *const libc::c_char) -> *mut libc::c_void;
    fn objc_msgSend();
    fn objc_autoreleasePoolPush() -> *mut libc::c_void;
    fn objc_autoreleasePoolPop(pool: *mut libc::c_void);
}
#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {}

/// `-[NSFileManager trashItemAtURL:resultingItemURL:error:]`
pub fn move_to_trash(path: &Path) -> Result<(), PlatformError> {
    type Object = *mut libc::c_void;
    type Get = unsafe extern "C" fn(Object, Object) -> Object;
    type GetNumber = unsafe extern "C" fn(Object, Object) -> isize;
    type MakeUrl =
        unsafe extern "C" fn(Object, Object, *const libc::c_char, bool, Object) -> Object;
    type Trash = unsafe extern "C" fn(Object, Object, Object, *mut Object, *mut Object) -> bool;
    const NO_TRASH: isize = 3328; // NSFeatureUnsupportedError

    let is_dir = std::fs::symlink_metadata(path)?.is_dir();
    let file = path_to_cstring(path)?;
    let send: unsafe extern "C" fn() = objc_msgSend;
    // SAFETY: the classes and methods exist since macOS 10.8, and each cast has the signature of
    // the method that is called. Objects are used only while the pool holds them, `file` lives
    // until the end, and a null result is not used.
    let code = unsafe {
        let pool = objc_autoreleasePoolPush();
        let get: Get = std::mem::transmute(send);
        let get_number: GetNumber = std::mem::transmute(send);
        let make_url: MakeUrl = std::mem::transmute(send);
        let trash: Trash = std::mem::transmute(send);
        let manager = get(
            objc_getClass(c"NSFileManager".as_ptr()),
            sel_registerName(c"defaultManager".as_ptr()),
        );
        let url = make_url(
            objc_getClass(c"NSURL".as_ptr()),
            sel_registerName(
                c"fileURLWithFileSystemRepresentation:isDirectory:relativeToURL:".as_ptr(),
            ),
            file.as_ptr(),
            is_dir,
            std::ptr::null_mut(),
        );
        let mut error: Object = std::ptr::null_mut();
        let done = !url.is_null()
            && trash(
                manager,
                sel_registerName(c"trashItemAtURL:resultingItemURL:error:".as_ptr()),
                url,
                std::ptr::null_mut(),
                &raw mut error,
            );
        let code = if done {
            0
        } else if error.is_null() {
            -1
        } else {
            get_number(error, sel_registerName(c"code".as_ptr()))
        };
        objc_autoreleasePoolPop(pool);
        code
    };
    match code {
        0 => Ok(()),
        NO_TRASH => Err(PlatformError::Unsupported("recycle bin".to_owned())),
        code => Err(io::Error::other(format!("trashItemAtURL: error {code}")).into()),
    }
}

type CfRef = *const libc::c_void;

/// `kCFStringEncodingUTF8`
const UTF8: u32 = 0x0800_0100;
/// `kLSRolesAll`
const ALL_ROLES: u32 = u32::MAX;

// SAFETY: the signatures of `CFBase.h`, `CFString.h` and `CFURL.h`.
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(object: CfRef);
    fn CFStringCreateWithBytes(
        allocator: CfRef,
        bytes: *const u8,
        len: isize,
        encoding: u32,
        external: u8,
    ) -> CfRef;
    fn CFStringGetCString(text: CfRef, buffer: *mut libc::c_char, size: isize, encoding: u32)
    -> u8;
    fn CFURLCreateWithString(allocator: CfRef, text: CfRef, base: CfRef) -> CfRef;
    fn CFURLGetFileSystemRepresentation(
        url: CfRef,
        resolve: u8,
        buffer: *mut u8,
        size: isize,
    ) -> u8;
}
// SAFETY: the signatures of `LSInfo.h`. These are old functions, but the new ones ask the user, need
// an answer in a block, or do not exist before macOS 12.
#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    fn LSCopyDefaultHandlerForURLScheme(scheme: CfRef) -> CfRef;
    fn LSCopyDefaultRoleHandlerForContentType(content_type: CfRef, roles: u32) -> CfRef;
    fn LSCopyDefaultApplicationURLForURL(url: CfRef, roles: u32, error: *mut CfRef) -> CfRef;
    fn LSCopyDefaultApplicationURLForContentType(
        content_type: CfRef,
        roles: u32,
        error: *mut CfRef,
    ) -> CfRef;
    fn LSSetDefaultHandlerForURLScheme(scheme: CfRef, app: CfRef) -> i32;
    fn LSSetDefaultRoleHandlerForContentType(content_type: CfRef, roles: u32, app: CfRef) -> i32;
}

/// An object of Core Foundation that belongs to us.
struct Owned(CfRef);

impl Owned {
    fn new(object: CfRef) -> Option<Self> {
        // Not `then_some`: it would make the object first, and drop it with its null.
        if object.is_null() {
            None
        } else {
            Some(Self(object))
        }
    }

    fn text(text: &str) -> Option<Self> {
        let len = isize::try_from(text.len()).ok()?;
        // SAFETY: `text` has `len` bytes of UTF-8, and the call copies them.
        Self::new(unsafe { CFStringCreateWithBytes(std::ptr::null(), text.as_ptr(), len, UTF8, 0) })
    }

    /// The text of a `CFString`.
    fn read_text(&self) -> Option<String> {
        let mut buffer: [libc::c_char; 1024] = [0; 1024];
        // SAFETY: `self` is a `CFString` for all callers, and `buffer` has the size that is passed.
        let done = unsafe { CFStringGetCString(self.0, buffer.as_mut_ptr(), 1024, UTF8) };
        if done == 0 {
            return None;
        }
        // SAFETY: the call has written a text with its NUL.
        let text = unsafe { CStr::from_ptr(buffer.as_ptr()) };
        text.to_str().ok().map(str::to_owned)
    }

    /// The path of a `CFURL` for a file.
    fn read_path(&self) -> Option<std::path::PathBuf> {
        use std::os::unix::ffi::OsStrExt as _;

        let mut buffer = [0u8; 4096];
        // SAFETY: `self` is a `CFURL` for all callers, and `buffer` has the size that is passed.
        let done =
            unsafe { CFURLGetFileSystemRepresentation(self.0, 1, buffer.as_mut_ptr(), 4096) };
        let path = CStr::from_bytes_until_nul(&buffer).ok()?;
        (done != 0).then(|| std::ffi::OsStr::from_bytes(path.to_bytes()).into())
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the object is not null, and this is the only release of our reference.
        unsafe { CFRelease(self.0) };
    }
}

/// The identifier and the place of the app that opens links of this scheme, or files of this type when
/// `content_type` is not empty.
pub fn default_opener(
    scheme: &str,
    content_type: &str,
) -> Option<(String, Option<std::path::PathBuf>)> {
    let mut error: CfRef = std::ptr::null();
    // SAFETY: all arguments are valid objects for the length of each call, and what the calls return
    // under the "Copy" rule belongs to us. The error too.
    let (id, app) = unsafe {
        if content_type.is_empty() {
            let id = LSCopyDefaultHandlerForURLScheme(Owned::text(scheme)?.0);
            let link = Owned::text(&format!("{scheme}:x"))?;
            let link = Owned::new(CFURLCreateWithString(
                std::ptr::null(),
                link.0,
                std::ptr::null(),
            ))?;
            let app = LSCopyDefaultApplicationURLForURL(link.0, ALL_ROLES, &raw mut error);
            (id, app)
        } else {
            let of_type = Owned::text(content_type)?;
            let id = LSCopyDefaultRoleHandlerForContentType(of_type.0, ALL_ROLES);
            let app =
                LSCopyDefaultApplicationURLForContentType(of_type.0, ALL_ROLES, &raw mut error);
            (id, app)
        }
    };
    drop(Owned::new(error));
    let app = Owned::new(app).and_then(|app| app.read_path());
    let id = Owned::new(id).and_then(|id| id.read_text())?;
    Some((id, app))
}

/// The app with this identifier opens the links or files from now on.
pub fn set_default_opener(scheme: &str, content_type: &str, id: &str) -> Result<(), PlatformError> {
    let text = |text: &str| {
        Owned::text(text).ok_or_else(|| PlatformError::InvalidInput("not a text".to_owned()))
    };
    let app = text(id)?;
    // SAFETY: all arguments are valid objects for the length of the call.
    let status = unsafe {
        if content_type.is_empty() {
            LSSetDefaultHandlerForURLScheme(text(scheme)?.0, app.0)
        } else {
            LSSetDefaultRoleHandlerForContentType(text(content_type)?.0, ALL_ROLES, app.0)
        }
    };
    if status == 0 {
        Ok(())
    } else {
        Err(PlatformError::Unsupported(format!(
            "macOS did not take the change ({status})"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only asks. A test must not change what opens the links of this computer.
    #[test]
    fn the_system_tells_what_opens_links_and_files() {
        let (id, app) = default_opener("https", "").unwrap();
        assert!(id.contains('.'), "{id}");
        assert!(app.unwrap().is_absolute());
        let (id, app) = default_opener("", "public.plain-text").unwrap();
        assert!(id.contains('.'), "{id}");
        assert!(app.unwrap().is_absolute());
    }

    #[test]
    fn what_no_app_opens_is_no_error() {
        assert_eq!(default_opener("downdeck-nobody", ""), None);
        assert_eq!(default_opener("", "org.downdeck.nobody"), None);
    }

    #[test]
    fn two_folders_change_places() {
        let dir = std::env::temp_dir().join(format!("downdeck-exchange-{}", std::process::id()));
        let (a, b) = (dir.join("a"), dir.join("b"));
        for (folder, text) in [(&a, "one"), (&b, "two")] {
            std::fs::create_dir_all(folder).unwrap();
            std::fs::write(folder.join("file"), text).unwrap();
        }
        exchange(&a, &b).unwrap();
        assert_eq!(std::fs::read_to_string(a.join("file")).unwrap(), "two");
        assert_eq!(std::fs::read_to_string(b.join("file")).unwrap(), "one");
        assert!(exchange(&a, &dir.join("gone")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
