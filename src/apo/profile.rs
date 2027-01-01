//! Sacred Equalizer's on-disk ASCII profile. The controls comment alone does
//! not establish ownership: every line must match our renderer.
use crate::{
    mix::{KNOTS, Mix},
    platform::{RUST_MODULE, WPF_MODULE},
};
use std::fmt::Write;

const HEADER: &str = "# Sacred Equalizer: managed profile\r\n# Sacred Equalizer\r\n";
const STATE: &str = "# Controls: ";
const DRIVE: &str = "# Sacred Master ";
const HOLD: &str = "# Held attenuation: ";
const FILTERS: &str = "Device: all\r\nStage: post-mix\r\nChannel: all\r\n";
const UNKNOWN: &str = "Файл SacredEqualizer.txt изменён или принадлежит другой программе. Автоматическая запись отключена.";

pub(super) fn encode(mix: Mix) -> Result<Vec<u8>, String> {
    if !matches!(mix.drive_version, 0 | 4) || !(0..=37).contains(&mix.held_db) || mix.master != 0 {
        return Err(UNKNOWN.into());
    }
    Mix::decode(&mix.encode())?;
    Ok(render(mix, mix.system_preamp(), true, false).into_bytes())
}

// Only the library field differs. Never accept a path or arbitrary file name
// from a preset, configuration file, or command line.
pub(super) fn active(mix: Mix, dll: &str) -> Result<Vec<u8>, String> {
    if !mix.uses_system_effect()
        || mix.drive_version != 4
        || !matches!(dll, WPF_MODULE | RUST_MODULE)
        || !(0..=37).contains(&mix.held_db)
    {
        return Err(UNKNOWN.into());
    }
    Mix::decode(&mix.encode())?;
    Ok(render(mix, mix.system_preamp(), true, false)
        .replacen(WPF_MODULE, dll, 1)
        .into_bytes())
}

// The historical formats below are accepted for identification only.
fn render(m: Mix, preamp: i32, controls: bool, old_zero: bool) -> String {
    let mut text = HEADER.to_owned();
    if m.drive_version != 0 {
        write!(text, "{DRIVE}{}\r\n", m.drive_version).unwrap();
    }
    if m.enabled {
        if m.held_db > 0 {
            write!(text, "{HOLD}{} dB\r\n", m.held_db).unwrap();
        }
        write!(text, "{FILTERS}Preamp: {preamp} dB\r\n").unwrap();
        if m.bass != 0 || m.bands != [0; 10] {
            text.push_str("GraphicEQ: ");
            for (i, hz) in KNOTS.iter().enumerate() {
                if i > 0 {
                    text.push_str("; ");
                }
                // Mix::gain is already rounded to two decimal places.
                write!(text, "{hz} {}", m.gain(i)).unwrap();
            }
            text.push_str("\r\n");
        }
        if m.uses_system_effect() || old_zero {
            let drive = format!("{:.8}", f64::from(m.master) / 48.0);
            let value = drive.trim_end_matches('0').trim_end_matches('.');
            write!(
                text,
                "VSTPlugin: Library SacredMaster{}.dll Drive {value}\r\n",
                m.drive_version
            )
            .unwrap();
        }
    } else {
        if m.legacy_bass && m.bass > 0 {
            text.push_str("# Bass: shelf\r\n");
        }
        text.push_str("# Bypass\r\n");
    }
    if controls {
        write!(text, "{STATE}{}\r\n", m.encode()).unwrap();
    }
    text
}

pub(super) fn decode(data: &[u8]) -> Result<Mix, String> {
    let text = std::str::from_utf8(data).map_err(|_| UNKNOWN)?;
    let body = text.strip_prefix(HEADER).ok_or(UNKNOWN)?;
    let Some(state) = body.lines().find_map(|line| line.strip_prefix(STATE)) else {
        return v1(text, body).ok_or_else(|| UNKNOWN.into());
    };
    let mut mix = Mix::decode(state)?;
    if let Some(value) = body.lines().find_map(|l| l.strip_prefix(HOLD)) {
        mix.held_db = value
            .strip_suffix(" dB")
            .ok_or(UNKNOWN)?
            .parse()
            .map_err(|_| UNKNOWN)?;
        if !mix.enabled || !(1..=37).contains(&mix.held_db) {
            return Err(UNKNOWN.into());
        }
    }
    if let Some(version) = body
        .lines()
        .next()
        .and_then(|line| line.strip_prefix(DRIVE))
    {
        mix.drive_version = version.parse().map_err(|_| UNKNOWN)?;
        if !(1..=4).contains(&mix.drive_version) {
            return Err(UNKNOWN.into());
        }
    }
    for shelf in [false, true] {
        mix.legacy_bass = shelf && mix.bass > 0;
        let preamp = mix.system_preamp();
        let current = text == render(mix, preamp, true, false);
        let old_zero = mix.drive_version == 4
            && mix.enabled
            && mix.master == 0
            && text == render(mix, preamp, true, true);
        let uncapped = mix.held_db == 0
            && mix.drive_version == 0
            && text == render(mix, mix.preamp(), true, false);
        let rust =
            mix.drive_version == 4 && mix.uses_system_effect() && data == active(mix, RUST_MODULE)?;
        if current || old_zero || uncapped || rust {
            // Preserve the stored level for the caller's reset prompt. Only
            // the decoder may recognize an older module; never re-arm it.
            if !matches!(mix.drive_version, 0 | 4) {
                mix.drive_version = 0;
            }
            if !mix.enabled {
                mix.master = 0;
            }
            return Ok(mix);
        }
    }
    Err(UNKNOWN.into())
}

// v1 wrote only the rendered shelf. Infer integer band levels at the ten
// actual fader frequencies, then check every interpolated point as well. No
// access to another user's AppData is needed, even in the elevated helper.
fn v1(text: &str, body: &str) -> Option<Mix> {
    if body == "# Bypass\r\n" {
        return Some(Mix {
            enabled: false,
            ..Mix::default()
        });
    }
    let mut lines = body.strip_prefix(FILTERS)?.lines();
    let preamp: i32 = lines
        .next()?
        .strip_prefix("Preamp: ")?
        .strip_suffix(" dB")?
        .parse()
        .ok()?;
    if !(-61..=24).contains(&preamp) {
        return None;
    }
    let mut gains = [0.0; 16];
    if let Some(curve) = lines.next() {
        for (gain, point) in gains
            .iter_mut()
            .zip(curve.strip_prefix("GraphicEQ: ")?.split("; "))
        {
            *gain = point.split_once(' ')?.1.parse::<f64>().ok()?;
        }
    }
    for bass in 0..=24 {
        let mut m = Mix {
            bass,
            legacy_bass: bass > 0,
            ..Mix::default()
        };
        let shelf = m;
        for (band, i) in m.bands.iter_mut().zip([1, 3, 6, 9, 10, 11, 12, 13, 14, 15]) {
            *band = (gains[i] - shelf.gain(i)).round() as i32;
        }
        if m.bands.iter().any(|v| !(-12..=12).contains(v)) {
            continue;
        }
        // Several auto/master pairs can yield the same preamp. Prefer the
        // protected curve, then expose any gain to the reset prompt.
        if !(-24..=24).contains(&(preamp + m.reserve())) {
            m.auto = false;
        }
        m.master = preamp + m.reserve();
        if (-24..=24).contains(&m.master) && text == render(m, preamp, false, false) {
            return Some(m);
        }
    }
    None
}
