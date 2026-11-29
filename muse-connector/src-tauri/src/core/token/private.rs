//! Unix credentials use a private profile directory and fd-relative replacement.
use std::ffi::{CString, OsStr};
use std::fs::{DirBuilder, File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

fn denied() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "unsafe credential owner, type or permissions",
    )
}

fn secure(file: &File, mode: u32) -> io::Result<()> {
    let metadata = file.metadata()?;
    if metadata.uid() != unsafe { libc::geteuid() }
        || (mode == 0o700 && !metadata.is_dir())
        || (mode == 0o600 && (!metadata.is_file() || metadata.nlink() != 1))
    {
        return Err(denied());
    }
    if metadata.mode() & 0o7777 != mode {
        file.set_permissions(std::fs::Permissions::from_mode(mode))?;
    }
    // Darwin ACL entries can grant access independently of the POSIX mode.
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn acl_get_fd_np(fd: libc::c_int, kind: libc::c_int) -> *mut libc::c_void;
            fn acl_init(count: libc::c_int) -> *mut libc::c_void;
            fn acl_set_fd_np(
                fd: libc::c_int,
                acl: *mut libc::c_void,
                kind: libc::c_int,
            ) -> libc::c_int;
            fn acl_free(acl: *mut libc::c_void) -> libc::c_int;
        }
        const ACL_TYPE_EXTENDED: libc::c_int = 0x100;
        unsafe {
            let existing = acl_get_fd_np(file.as_raw_fd(), ACL_TYPE_EXTENDED);
            if !existing.is_null() {
                acl_free(existing);
                let empty = acl_init(0);
                if empty.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let result = acl_set_fd_np(file.as_raw_fd(), empty, ACL_TYPE_EXTENDED);
                let error = io::Error::last_os_error();
                acl_free(empty);
                if result < 0 {
                    return Err(error);
                }
            } else {
                let error = io::Error::last_os_error();
                // ENOENT: no extended ACL attached; ENOTSUP/EOPNOTSUPP: filesystem does not support ACLs.
                let ignorable = error.raw_os_error().is_some_and(|code| {
                    code == libc::ENOENT || code == libc::ENOTSUP || code == libc::EOPNOTSUPP
                });
                if !ignorable {
                    return Err(error);
                }
            }
        }
    }
    if file.metadata()?.mode() & 0o7777 != mode {
        return Err(denied());
    }
    Ok(())
}

pub(super) fn directory(path: &Path, create: bool) -> io::Result<File> {
    if path.file_name().is_none() {
        return Err(denied());
    }
    if create {
        let parent = path.parent().ok_or_else(denied)?;
        std::fs::create_dir_all(parent)?;
        match DirBuilder::new().mode(0o700).create(path) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
            result => result?,
        }
    }
    let dir = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(path)?;
    let canonical = path.canonicalize()?;
    if [dirs::home_dir(), Some(std::env::temp_dir())]
        .into_iter()
        .flatten()
        .any(|p| p.canonicalize().ok().as_ref() == Some(&canonical))
    {
        return Err(denied());
    }
    // A caller-supplied development directory may also be used by other software.
    if std::env::var_os("MUSE_CONNECTOR_DEV_HOME")
        .and_then(|p| Path::new(&p).canonicalize().ok())
        .as_ref()
        == Some(&canonical)
        && dir.metadata()?.mode() & 0o077 != 0
    {
        return Err(denied());
    }
    secure(&dir, 0o700)?;
    Ok(dir)
}

fn filename(name: &OsStr) -> io::Result<CString> {
    CString::new(name.as_bytes()).map_err(io::Error::other)
}

fn open_at(dir: &File, name: &CString, flags: libc::c_int) -> io::Result<File> {
    let fd = unsafe {
        libc::openat(
            dir.as_raw_fd(),
            name.as_ptr(),
            flags | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK,
            0o600 as libc::c_uint,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { File::from_raw_fd(fd) })
}

pub(super) fn open(path: &Path) -> io::Result<File> {
    let dir = directory(path.parent().ok_or_else(denied)?, false)?;
    let file = open_at(
        &dir,
        &filename(path.file_name().ok_or_else(denied)?)?,
        libc::O_RDONLY,
    )?;
    secure(&file, 0o600)?;
    Ok(file)
}

pub(super) fn save(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = directory(path.parent().ok_or_else(denied)?, true)?;
    let name = filename(path.file_name().ok_or_else(denied)?)?;
    match open_at(&dir, &name, libc::O_RDONLY) {
        Ok(file) => secure(&file, 0o600)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e),
    }
    let temp = CString::new(format!(".muse-{}.tmp", super::generate())).unwrap();
    let mut file = open_at(&dir, &temp, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL)?;
    let fd = dir.as_raw_fd();
    let result = (|| {
        secure(&file, 0o600)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        if unsafe { libc::renameat(fd, temp.as_ptr(), fd, name.as_ptr()) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    })();
    if result.is_err() {
        unsafe {
            libc::unlinkat(fd, temp.as_ptr(), 0);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migration_rotation_and_link_rejection() {
        let dir =
            std::env::temp_dir().join(format!("muse-private-{}", crate::core::token::generate()));
        std::fs::create_dir(&dir).unwrap();
        for name in ["token", "agent-token"] {
            let path = dir.join(name);
            std::fs::write(&path, b"original").unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert_eq!(crate::core::token::load(&path).unwrap(), "original");
            assert_eq!(path.metadata().unwrap().mode() & 0o777, 0o600);
            save(&path, b"rotated").unwrap();
            assert_eq!(path.metadata().unwrap().mode() & 0o777, 0o600);
            let link = dir.join("link");
            std::os::unix::fs::symlink(&path, &link).unwrap();
            assert!(open(&link).is_err());
            assert!(save(&link, b"other").is_err());
            std::fs::remove_file(link).unwrap();
            assert_eq!(std::fs::read(path).unwrap(), b"rotated");
        }
        assert_eq!(dir.metadata().unwrap().mode() & 0o777, 0o700);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
