//! The GUI runs asInvoker. Elevation is limited to the verified installer,
//! registered APO uninstaller and fixed-path plugin copy.
use crate::settings::Options;
use sha2::{Digest, Sha256};
use std::{
    ffi::{OsStr, OsString},
    fs,
    io::{self, Write},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::MetadataExt,
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::Command,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{Com::CoTaskMemFree, Threading::*},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{GUID, w},
};
use winreg::{
    RegKey,
    enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY},
};

const MODULE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/SacredMaster4Rust.dll"));
const WPF_HASH: &str = "0968D40E263870E72B78E428CBEB1C70FBB16EB5DF369955A64D9744C765227E";
pub const WPF_MODULE: &str = "SacredMaster4.dll";
pub const RUST_MODULE: &str = "SacredMaster4Rust.dll";
pub const INSTALL_MODULE: &str = "--install-master-module";
const INSTALL_URL: &str =
    "https://downloads.sourceforge.net/project/equalizerapo/1.4.2/EqualizerAPO-x64-1.4.2.exe";
const INSTALL_HASH: &str = "7403BE7427BBE1936A40DDED082829B6E217FC4F5990FEE5CBA501F0AE055AFA";
pub const CABLE_ZIP: &str = "VBCABLE_Driver_Pack46.zip";
const CABLE_URL: &str = "https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack46.zip";
const CABLE_HASH: &str = "BC44E8974191A5A2427D6C979E2DAB08DBB09925F3F435DFA2F0BA3E45B6EB90";
pub const TITLE: &str = concat!("Sacred Equalizer ", env!("CARGO_PKG_VERSION"), " · Rust");

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(Some(0)).collect()
}
fn known(id: &GUID) -> io::Result<PathBuf> {
    let mut p = null_mut();
    unsafe {
        if SHGetKnownFolderPath(id, 0, null_mut(), &mut p) < 0 {
            return Err(io::Error::other("Windows folder unavailable"));
        }
        let mut n = 0;
        while *p.add(n) != 0 {
            n += 1;
        }
        let path = OsString::from_wide(std::slice::from_raw_parts(p, n)).into();
        CoTaskMemFree(p.cast());
        Ok(path)
    }
}
pub fn animations() -> bool {
    let mut yes = 1i32;
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut yes as *mut i32).cast(),
            0,
        );
    }
    yes != 0
}
pub fn icons() -> io::Result<Vec<u8>> {
    fs::read(known(&FOLDERID_Fonts)?.join("segmdl2.ttf"))
}

pub fn window_size() -> egui::Vec2 {
    use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
    let mut work = RECT::default();
    let size = crate::art::SIZE;
    unsafe {
        if SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0) == 0 {
            return size;
        }
        let scale = GetDpiForSystem().max(96) as f32 / 96.;
        let width = (work.right - work.left) as f32 / scale;
        let height = (work.bottom - work.top) as f32 / scale;
        size * ((width - 24.) / size.x)
            .min((height - 24.) / size.y)
            .clamp(0.25, 1.)
    }
}

pub struct Instance(HANDLE);
impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
pub fn single_instance(after_update: bool) -> Option<[Instance; 2]> {
    fn claim(name: &str) -> Option<Instance> {
        unsafe {
            let h = CreateMutexW(null(), 0, wide(name).as_ptr());
            if h.is_null() {
                return None;
            }
            let instance = Instance(h);
            (GetLastError() != ERROR_ALREADY_EXISTS).then_some(instance)
        }
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        if let Some(one) = claim(r"Local\SacredEqualizer.v1")
            && let Some(two) = claim(r"Local\SacredEqualizer.Player")
        {
            return Some([one, two]);
        }
        if !after_update || std::time::Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(80));
    }
    unsafe {
        let window = FindWindowW(null(), wide(TITLE).as_ptr());
        if !window.is_null() {
            ShowWindow(window, SW_RESTORE);
            SetForegroundWindow(window);
        } else {
            MessageBoxW(
                null_mut(),
                w!("Закройте прежнюю версию Sacred Equalizer."),
                w!("Sacred Equalizer"),
                MB_ICONINFORMATION,
            );
        }
    }
    None
}

pub fn open(target: impl AsRef<OsStr>) -> Result<(), String> {
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            w!("open"),
            wide(target).as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    if result <= 32 {
        Err(format!("Windows Shell: {result}"))
    } else {
        Ok(())
    }
}
fn run_elevated(exe: &Path, argument: &str) -> io::Result<()> {
    let exe = wide(exe);
    let args = wide(argument);
    let system = wide(known(&FOLDERID_System)?);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpFile: exe.as_ptr(),
        lpVerb: w!("runas"),
        lpParameters: args.as_ptr(),
        lpDirectory: system.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    unsafe {
        if ShellExecuteExW(&mut info) == 0 || info.hProcess.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mut exit = 0;
        let success = WaitForSingleObject(info.hProcess, INFINITE) == WAIT_OBJECT_0
            && GetExitCodeProcess(info.hProcess, &mut exit) != 0;
        CloseHandle(info.hProcess);
        if !success || exit != 0 {
            return Err(io::Error::other(format!("Setup: {exit}")));
        }
    }
    Ok(())
}
fn install_root() -> io::Result<PathBuf> {
    let key = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\EqualizerAPO")?;
    let dir: OsString = key.get_value("InstallPath")?;
    Ok(PathBuf::from(dir))
}
fn apo_uninstall_entry() -> Option<RegKey> {
    let machine = RegKey::predef(HKEY_LOCAL_MACHINE);
    [KEY_WOW64_64KEY, KEY_WOW64_32KEY]
        .into_iter()
        .find_map(|view| {
            let key = machine
                .open_subkey_with_flags(
                    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\EqualizerAPO",
                    KEY_READ | view,
                )
                .ok()?;
            let name: String = key.get_value("DisplayName").ok()?;
            name.eq_ignore_ascii_case("Equalizer APO").then_some(key)
        })
}

pub fn apo_registered() -> bool {
    apo_uninstall_entry().is_some()
}

// Only elevate a fixed path in Program Files. The registry value is a check,
// never a command to execute. Other installation layouts go through Windows.
fn checked_uninstaller(program_files: &Path, installed: &Path, command: &str) -> Option<PathBuf> {
    let root = program_files.join("EqualizerAPO");
    let exe = root.join("Uninstall.exe");
    let dll = root.join("EqualizerAPO.dll");
    let command = command.trim();
    let path = command
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(command);
    (installed == root
        && path.eq_ignore_ascii_case(exe.to_str()?)
        && ordinary(&root)
        && ordinary(&exe)
        && exe.is_file()
        && ordinary(&dll)
        && dll.is_file())
    .then_some(exe)
}

fn apo_uninstaller() -> Option<PathBuf> {
    let command: String = apo_uninstall_entry()?.get_value("UninstallString").ok()?;
    checked_uninstaller(
        &known(&FOLDERID_ProgramFiles).ok()?,
        &install_root().ok()?,
        &command,
    )
}

pub fn uninstall_apo() -> Result<(), String> {
    let Some(exe) = apo_uninstaller() else {
        return open("ms-settings:appsfeatures");
    };
    match run_elevated(&exe, "") {
        Ok(()) => Ok(()),
        Err(e) if e.raw_os_error() == Some(ERROR_CANCELLED as i32) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn device_selector() -> Result<(), String> {
    let root = install_root().map_err(|e| e.to_string())?;
    ["DeviceSelector.exe", "Configurator.exe"]
        .iter()
        .map(|n| root.join(n))
        .find(|p| p.is_file())
        .map(open)
        .unwrap_or_else(|| Err("Device Selector.exe".into()))
}
fn ordinary(p: &Path) -> bool {
    p.symlink_metadata()
        .is_ok_and(|m| m.file_attributes() & 0x400 == 0)
}
fn destination() -> io::Result<PathBuf> {
    let root = known(&FOLDERID_ProgramFiles)?.join("EqualizerAPO");
    let folder = root.join("VSTPlugins");
    if root != install_root()?
        || !ordinary(&root)
        || !ordinary(&folder)
        || !root.join("EqualizerAPO.dll").is_file()
    {
        return Err(io::Error::other(
            "Sacred Master: Equalizer APO x64 → Program Files\\EqualizerAPO\\VSTPlugins",
        ));
    }
    Ok(folder.join(RUST_MODULE))
}
fn resolve_module(rust: &Path) -> Option<&'static str> {
    // Reuse the exact released WPF effect where present. Never overwrite a
    // module used by another player or consider a namesake sufficient.
    let wpf = rust.with_file_name(WPF_MODULE);
    if ordinary(&wpf)
        && wpf.metadata().is_ok_and(|m| m.len() == 132096)
        && verify_download(&wpf, WPF_HASH).is_ok()
    {
        return Some(WPF_MODULE);
    }
    (ordinary(rust)
        && rust
            .metadata()
            .is_ok_and(|m| m.len() == MODULE.len() as u64)
        && fs::read(rust).is_ok_and(|d| d == MODULE))
    .then_some(RUST_MODULE)
}
pub fn installed_module() -> Option<&'static str> {
    resolve_module(&destination().ok()?)
}
pub fn module_ready() -> bool {
    installed_module().is_some()
}
pub fn install_module() -> io::Result<()> {
    let path = destination()?;
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    tmp.write_all(MODULE)?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(path)?;
    Ok(())
}
pub fn enable_module(opts: Options) -> Result<(), String> {
    if module_ready() {
        return Ok(());
    }
    if destination().map_err(|e| e.to_string())?.exists() {
        return Err(opts.t("В VSTPlugins уже есть другой SacredMaster4.dll. Проверьте файл и переместите его перед повторной установкой.").replace(WPF_MODULE, RUST_MODULE));
    }
    std::env::current_exe()
        .and_then(|exe| run_elevated(&exe, INSTALL_MODULE))
        .map_err(|e| e.to_string())?;
    if module_ready() {
        Ok(())
    } else {
        Err(opts
            .t("Модуль Sacred Master недоступен. Подключите его заново или отключите усилитель.")
            .into())
    }
}

pub fn install_apo() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("EqualizerAPO-x64-1.4.2.exe");
    download(&file, INSTALL_URL)?;
    // Keep the verified file open without write/delete sharing through launch.
    let _guard = verify_download(&file, INSTALL_HASH)?;
    run_elevated(&file, "")
}

// Save an unmodified, separately licensed archive. The user decides whether
// to extract and run VB-Audio's installer, independently of Sacred setup.
pub fn download_cable(path: &Path) -> io::Result<()> {
    if path
        .extension()
        .is_none_or(|s| !s.eq_ignore_ascii_case("zip"))
    {
        return Err(io::Error::other("VBCABLE: .zip"));
    }
    let temp = tempfile::NamedTempFile::new_in(
        path.parent()
            .ok_or_else(|| io::Error::other("VBCABLE: path"))?,
    )?
    .into_temp_path();
    download(&temp, CABLE_URL)?;
    drop(verify_download(&temp, CABLE_HASH)?);
    temp.persist_noclobber(path)?;
    Ok(())
}

fn download(file: &Path, url: &str) -> io::Result<()> {
    fetch(file, url, 13000000, 120)
}
pub fn fetch(file: &Path, url: &str, limit: u64, seconds: u32) -> io::Result<()> {
    let status = Command::new(known(&FOLDERID_System)?.join("curl.exe"))
        .creation_flags(CREATE_NO_WINDOW)
        .args([
            "-q",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-time",
            &seconds.to_string(),
            "--max-filesize",
            &limit.to_string(),
            "-fsSL",
            url,
            "-o",
        ])
        .arg(file)
        .status()?;
    if !status.success() {
        return Err(io::Error::other(format!("curl {status}: {url}")));
    }
    Ok(())
}
pub fn verify_download(file: &Path, expected: &str) -> io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    let mut input = fs::OpenOptions::new().read(true).share_mode(1).open(file)?;
    let mut hash = Sha256::new();
    io::copy(&mut input, &mut hash)?;
    if format!("{:X}", hash.finalize()) != expected {
        return Err(io::Error::other("SHA-256 mismatch"));
    }
    Ok(input)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rust_effect_never_replaces_or_accepts_a_foreign_dll() {
        let dir = tempfile::tempdir().unwrap();
        let wpf = dir.path().join(WPF_MODULE);
        let rust = dir.path().join(RUST_MODULE);
        fs::write(&wpf, vec![0; 132096]).unwrap();
        fs::write(&rust, vec![0; MODULE.len()]).unwrap();
        assert_eq!(resolve_module(&rust), None);
        fs::write(&rust, MODULE).unwrap();
        assert_eq!(resolve_module(&rust), Some(RUST_MODULE));
        assert_eq!(fs::read(&wpf).unwrap(), vec![0; 132096]);
    }

    #[test]
    fn uninstall_apo_only_accepts_registered_standard_executable() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("Program Files");
        let root = base.join("EqualizerAPO");
        fs::create_dir_all(&root).unwrap();
        let exe = root.join("Uninstall.exe");
        let quoted = format!("\"{}\"", exe.display());
        assert!(checked_uninstaller(&base, &root, &quoted).is_none());
        fs::write(&exe, []).unwrap();
        assert!(checked_uninstaller(&base, &root, &quoted).is_none());
        fs::write(root.join("EqualizerAPO.dll"), []).unwrap();
        assert_eq!(
            checked_uninstaller(&base, &root, &quoted).as_ref(),
            Some(&exe)
        );
        assert_eq!(
            checked_uninstaller(&base, &root, exe.to_str().unwrap()).as_ref(),
            Some(&exe)
        );
        assert!(checked_uninstaller(&base, &root, &format!("{quoted} /S")).is_none());
        assert!(checked_uninstaller(&base, &root, "Uninstall.exe").is_none());
        assert!(checked_uninstaller(&base, temp.path(), &quoted).is_none());
    }
    #[test]
    fn truncated_driver_archive_is_rejected() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join(CABLE_ZIP);
        fs::write(&file, b"PK").unwrap();
        assert!(verify_download(&file, CABLE_HASH).is_err());
    }
    #[test]
    #[ignore = "Downloads the official archive to a temporary directory, never runs it"]
    fn official_vb_package() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join(CABLE_ZIP);
        download_cable(&file).unwrap();
        assert_eq!(fs::metadata(&file).unwrap().len(), 1324680);
    }
}
