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
    FILE_GENERIC_READ, FILE_RENAME_INFO, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_WRITE_ATTRIBUTES,
    FileRenameInfoEx, GetFileInformationByHandle, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    ReplaceFileW, SetFileInformationByHandle, WRITE_DAC,
};

#[derive(Clone, Copy)]
pub(super) enum Retry {
    Normal,
    // Do not keep an active edit in a sleep loop while the user is pressing
    // power. The UI can retry its latest request on a subsequent frame.
    Interactive,
    Bypass,
}

pub(super) const BUSY: &str = "Профиль APO занят. Повторите попытку.";

fn retry<T>(
    path: &Path,
    mode: Retry,
    mut action: impl FnMut() -> io::Result<T>,
) -> Result<T, String> {
    let attempts = match mode {
        Retry::Interactive => 0,
        Retry::Normal => 5,
        Retry::Bypass => 10,
    };
    for attempt in 0.. {
        match action() {
            Ok(value) => return Ok(value),
            Err(e) if matches!(e.raw_os_error(), Some(32 | 33)) => {
                if attempt >= attempts {
                    return Err(BUSY.into());
                }
                thread::sleep(Duration::from_millis((10 << attempt).min(300)));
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
    open_checked(path, replacing, 0)
}

fn open_checked(path: &Path, replacing: bool, extra: u32) -> io::Result<Option<(File, Vec<u8>)>> {
    let mut options = OpenOptions::new();
    options
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    if replacing {
        options
            .access_mode(FILE_GENERIC_READ | DELETE)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE);
    } else if extra != 0 {
        options.access_mode(FILE_GENERIC_READ | extra);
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

pub(super) fn notify(path: &Path, expected: &[u8]) -> Result<(), String> {
    retry(path, Retry::Bypass, || {
        match open_checked(path, false, FILE_WRITE_ATTRIBUTES)? {
            Some((file, bytes)) if bytes == expected => file.set_modified(SystemTime::now()),
            _ => Err(io::Error::other(
                "Файл изменился. Проверьте подключение заново.",
            )),
        }
    })
}

pub(super) fn repair_handle(path: &Path, expected: &[u8]) -> Result<File, String> {
    retry(path, Retry::Normal, || {
        match open_checked(path, false, WRITE_DAC | FILE_WRITE_ATTRIBUTES)? {
            Some((file, data)) if data == expected => Ok(file),
            _ => Err(io::Error::other(
                "Файл изменился. Проверьте подключение заново.",
            )),
        }
    })
}

fn publish_profile(original: &File, staged: &File, path: &Path) -> io::Result<()> {
    super::access::copy(original, staged)?;
    let name = wide(path);
    let len = size_of::<FILE_RENAME_INFO>() + name.len() * 2;
    let mut storage = vec![0usize; len.div_ceil(size_of::<usize>())];
    let info = storage.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    // NTFS: replace while retaining our verification handle on the old file.
    // No copy fallback, no second lookup of the staged file, no ~RF*.TMP.
    unsafe {
        (*info).Anonymous.Flags = 1 | 2; // REPLACE_IF_EXISTS | POSIX_SEMANTICS
        (*info).FileNameLength = ((name.len() - 1) * 2) as u32;
        let start = storage
            .as_mut_ptr()
            .cast::<u8>()
            .add(std::mem::offset_of!(FILE_RENAME_INFO, FileName));
        std::ptr::copy_nonoverlapping(name.as_ptr(), start.cast(), name.len());
        if SetFileInformationByHandle(
            staged.as_raw_handle(),
            FileRenameInfoEx,
            info.cast(),
            len as u32,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

pub(super) fn read(path: &Path) -> Result<Option<Vec<u8>>, String> {
    retry(path, Retry::Normal, || {
        Ok(open(path, false)?.map(|(_, bytes)| bytes))
    })
}

pub(super) fn verify(
    path: &Path,
    expected: Option<&[u8]>,
    replacing: bool,
) -> Result<Option<File>, String> {
    verify_with(path, expected, replacing, Retry::Normal)
}

pub(super) fn verify_with(
    path: &Path,
    expected: Option<&[u8]>,
    replacing: bool,
    mode: Retry,
) -> Result<Option<File>, String> {
    retry(path, mode, || match (open(path, replacing)?, expected) {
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
    write_with(path, expected, data, Retry::Normal)
}

pub(super) fn write_with(
    path: &Path,
    expected: Option<&[u8]>,
    data: &[u8],
    mode: Retry,
) -> Result<(), String> {
    // Even creating a temporary file can notify APO. Check for stale edits
    // before staging, then check again right before publishing.
    verify_with(path, expected, false, mode)?;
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
    let outside = staged.0.parent() != path.parent();
    // Each attempt re-reads the expected old file. On first creation the move
    // must fail if another writer won the race. ReplaceFile preserves the ACL.
    retry(path, mode, || {
        let existing = open(path, true)?;
        if existing.as_ref().map(|(_, bytes)| bytes.as_slice()) != expected {
            return Err(io::Error::other(
                "Файл изменился. Проверьте подключение заново.",
            ));
        }
        let staged_bytes = open_checked(
            &staged.0,
            false,
            if outside { DELETE | WRITE_DAC } else { 0 },
        );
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
        if outside && let Some((old, _)) = &existing {
            let (file, _) = staged_bytes?.ok_or(io::ErrorKind::NotFound)?;
            return publish_profile(old, &file, path);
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
