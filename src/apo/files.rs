//! Stage on the same volume and publish a complete file in one rename.
//! Hold the other file open without write/delete sharing during each commit.
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
    ptr::null,
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_GENERIC_READ, FILE_SHARE_DELETE, FILE_SHARE_READ, GetFileInformationByHandle,
    MOVEFILE_WRITE_THROUGH, MoveFileExW, ReplaceFileW,
};

fn retry<T>(path: &Path, mut action: impl FnMut() -> io::Result<T>) -> Result<T, String> {
    for attempt in 0.. {
        match action() {
            Ok(value) => return Ok(value),
            Err(e) if attempt < 5 && matches!(e.raw_os_error(), Some(32 | 33)) => {
                thread::sleep(Duration::from_millis(10 << attempt));
            }
            Err(e) => return Err(format!("{}: {e}", path.display())),
        }
    }
    unreachable!()
}

pub(super) fn directory(dir: &Path) -> Result<PathBuf, String> {
    let dir = std::path::absolute(dir).map_err(|e| e.to_string())?;
    for parent in dir.ancestors() {
        let meta = parent.symlink_metadata().map_err(|e| e.to_string())?;
        if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(format!("Небезопасный путь: {}", parent.display()));
        }
    }
    Ok(dir)
}

fn open(path: &Path, replacing: bool) -> io::Result<Option<(File, Vec<u8>)>> {
    let mut options = OpenOptions::new();
    options
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    if replacing {
        options
            .access_mode(FILE_GENERIC_READ | DELETE)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE);
    }
    let mut file = match options.open(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        result => result?,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file owns the live handle; info points to initialized writable storage.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let meta = file.metadata()?;
    if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || !meta.is_file()
        || info.nNumberOfLinks != 1
    {
        return Err(io::Error::other("Ожидается обычный файл без ссылок."));
    }
    if replacing && meta.permissions().readonly() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let max = if path.ends_with(super::PROFILE) {
        4096
    } else {
        16 << 20
    };
    if meta.len() > max {
        return Err(io::Error::other("Слишком большой файл."));
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(Some((file, bytes)))
}

pub(super) fn read(path: &Path) -> Result<Option<Vec<u8>>, String> {
    retry(path, || Ok(open(path, false)?.map(|(_, bytes)| bytes)))
}

pub(super) fn verify(
    path: &Path,
    expected: Option<&[u8]>,
    replacing: bool,
) -> Result<Option<File>, String> {
    retry(path, || match (open(path, replacing)?, expected) {
        (Some((file, bytes)), Some(expected)) if bytes == expected => Ok(Some(file)),
        (None, None) => Ok(None),
        _ => Err(io::Error::other(
            "Файл изменился. Проверьте подключение заново.",
        )),
    })
}

struct Staged(PathBuf);
impl Drop for Staged {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = fs::remove_file(&self.0);
        }
    }
}

fn stage(path: &Path, data: &[u8], extension: &str) -> Result<Staged, String> {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let counter = SERIAL.fetch_add(1, Ordering::Relaxed);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let name = format!(
        "txt.SacredEqualizer.{now}.{}.{counter}.{extension}",
        std::process::id()
    );
    let temporary = path.with_extension(name);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(&temporary)
        .map_err(|e| format!("{}: {e}", temporary.display()))?;
    let staged = Staged(temporary);
    let result = file.write_all(data).and_then(|_| file.sync_all());
    drop(file);
    result.map_err(|e| e.to_string())?;
    Ok(staged)
}

pub(super) fn backup(path: &Path, data: &[u8]) -> Result<(), String> {
    let mut copy = stage(path, data, "bak")?;
    copy.0.clear();
    Ok(())
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

pub(super) fn write(path: &Path, expected: Option<&[u8]>, data: &[u8]) -> Result<(), String> {
    // Even creating a temporary file can notify APO. Check for stale edits
    // before staging, then check again right before publishing.
    verify(path, expected, false)?;
    if expected == Some(data) {
        return Ok(());
    }
    // The APO watches every file under config, including .tmp. Keep the
    // preparation of frequent filter changes out of that tree. The first
    // creation must inherit the config folder's ACL, not our temp ACL.
    let temp = std::env::temp_dir();
    let spare = if expected.is_some()
        && path.ends_with(super::PROFILE)
        && temp.components().next() == path.components().next()
        && !temp.starts_with(path.parent().unwrap())
        && directory(&temp).is_ok()
    {
        stage(&temp.join(super::PROFILE), data, "tmp").ok()
    } else {
        None
    };
    let mut staged = match spare {
        Some(s) => s,
        None => stage(path, data, "tmp")?,
    };
    let src = wide(&staged.0);
    let dst = wide(path);
    // Each attempt re-reads the expected old file. On first creation the move
    // must fail if another writer won the race. ReplaceFile preserves the ACL.
    retry(path, || {
        let existing = open(path, true)?;
        if existing.as_ref().map(|(_, bytes)| bytes.as_slice()) != expected {
            return Err(io::Error::other(
                "Файл изменился. Проверьте подключение заново.",
            ));
        }
        let staged_bytes = open(&staged.0, false);
        if !matches!(staged_bytes, Ok(Some((_, ref bytes))) if bytes == data) {
            if let Err(e) = staged_bytes
                && matches!(e.raw_os_error(), Some(32 | 33))
            {
                return Err(e);
            }
            // Do not delete a file another writer might now own.
            staged.0.clear();
            return Err(io::Error::other("Временный файл изменился."));
        }
        drop(staged_bytes);
        // SAFETY: both paths are NUL-terminated UTF-16 and remain live for the call.
        let ok = unsafe {
            if existing.is_some() {
                ReplaceFileW(dst.as_ptr(), src.as_ptr(), null(), 0, null(), null())
            } else {
                MoveFileExW(src.as_ptr(), dst.as_ptr(), MOVEFILE_WRITE_THROUGH)
            }
        };
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    })?;
    staged.0.clear();
    Ok(())
}
