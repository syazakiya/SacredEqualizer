//! Equalizer APO config integration. Discovery is read-only; only an explicit
//! connect or disconnect changes config.txt. An active effect must have a
//! verified payload before its exact library name may enter the profile.
use crate::mix::Mix;
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    sync::Mutex,
};
use winreg::{
    RegKey,
    enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY},
};

pub(crate) mod access;
mod config;
mod files;
mod profile;
#[cfg(test)]
mod tests;

use config::Config;
pub const BUSY: &str = files::BUSY;

const CONFIG: &str = "config.txt";
const PROFILE: &str = "SacredEqualizer.txt";
static WRITER: Mutex<()> = Mutex::new(());

pub fn config_dir() -> Option<PathBuf> {
    let machine = RegKey::predef(HKEY_LOCAL_MACHINE);
    for view in [KEY_WOW64_64KEY, KEY_WOW64_32KEY] {
        let Ok(key) = machine.open_subkey_with_flags(r"SOFTWARE\EqualizerAPO", KEY_READ | view)
        else {
            continue;
        };
        let get = |name: &str| key.get_value::<OsString, _>(name).ok().map(PathBuf::from);
        let paths = [
            get("ConfigPath"),
            get("InstallPath").map(|root| root.join("config")),
        ];
        if let Some(dir) = paths
            .into_iter()
            .flatten()
            .find(|dir| dir.is_absolute() && dir.join(CONFIG).is_file())
        {
            return Some(dir);
        }
    }
    None
}

pub struct Apo {
    dir: PathBuf,
    config: Vec<u8>,
    profile: Vec<u8>,
    current: Mix,
    linked: bool,
}

impl Apo {
    fn inspect(dir: &Path) -> Result<(Self, Config), String> {
        let dir = files::directory(dir)?;
        let config =
            files::read(&dir.join(CONFIG))?.ok_or("Equalizer APO: config.txt не найден.")?;
        let parsed = Config::parse(&config)?;
        let linked = parsed.linked();
        let (profile, current) = match files::read(&dir.join(PROFILE))? {
            Some(bytes) => {
                let mix = profile::decode(&bytes)?;
                (bytes, mix)
            }
            None if linked => {
                return Err(
                    "В config.txt есть подключение, но SacredEqualizer.txt не найден.".into(),
                );
            }
            None => (Vec::new(), Mix::default()),
        };
        Ok((
            Self {
                dir,
                config,
                profile,
                current,
                linked,
            },
            parsed,
        ))
    }

    /// Returns None for an installed but unlinked APO (including a clean install).
    pub fn detect(dir: &Path) -> Result<Option<Self>, String> {
        let (apo, _) = Self::inspect(dir)?;
        Ok(apo.linked.then_some(apo))
    }

    /// If already linked, adopt the live profile without overwriting its settings.
    /// A new link never carries a master boost across from local playback.
    pub fn connect(dir: &Path, mut mix: Mix) -> Result<Self, String> {
        let _writer = WRITER.lock().unwrap_or_else(|e| e.into_inner());
        let (mut apo, parsed) = Self::inspect(dir)?;
        if apo.linked {
            if apo.needs_reset() {
                return Err(
                    "Обнаружен подключённый профиль с усилением. Проверьте подключение заново."
                        .into(),
                );
            }
            return Ok(apo);
        }
        mix.master = 0;
        let profile = profile::encode(mix)?;
        let config = parsed.toggle();
        let path = apo.dir.join(CONFIG);
        let target = apo.dir.join(PROFILE);
        let old = (!apo.profile.is_empty()).then_some(apo.profile.as_slice());
        {
            // Check config write access before creating a profile or backup.
            let _config = files::verify(&path, Some(&apo.config), true)?;
            files::backup(&path, &apo.config)?;
            files::write(&target, old, &profile)?;
        }
        // Publish the include last. Even if the process exits between updates,
        // config.txt can never point at an incomplete profile.
        let _profile = files::verify(&target, Some(&profile), false)?;
        files::write(&path, Some(&apo.config), &config)?;
        apo.config = config;
        apo.profile = profile;
        apo.current = mix;
        apo.linked = true;
        Ok(apo)
    }

    /// Stored controls, including any enabled boost. On discovery the caller
    /// must start at master=0 and prompt for reset if needs_reset() is true.
    pub fn current(&self) -> Mix {
        self.current
    }

    pub fn unchanged(&self, other: &Self) -> bool {
        self.dir == other.dir && self.profile == other.profile && self.config == other.config
    }

    pub fn verify_bypass(&self) -> Result<(), String> {
        if !self.linked
            || self.current.enabled
            || !self
                .profile
                .split(|&b| b == b'\n')
                .all(|line| line.is_empty() || line.starts_with(b"#"))
        {
            return Err("Сначала выключите общий EQ. Профиль останется подключён.".into());
        }
        let dir = files::directory(&self.dir)?;
        let _config = files::verify(&dir.join(CONFIG), Some(&self.config), false)?;
        files::verify(&dir.join(PROFILE), Some(&self.profile), false)?;
        Ok(())
    }

    pub fn missing_reader(&self) -> bool {
        self.linked
            && files::verify(&self.dir.join(PROFILE), Some(&self.profile), false)
                .ok()
                .flatten()
                .is_some_and(|file| access::missing_reader(&file).unwrap_or(false))
    }

    // User-confirmed repair. Only a verified, inactive profile may receive
    // the LocalService read grant. No other Windows settings are changed.
    pub fn repair_reader(&mut self) -> Result<(), String> {
        if !self.missing_reader() {
            return Err("Проверьте профиль APO".into());
        }
        self.bypass()?;
        let _writer = WRITER.lock().unwrap_or_else(|e| e.into_inner());
        let dir = files::directory(&self.dir)?;
        let _config = files::verify(&dir.join(CONFIG), Some(&self.config), false)?;
        let path = dir.join(PROFILE);
        let file = files::repair_handle(&path, &self.profile)?;
        access::repair(&file).map_err(|e| e.to_string())?;
        file.set_modified(std::time::SystemTime::now())
            .map_err(|e| e.to_string())
    }

    /// Old releases could load the VST even at zero or leave an uncapped
    /// preamp. Compare the live processing against the proposed zero state.
    pub fn needs_reset(&self) -> bool {
        if !self.current.enabled {
            return false;
        }
        let expected = format!("Preamp: {} dB\r", self.current.system_preamp());
        self.current.master != 0
            || self.profile.split(|&b| b == b'\n').any(|line| {
                line.starts_with(b"VSTPlugin:")
                    || (line.starts_with(b"Preamp:") && line != expected.as_bytes())
            })
    }

    pub fn apply(&mut self, mix: Mix) -> Result<(), String> {
        self.apply_with(mix, crate::platform::installed_module)
    }

    /// A manual refresh never activates an off profile or restores a VST.
    /// If the bytes already match, signal a reload only after both files have
    /// been re-verified, with write/delete sharing denied through the touch.
    pub fn reapply_zero(&mut self) -> Result<(), String> {
        if !self.linked || !self.current.enabled {
            return Err("Обработка отключена".into());
        }
        let mix = Mix {
            master: 0,
            ..self.current
        };
        if self.needs_reset() {
            return self.apply(mix);
        }
        let _writer = WRITER.lock().unwrap_or_else(|e| e.into_inner());
        let dir = files::directory(&self.dir)?;
        let _config = files::verify(&dir.join(CONFIG), Some(&self.config), false)?;
        if profile::encode(mix)? != self.profile {
            return Err("Проверьте профиль APO".into());
        }
        files::notify(&dir.join(PROFILE), &self.profile)
    }

    #[cfg(test)]
    pub(crate) fn apply_test_module(&mut self, mix: Mix) -> Result<(), String> {
        self.apply_with(mix, || Some(crate::platform::RUST_MODULE))
    }

    fn apply_with(
        &mut self,
        mut mix: Mix,
        resolve: impl Fn() -> Option<&'static str>,
    ) -> Result<(), String> {
        let _writer = WRITER.lock().unwrap_or_else(|e| e.into_inner());
        if !self.linked {
            return Err("Профиль не подключён".into());
        }
        if !mix.enabled {
            mix.master = 0;
            mix.held_db = 0;
        }
        let profile = if mix.uses_system_effect() {
            let dll = resolve().ok_or(
                "Модуль Sacred Master недоступен. Подключите его заново или отключите усилитель.",
            )?;
            profile::active(mix, dll)?
        } else {
            profile::encode(mix)?
        };
        let renotify = !mix.enabled || (self.needs_reset() && mix.master == 0);
        let mode = if renotify {
            files::Retry::Bypass
        } else {
            files::Retry::Interactive
        };
        let dir = files::directory(&self.dir)?;
        let _config = files::verify_with(&dir.join(CONFIG), Some(&self.config), false, mode)?;
        let target = dir.join(PROFILE);
        files::write_with(&target, Some(&self.profile), &profile, mode)?;
        self.profile = profile;
        self.current = mix;
        if renotify {
            // The host can coalesce a change while fading between two profiles.
            // Only re-announce our verified, zero-gain or disabled profile.
            std::thread::sleep(std::time::Duration::from_millis(120));
            files::notify(&target, &self.profile)?;
        }
        Ok(())
    }

    pub fn bypass(&mut self) -> Result<(), String> {
        self.apply(Mix {
            enabled: false,
            master: 0,
            ..self.current
        })
    }

    pub fn disconnect(&mut self) -> Result<(), String> {
        let _writer = WRITER.lock().unwrap_or_else(|e| e.into_inner());
        if !self.linked {
            return Ok(());
        }
        let dir = files::directory(&self.dir)?;
        let _profile = files::verify(&dir.join(PROFILE), Some(&self.profile), false)?;
        // Never restore a whole backup here: remove only our owned include.
        let config = Config::parse(&self.config)?.toggle();
        files::write(&dir.join(CONFIG), Some(&self.config), &config)?;
        self.linked = false;
        Ok(())
    }
}
