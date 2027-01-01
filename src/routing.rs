//! Per-application render preferences, as used by the Windows volume mixer.
//! The optional WinRT API varies by Windows build. Query the two known IIDs
//! and fall back to the mixer if unavailable. Never change system defaults.
use std::{ffi::c_void, mem::ManuallyDrop, path::Path};
use windows::{
    Win32::{
        Foundation::{CloseHandle, PROPERTYKEY},
        Media::Audio::*,
        System::{
            Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ},
            Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW,
            },
            WinRT::{RO_INIT_SINGLETHREADED, RoGetActivationFactory, RoInitialize, RoUninitialize},
        },
    },
    core::{
        GUID, HRESULT, HSTRING, IInspectable_Vtbl, IUnknown, Interface, PWSTR, Result as WinResult,
    },
};

const FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};
const RENDER_SUFFIX: &str = "#{e6327cad-dcec-4949-ae8a-991e976a79d2}";

struct Apartment;
impl Apartment {
    fn init() -> WinResult<Self> {
        unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
        }
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioApp {
    pid: u32,
    path: String,
    active: bool,
}
impl AudioApp {
    pub fn path(&self) -> &str {
        &self.path
    }
    pub fn offline(path: &str) -> Self {
        Self {
            pid: 0,
            path: path.to_owned(),
            active: false,
        }
    }
    pub fn name(&self) -> &str {
        let name = Path::new(&self.path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&self.path);
        if self.yandex_music() {
            "Яндекс Музыка"
        } else {
            name
        }
    }
    pub fn yandex_music(&self) -> bool {
        let path = self.path.to_lowercase().replace([' ', '-', '_', '.'], "");
        path.contains("yandexmusic")
            || path.contains("яндексмузык")
            || path.ends_with("\\ymusicexe")
    }
    pub fn same_program(&self, other: &Self) -> bool {
        self.path.eq_ignore_ascii_case(&other.path)
    }
    fn resolve(&self) -> Option<u32> {
        if process_path(self.pid).is_some_and(|s| s.eq_ignore_ascii_case(&self.path)) {
            return Some(self.pid);
        }
        // Electron can recreate its audio process during a device change.
        sessions()
            .ok()?
            .into_iter()
            .find(|a| self.same_program(a))
            .map(|a| a.pid)
    }
}

fn process_path(pid: u32) -> Option<String> {
    let mut buf = vec![0u16; 32768];
    let mut len = buf.len() as u32;
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(process);
        result.ok()?;
    }
    String::from_utf16(&buf[..len as usize]).ok()
}

fn endpoints() -> WinResult<Vec<IMMDevice>> {
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let list = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        Ok((0..list.GetCount()?)
            .filter_map(|i| list.Item(i).ok())
            .collect())
    }
}

/// The system default can differ from a particular app's preferred endpoint.
/// No session, audio client or capture stream is created for this query.
pub fn default_render() -> WinResult<(String, String)> {
    let _com = Apartment::init()?;
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        render_info(&device)
    }
}

fn render_info(device: &IMMDevice) -> WinResult<(String, String)> {
    unsafe {
        let raw = device.GetId()?;
        let id = raw.to_string();
        CoTaskMemFree(Some(raw.0.cast()));
        let name = device
            .OpenPropertyStore(STGM_READ)
            .and_then(|store| store.GetValue(&FRIENDLY_NAME))
            .map(|value| value.to_string())
            .unwrap_or_default();
        Ok((id?, name))
    }
}

pub fn render_list() -> WinResult<Vec<(String, String)>> {
    let _com = Apartment::init()?;
    Ok(endpoints()?
        .iter()
        .filter_map(|d| render_info(d).ok())
        .collect())
}

pub fn sessions() -> WinResult<Vec<AudioApp>> {
    let _com = Apartment::init()?;
    let mut apps = Vec::new();
    for device in endpoints()? {
        unsafe {
            let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                continue;
            };
            let Ok(list) = manager.GetSessionEnumerator() else {
                continue;
            };
            for i in 0..list.GetCount().unwrap_or_default() {
                let Ok(session) = list.GetSession(i) else {
                    continue;
                };
                let Ok(state) = session.GetState() else {
                    continue;
                };
                if state == AudioSessionStateExpired {
                    continue;
                }
                let Ok(pid) = session
                    .cast::<IAudioSessionControl2>()
                    .and_then(|s| s.GetProcessId())
                else {
                    continue;
                };
                if pid == 0 || pid == std::process::id() {
                    continue;
                }
                if let Some(path) = process_path(pid) {
                    apps.push(AudioApp {
                        pid,
                        path,
                        active: state == AudioSessionStateActive,
                    });
                }
            }
        }
    }
    apps.sort_by_key(|a| (!a.yandex_music(), !a.active, a.name().to_lowercase()));
    let mut seen = std::collections::HashSet::new();
    apps.retain(|a| seen.insert(a.path.to_lowercase()));
    Ok(apps)
}

#[cfg(test)]
fn device_path(name: &str) -> Option<String> {
    let mut matches = endpoints().ok()?.into_iter().filter_map(|device| unsafe {
        let label = device
            .OpenPropertyStore(STGM_READ)
            .ok()?
            .GetValue(&FRIENDLY_NAME)
            .ok()?
            .to_string();
        if label != name {
            return None;
        }
        let raw = device.GetId().ok()?;
        let id = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0.cast()));
        Some(format!(r"\\?\SWD#MMDEVAPI#{}{RENDER_SUFFIX}", id?))
    });
    let only = matches.next()?;
    matches.next().is_none().then_some(only)
}

pub const BUSY: &str =
    "Нужен отдельный кабель. Он занят, выбран по умолчанию или недоступен для проверки.";
pub const NO_APPS: &str = "Выберите хотя бы одно запущенное приложение.";
pub const UNAVAILABLE: &str =
    "Не удалось переключить приложения. Проверьте выходы в микшере Windows.";

// An endpoint loopback is a mix. Never deliberately send an unrelated session
// through the EQ, even if the user later sets the cable as a Windows default.
pub fn check_cable(id: &str, allowed: &[AudioApp]) -> Result<(), String> {
    let check = || -> WinResult<bool> {
        let _com = Apartment::init()?;
        unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            for role in [eConsole, eMultimedia, eCommunications] {
                let default = devices.GetDefaultAudioEndpoint(eRender, role)?;
                if render_info(&default)?.0.eq_ignore_ascii_case(id) {
                    return Ok(false);
                }
            }
            let device = devices.GetDevice(&HSTRING::from(id))?;
            if device.GetState()? != DEVICE_STATE_ACTIVE {
                return Ok(false);
            }
            let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
            let list = manager.GetSessionEnumerator()?;
            for i in 0..list.GetCount()? {
                let session = list.GetSession(i)?;
                if session.GetState()? != AudioSessionStateActive {
                    continue;
                }
                let pid = session.cast::<IAudioSessionControl2>()?.GetProcessId()?;
                if pid == std::process::id() {
                    continue;
                } // our loopback client
                if !allowed_session(allowed, process_path(pid).as_deref()) {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    };
    if matches!(check(), Ok(true)) {
        Ok(())
    } else {
        Err(BUSY.into())
    }
}

fn allowed_session(allowed: &[AudioApp], path: Option<&str>) -> bool {
    path.is_some_and(|p| allowed.iter().any(|a| a.path.eq_ignore_ascii_case(p)))
}

// IAudioPolicyConfigFactory ABI, including the 19 methods preceding the two
// render preference methods (see EarTrumpet/Interop/MMDeviceAPI for the IIDs).
#[repr(C)]
struct PolicyVTable {
    base: IInspectable_Vtbl,
    reserved: [usize; 19],
    set: unsafe extern "system" fn(
        *mut c_void,
        u32,
        EDataFlow,
        ERole,
        ManuallyDrop<HSTRING>,
    ) -> HRESULT,
    get: unsafe extern "system" fn(*mut c_void, u32, EDataFlow, ERole, *mut HSTRING) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone)]
struct Modern(IUnknown);
#[repr(transparent)]
#[derive(Clone)]
struct Legacy(IUnknown);
// Both factory versions are IInspectable and share the layout above.
unsafe impl Interface for Modern {
    type Vtable = PolicyVTable;
    const IID: GUID = GUID::from_u128(0xab3d4648_e242_459f_b02f_541c70306324);
}
unsafe impl Interface for Legacy {
    type Vtable = PolicyVTable;
    const IID: GUID = GUID::from_u128(0x2a59116d_6c4f_45e0_a74f_707e3fef9258);
}
struct Policy {
    factory: IUnknown,
    pid: u32,
    _com: Apartment,
}
impl Policy {
    fn open(pid: u32) -> WinResult<Self> {
        let com = Apartment::init()?;
        let name = HSTRING::from("Windows.Media.Internal.AudioPolicyConfig");
        let factory = unsafe {
            RoGetActivationFactory::<Modern>(&name)
                .map(|v| v.0)
                .or_else(|_| RoGetActivationFactory::<Legacy>(&name).map(|v| v.0))?
        };
        Ok(Self {
            factory,
            pid,
            _com: com,
        })
    }
}
trait Preference {
    fn read(&self, role: ERole) -> WinResult<String>;
    fn write(&self, role: ERole, id: &str) -> WinResult<()>;
}
impl Preference for Policy {
    fn read(&self, role: ERole) -> WinResult<String> {
        let mut result = HSTRING::new();
        // The owned interface pointer is the queried factory, never a QI for IUnknown.
        let hr = unsafe {
            (self.factory.assume_vtable::<Modern>().get)(
                self.factory.as_raw(),
                self.pid,
                eRender,
                role,
                &mut result,
            )
        };
        if hr == HRESULT::from_win32(1168) {
            return Ok(String::new());
        } // ERROR_NOT_FOUND: no override
        hr.ok()?;
        Ok(result.to_string_lossy())
    }
    fn write(&self, role: ERole, id: &str) -> WinResult<()> {
        let raw = HSTRING::from(id);
        // WinRT borrows this HSTRING for the call. Empty restores Windows' default.
        unsafe {
            let borrowed = ManuallyDrop::new(std::ptr::read(&raw));
            let hr = (self.factory.assume_vtable::<Modern>().set)(
                self.factory.as_raw(),
                self.pid,
                eRender,
                role,
                borrowed,
            );
            hr.ok()
        }
    }
}

const ROLES: [ERole; 2] = [eMultimedia, eConsole];
struct Saved {
    previous: [String; 2],
    target: String,
}
impl Saved {
    fn snapshot(policy: &impl Preference, target: String) -> WinResult<Self> {
        Ok(Self {
            previous: [policy.read(ROLES[0])?, policy.read(ROLES[1])?],
            target,
        })
    }
    fn apply(&self, policy: &impl Preference) -> WinResult<()> {
        // Abort on a mixer change made since the group was prepared.
        for (role, old) in ROLES.into_iter().zip(&self.previous) {
            if !policy.read(role)?.eq_ignore_ascii_case(old) {
                return Err(windows::Win32::Foundation::E_FAIL.into());
            }
        }
        for (role, old) in ROLES.into_iter().zip(&self.previous) {
            if !old.eq_ignore_ascii_case(&self.target) {
                policy.write(role, &self.target)?;
            }
        }
        for role in ROLES {
            if !policy.read(role)?.eq_ignore_ascii_case(&self.target) {
                return Err(windows::Win32::Foundation::E_FAIL.into());
            }
        }
        Ok(())
    }
    fn restore(&self, policy: &impl Preference) -> WinResult<()> {
        // Respect manual changes in the mixer made while this route was running.
        let current = [policy.read(ROLES[0])?, policy.read(ROLES[1])?];
        for ((role, old), now) in ROLES.into_iter().zip(&self.previous).zip(current) {
            if now.eq_ignore_ascii_case(&self.target) && !now.eq_ignore_ascii_case(old) {
                policy.write(role, old)?;
                if !policy.read(role)?.eq_ignore_ascii_case(old) {
                    return Err(windows::Win32::Foundation::E_FAIL.into());
                }
            }
        }
        Ok(())
    }
}

pub struct Route {
    app: AudioApp,
    saved: Saved,
}
impl Route {
    fn restore(&self) -> Result<(), String> {
        let manual = "Верните обычный выход в микшере Windows.";
        let pid = self
            .app
            .resolve()
            .ok_or("Снова откройте приложение, включите трек и нажмите «Повторить».")?;
        let policy = Policy::open(pid).map_err(|_| manual)?;
        self.saved.restore(&policy).map_err(|_| manual.into())
    }
}

pub struct Routes {
    pub apps: Vec<AudioApp>,
    pending: Vec<Route>,
}

// Snapshot the whole group before the first write. If even one write or
// readback fails, include the partially changed app in the rollback.
fn connect_group<P: Preference>(
    apps: &[AudioApp],
    target: &str,
    mut open: impl FnMut(&AudioApp) -> Option<P>,
) -> Result<Routes, Routes> {
    let mut routes = Routes {
        apps: apps.to_vec(),
        pending: Vec::new(),
    };
    let mut prepared = Vec::new();
    if apps.is_empty() {
        return Err(routes);
    }
    for (i, app) in apps.iter().enumerate() {
        if apps[..i].iter().any(|a| a.same_program(app)) {
            return Err(routes);
        }
        let Some(policy) = open(app) else {
            return Err(routes);
        };
        let Ok(saved) = Saved::snapshot(&policy, target.into()) else {
            return Err(routes);
        };
        if saved
            .previous
            .iter()
            .any(|s| s.eq_ignore_ascii_case(target))
        {
            return Err(routes);
        }
        prepared.push((
            Route {
                app: app.clone(),
                saved,
            },
            policy,
        ));
    }
    for (i, (route, policy)) in prepared.iter().enumerate() {
        if route.saved.apply(policy).is_err() {
            for (r, p) in prepared.into_iter().take(i + 1).rev() {
                if r.saved.restore(&p).is_err() {
                    routes.pending.push(r);
                }
            }
            return Err(routes);
        }
    }
    routes.pending = prepared.into_iter().map(|(r, _)| r).collect();
    Ok(routes)
}

impl Routes {
    pub fn connect(apps: &[AudioApp], id: &str) -> Result<Self, Self> {
        let target = format!(r"\\?\SWD#MMDEVAPI#{id}{RENDER_SUFFIX}");
        connect_group(apps, &target, |app| Policy::open(app.resolve()?).ok())
    }
    pub fn pending(&self) -> bool {
        !self.pending.is_empty()
    }
    pub fn restore(&mut self) -> Result<(), String> {
        let mut error = None;
        self.pending.retain(|route| match route.restore() {
            Ok(()) => false,
            Err(e) => {
                error = Some(e);
                true
            }
        });
        error.map_or(Ok(()), Err)
    }
    pub fn pending_names(&self) -> String {
        self.pending
            .iter()
            .map(|r| r.app.name())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    struct Mixer(RefCell<[String; 2]>);
    struct Switch<'a> {
        mixer: &'a Mixer,
        fail_set: bool,
        fail_restore: bool,
    }
    impl Preference for Switch<'_> {
        fn read(&self, role: ERole) -> WinResult<String> {
            self.mixer.read(role)
        }
        fn write(&self, role: ERole, id: &str) -> WinResult<()> {
            if self.fail_set && role == eConsole && id == "cable"
                || self.fail_restore && id == "usb"
            {
                return Err(windows::Win32::Foundation::E_FAIL.into());
            }
            self.mixer.write(role, id)
        }
    }
    #[test]
    fn apps_are_matched_by_path_and_unrelated_audio_is_rejected() {
        let apps = [
            AudioApp::offline(r"C:\Music\player.exe"),
            AudioApp::offline(r"D:\Other\game.exe"),
        ];
        assert!(allowed_session(&apps, Some(r"c:\music\PLAYER.exe")));
        assert!(!allowed_session(&apps, Some(r"D:\Other\player.exe")));
        assert!(!allowed_session(&apps, None));
        assert!(!allowed_session(&[], Some(apps[1].path())));
    }
    #[test]
    fn group_rolls_back_every_changed_role_and_retains_failed_restores() {
        let apps = [
            AudioApp::offline(r"C:\a.exe"),
            AudioApp::offline(r"C:\b.exe"),
        ];
        for fail_restore in [false, true] {
            let a = Mixer(RefCell::new(["usb".into(), "usb".into()]));
            let b = Mixer(RefCell::new([String::new(), "aux".into()]));
            let result = connect_group(&apps, "cable", |app| {
                let second = app == &apps[1];
                Some(Switch {
                    mixer: if second { &b } else { &a },
                    fail_set: second,
                    fail_restore,
                })
            });
            let pending = result.err().unwrap();
            assert_eq!(pending.pending(), fail_restore);
            assert_eq!(*b.0.borrow(), ["", "aux"]);
            if fail_restore {
                assert_eq!(pending.pending_names(), "a");
            } else {
                assert_eq!(*a.0.borrow(), ["usb", "usb"]);
            }
        }
    }
    #[test]
    fn group_routes_only_selected_programs_and_keeps_manual_changes() {
        let apps = [
            AudioApp::offline(r"C:\a.exe"),
            AudioApp::offline(r"C:\b.exe"),
        ];
        let mixers = ["usb", "speakers", "other"]
            .map(|name| Mixer(RefCell::new([name.into(), String::new()])));
        let open = |app: &AudioApp| {
            Some(Switch {
                mixer: &mixers[usize::from(app == &apps[1])],
                fail_set: false,
                fail_restore: false,
            })
        };
        let group = connect_group(&apps, "cable", open).ok().unwrap();
        assert_eq!(*mixers[0].0.borrow(), ["cable", "cable"]);
        assert_eq!(*mixers[1].0.borrow(), ["cable", "cable"]);
        assert_eq!(*mixers[2].0.borrow(), ["other", ""]);
        mixers[0].write(eConsole, "manual").unwrap();
        for (route, mixer) in group.pending.iter().zip(&mixers) {
            route.saved.restore(mixer).unwrap();
        }
        assert_eq!(*mixers[0].0.borrow(), ["manual", ""]);
        assert_eq!(*mixers[1].0.borrow(), ["speakers", ""]);
        mixers[1].write(eConsole, "cable").unwrap();
        assert!(connect_group(&apps, "cable", open).is_err());
        assert_eq!(*mixers[0].0.borrow(), ["manual", ""]);
    }
    impl Preference for Mixer {
        fn read(&self, role: ERole) -> WinResult<String> {
            Ok(self.0.borrow()[role.0 as usize].clone())
        }
        fn write(&self, role: ERole, id: &str) -> WinResult<()> {
            self.0.borrow_mut()[role.0 as usize] = id.to_string();
            Ok(())
        }
    }
    #[test]
    fn restores_each_role_and_preserves_manual_changes() {
        let m = Mixer(RefCell::new([String::new(), "usb".into()]));
        let saved = Saved::snapshot(&m, "line1".into()).unwrap();
        saved.apply(&m).unwrap();
        assert_eq!(*m.0.borrow(), ["line1", "line1"]);
        saved.restore(&m).unwrap();
        assert_eq!(*m.0.borrow(), ["", "usb"]);
        saved.apply(&m).unwrap();
        m.write(eMultimedia, "bluetooth").unwrap();
        saved.restore(&m).unwrap();
        assert_eq!(*m.0.borrow(), ["", "bluetooth"]);
    }
    #[test]
    #[ignore = "Reads local Windows audio endpoint metadata and active session output settings only"]
    fn inspect_local_mixer() {
        let _com = Apartment::init().unwrap();
        for app in sessions().unwrap() {
            let s = Policy::open(app.pid).unwrap();
            for r in ROLES {
                println!(
                    "session (active: {}) role {}: {:?}",
                    app.active,
                    r.0,
                    s.read(r).map(|id| id.len())
                );
            }
        }
        use cpal::traits::{DeviceTrait, HostTrait};
        for d in cpal::default_host().output_devices().unwrap() {
            println!(
                "endpoint: {:?} {:?}",
                d.description(),
                d.default_output_config()
            );
        }
        for dev in endpoints().unwrap() {
            let name = unsafe {
                dev.OpenPropertyStore(STGM_READ)
                    .unwrap()
                    .GetValue(&FRIENDLY_NAME)
                    .unwrap()
                    .to_string()
            };
            if name.to_lowercase().contains("cable") {
                println!("{name}: {}", device_path(&name).is_some());
            }
        }
    }
    #[test]
    #[ignore = "Requires a virtual render device. Alters and restores ONLY the test runner's own output preference."]
    fn silent_runner_round_trip() {
        use cpal::traits::{DeviceTrait, StreamTrait};
        let devices = crate::cable::Devices::scan().unwrap();
        let cable = devices.inputs.first().expect("install a cable first");
        let config = cable.device.default_output_config().unwrap();
        let stream = cable
            .device
            .build_output_stream(
                config.config(),
                |block: &mut [f32], _| block.fill(0.),
                |_| {},
                None,
            )
            .unwrap();
        stream.play().unwrap();
        let policy = Policy::open(std::process::id()).unwrap();
        let target = device_path(&cable.name).unwrap();
        let saved = Saved::snapshot(&policy, target).unwrap();
        assert!(
            saved.previous.iter().all(|old| old.is_empty()),
            "do not override a customized test runner"
        );
        let changed = saved.apply(&policy);
        let readback = ROLES.map(|role| policy.read(role));
        // Cleanup even after a partial write, before any assertions.
        let restored = saved.restore(&policy);
        let after = ROLES.map(|role| policy.read(role));
        for (i, role) in ROLES.iter().enumerate() {
            if after[i].as_ref().ok() != Some(&saved.previous[i]) {
                policy.write(*role, &saved.previous[i]).unwrap();
            }
        }
        changed.unwrap();
        restored.unwrap();
        for value in readback {
            assert!(value.unwrap().eq_ignore_ascii_case(&saved.target));
        }
        for value in after {
            assert!(value.unwrap().is_empty());
        }
    }
}
