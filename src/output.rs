//! Read-only diagnostics for Windows multimedia outputs. Registration
//! is not evidence that the audio engine actually loaded or ran an effect.
use std::io::{self, ErrorKind};
mod watch;
pub use watch::Watch;
use winreg::{
    RegKey,
    enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY},
};

const SYS_FX: &str = "{1da5d803-d492-4edd-8c23-e0c0ffee7f0e},5";
const POST_MIX: &str = "{EC1CC9CE-FAED-4822-828A-82A81A6F018F}";

pub fn invalidates_stream(error: &cpal::Error) -> bool {
    !matches!(
        error.kind(),
        cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Effects {
    #[default]
    Unknown,
    Disabled,
    Missing,
    Registered,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Output {
    pub id: String,
    pub name: String,
    pub effects: Effects,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pin {
    pub id: String,
    pub name: String,
}

impl Pin {
    pub fn matches(&self, output: &Output) -> bool {
        !self.id.is_empty() && self.id.eq_ignore_ascii_case(&output.id)
    }

    pub fn parse(line: &str) -> Option<Self> {
        let (id, name) = line.strip_prefix("render\t")?.split_once('\t')?;
        if id.is_empty()
            || id.len() > 1024
            || id.contains(char::is_control)
            || name.contains(char::is_control)
        {
            return None;
        }
        Some(Self {
            id: id.to_owned(),
            name: name.to_owned(),
        })
    }

    pub fn encode(&self) -> String {
        format!(
            "render\t{}\t{}",
            self.id,
            self.name.replace(char::is_control, " ")
        )
    }
}

impl Output {
    pub fn scan() -> Result<Vec<Self>, String> {
        let mut outputs = crate::routing::render_list()
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|(id, name)| Self {
                effects: registry(&id).unwrap_or_default(),
                id,
                name,
            })
            .collect::<Vec<_>>();
        outputs.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        Ok(outputs)
    }

    pub fn select(&self, pin: Option<&Pin>, outputs: &[Self]) -> Self {
        match pin {
            None => self.clone(),
            Some(pin) => outputs
                .iter()
                .find(|o| pin.matches(o))
                .cloned()
                .unwrap_or_default(),
        }
    }

    pub fn pin(&self) -> Pin {
        Pin {
            id: self.id.clone(),
            name: self.name.clone(),
        }
    }

    pub fn read() -> Self {
        let Ok((id, name)) = crate::routing::default_render() else {
            return Self::default();
        };
        let effects = registry(&id).unwrap_or_default();
        Self { id, name, effects }
    }

    pub fn changed(&self, next: &Self) -> bool {
        !self.id.eq_ignore_ascii_case(&next.id) || self.effects != next.effects
    }

    pub fn warning(&self) -> Option<&'static str> {
        match self.effects {
            Effects::Disabled => Some("Эффекты Windows выключены"),
            Effects::Missing => Some("APO не найден на этом выходе"),
            Effects::Unknown => Some("Не удалось проверить эффекты"),
            Effects::Registered => None,
        }
    }
}

fn registry(id: &str) -> io::Result<Effects> {
    let Some((_, guid)) = id.rsplit_once('.') else {
        return Ok(Effects::Unknown);
    };
    if guid.len() != 38
        || !guid.starts_with('{')
        || !guid.ends_with('}')
        || !guid[1..37]
            .bytes()
            .all(|b| b.is_ascii_hexdigit() || b == b'-')
    {
        return Ok(Effects::Unknown);
    }
    let key = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(
        format!(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render\{guid}\FxProperties"
        ),
        KEY_READ | KEY_WOW64_64KEY,
    )?;
    classify(key.get_value(SYS_FX), |index| {
        key.get_value(format!("{{d04e05a6-594b-4fb6-a80d-01af5eed7d1d}},{index}"))
    })
}

fn classify(
    disabled: io::Result<u32>,
    read: impl Fn(u8) -> io::Result<String>,
) -> io::Result<Effects> {
    match disabled {
        Ok(1) => return Ok(Effects::Disabled),
        Ok(0) => (),
        Ok(_) => return Ok(Effects::Unknown),
        Err(e) if e.kind() == ErrorKind::NotFound => (),
        Err(e) => return Err(e),
    }
    // GFX, MFX, EFX and composite mode/endpoint registrations. winreg
    // returns REG_MULTI_SZ as newline-separated strings.
    for index in [2, 6, 7, 14, 15] {
        match read(index) {
            Ok(values)
                if values
                    .lines()
                    .any(|s| s.trim().eq_ignore_ascii_case(POST_MIX)) =>
            {
                return Ok(Effects::Registered);
            }
            Ok(_) => (),
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Err(e) => return Err(e),
        }
    }
    Ok(Effects::Missing)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_overrides_registration_and_unreadable_is_unknown() {
        assert_eq!(
            classify(Ok(1), |_| unreachable!()).unwrap(),
            Effects::Disabled
        );
        assert_eq!(
            classify(Ok(0), |_| Err(ErrorKind::PermissionDenied.into())).unwrap_or_default(),
            Effects::Unknown
        );
        assert_eq!(
            classify(Ok(0), |_| Ok(format!("{POST_MIX}x"))).unwrap(),
            Effects::Missing
        );
        for slot in [2, 6, 7, 14, 15] {
            let state = classify(Err(ErrorKind::NotFound.into()), |i| {
                if i == slot {
                    Ok(format!("other\n{}", POST_MIX.to_lowercase()))
                } else {
                    Err(ErrorKind::NotFound.into())
                }
            });
            assert_eq!(state.unwrap(), Effects::Registered);
        }
    }
}
