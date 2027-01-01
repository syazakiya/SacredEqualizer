use crate::{mix::Mix, output::Pin};
use egui::Color32;
use std::{
    collections::HashMap,
    fs,
    io::{self, Write},
    path::PathBuf,
    sync::LazyLock,
};

pub const LANGS: [&str; 6] = [
    "Русский",
    "English",
    "Español",
    "Deutsch",
    "Français",
    "Português (BR)",
];
const CODES: [&str; 6] = ["ru", "en", "es", "de", "fr", "pt-BR"];
pub const COLORS: [Color32; 7] = [
    Color32::from_rgb(100, 229, 213),
    Color32::from_rgb(120, 187, 255),
    Color32::from_rgb(185, 155, 255),
    Color32::from_rgb(255, 146, 199),
    Color32::from_rgb(255, 168, 117),
    Color32::from_rgb(247, 214, 116),
    Color32::from_rgb(229, 232, 240),
];
static STRINGS: LazyLock<HashMap<String, Vec<String>>> = LazyLock::new(|| {
    [
        include_str!("../UiText.tsv"),
        include_str!("../Messages.tsv"),
        include_str!("system.tsv"),
    ]
    .into_iter()
    .flat_map(str::lines)
    .filter(|s| !s.is_empty())
    .map(|row| {
        let fields: Vec<_> = row.split('\t').map(|s| s.replace("\\n", "\n")).collect();
        (fields[0].trim().to_owned(), fields)
    })
    .collect()
});

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    pub theme: usize,
    pub speed: usize,
    pub visual: usize,
    pub language: usize,
    pub warnings: bool,
    pub reduce_motion: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            theme: 3,
            speed: 1,
            visual: 0,
            language: 1,
            warnings: true,
            reduce_motion: false,
        }
    }
}
impl Options {
    pub fn t<'s>(&self, key: &'s str) -> &'s str {
        STRINGS
            .get(key.trim())
            .and_then(|v| v.get(self.language))
            .map_or(key, String::as_str)
    }
    pub fn accent(&self) -> Color32 {
        COLORS[self.theme]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub mix: Mix,
    pub favorite: Option<Mix>,
    pub opts: Options,
    pub output: Option<Pin>,
    pub programs: Vec<String>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            mix: Mix::default().tone(1),
            favorite: None,
            opts: Options::default(),
            output: None,
            programs: Vec::new(),
        }
    }
}
impl Settings {
    fn folder() -> io::Result<PathBuf> {
        std::env::var_os("LOCALAPPDATA")
            .map(|d| PathBuf::from(d).join("SacredEqualizer"))
            .ok_or_else(|| io::Error::other("LOCALAPPDATA unavailable"))
    }
    pub fn load() -> Result<Self, String> {
        let dir = Self::folder().map_err(|e| e.to_string())?;
        for file in ["rust-player.txt", "player.txt"] {
            match fs::read_to_string(dir.join(file)) {
                Ok(s) => return Self::parse(s.trim_start_matches('\u{feff}')),
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e.to_string()),
            }
        }
        Ok(Self::default())
    }
    fn parse(s: &str) -> Result<Self, String> {
        let mut rows = s.lines();
        let mut mix = Mix::decode(rows.next().unwrap_or_default())?;
        let mut favorite = rows
            .next()
            .filter(|s| !s.is_empty())
            .map(Mix::decode)
            .transpose()?;
        let fields: Vec<_> = rows.next().unwrap_or_default().split(',').collect();
        let at = |i: usize| fields.get(i).copied().unwrap_or("");
        let mode = rows.next();
        if mode != Some("local") && (mix.master > 0 || mode.is_some()) {
            mix.enabled = false;
        }
        // Neither imported WPF state nor a previous output authorizes boost.
        mix.master = 0;
        if mix.enabled && mode == Some("local") {
            mix.held_db = at(9)
                .parse()
                .ok()
                .filter(|v| (0..=37).contains(v))
                .unwrap_or(0);
        }
        // Older snapshots only stored the favorite's curve (field 7).
        mix.legacy_bass = at(8) == "shelf";
        if let Some(f) = &mut favorite {
            f.master = f.master.max(0);
            f.legacy_bass = at(7) == "shelf";
            f.drive_version = match at(6) {
                "system" => 1,
                "system2" => 2,
                "system3" => 3,
                "system4" => 4,
                _ => 0,
            };
        }
        let opts = Options {
            theme: at(0)
                .parse()
                .ok()
                .filter(|i| *i < COLORS.len())
                .unwrap_or(3),
            speed: at(1).parse().ok().filter(|i| *i < 3).unwrap_or(1),
            visual: if at(2) == "0" {
                2
            } else {
                usize::from(at(3) == "1")
            },
            warnings: at(4) != "0",
            language: CODES.iter().position(|&s| s == at(5)).unwrap_or(1),
            reduce_motion: false,
        };
        let output = rows.next().and_then(Pin::parse);
        let mut programs: Vec<String> = Vec::new();
        for path in rows.filter_map(|row| row.strip_prefix("app\t")) {
            if std::path::Path::new(path).is_absolute()
                && !path.contains(char::is_control)
                && !programs.iter().any(|p| p.eq_ignore_ascii_case(path))
            {
                programs.push(path.to_owned());
            }
        }
        Ok(Self {
            mix,
            favorite,
            opts,
            output,
            programs,
        })
    }
    fn snapshot(&self, linked: bool) -> String {
        let mut m = self.mix;
        let mode = if linked || m.drive_version != 0 {
            m.enabled = false;
            m.master = 0;
            "apo"
        } else {
            "local"
        };
        let f = self.favorite.unwrap_or_default();
        let drive = match f.drive_version {
            1 => "system",
            2 => "system2",
            3 => "system3",
            4 => "system4",
            _ => "local",
        };
        let curve = |mix: Mix| if mix.legacy_bass { "shelf" } else { "punch" };
        let o = self.opts;
        let mut text = format!(
            "{}\r\n{}\r\n{},{},{},{},{},{},{drive},{},{},{}\r\n{mode}\r\n{}",
            m.encode(),
            self.favorite.map(|s| s.encode()).unwrap_or_default(),
            o.theme,
            o.speed,
            (o.visual != 2) as u8,
            (o.visual == 1) as u8,
            o.warnings as u8,
            CODES[o.language],
            curve(f),
            curve(m),
            m.held_db,
            self.output.as_ref().map(Pin::encode).unwrap_or_default()
        );
        for program in &self.programs {
            if !program.contains(char::is_control) {
                text.push_str("\r\napp\t");
                text.push_str(program);
            }
        }
        text
    }
    pub fn backup_unreadable() -> io::Result<()> {
        let dir = Self::folder()?;
        let file = dir.join("rust-player.txt");
        if !file.try_exists()? {
            return Ok(());
        }
        let mut original = fs::File::open(file)?;
        let mut copy = tempfile::Builder::new()
            .prefix("rust-player-")
            .suffix(".bak")
            .tempfile_in(dir)?;
        io::copy(&mut original, &mut copy)?;
        copy.as_file().sync_all()?;
        copy.keep()?;
        Ok(())
    }
    pub fn save(&self, linked: bool) -> io::Result<()> {
        let dir = Self::folder()?;
        fs::create_dir_all(&dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
        tmp.write_all(self.snapshot(linked).as_bytes())?;
        tmp.persist(dir.join("rust-player.txt"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn languages() {
        assert!(STRINGS.values().all(|r| r.len() == LANGS.len()));
        assert_eq!(Options::default().t("Пресеты"), "Presets");
    }
    #[test]
    fn current_and_favorite_bass_curves_restore_independently() {
        let mut s = Settings::default();
        let punch = s.mix;
        let shelf = Mix {
            legacy_bass: true,
            ..punch
        };
        s.mix = s.mix.recall(shelf);
        for favorite in [None, Some(punch), Some(shelf)] {
            s.favorite = favorite;
            let restored = Settings::parse(&s.snapshot(false)).unwrap();
            assert_eq!(restored, s);
            assert_eq!(restored.mix.gain_at_band(0), shelf.gain_at_band(0));
        }
        let old = format!(
            "{}\r\n{}\r\n3,1,1,0,1,en,local,shelf\r\nlocal",
            punch.encode(),
            shelf.encode()
        );
        s.mix = punch;
        assert_eq!(Settings::parse(&old).unwrap(), s);
        assert_eq!(Settings::parse(&s.snapshot(false)).unwrap(), s);
    }
    #[test]
    fn pin_and_old_preferences_round_trip_without_restoring_gain() {
        let mut s = Settings::default();
        let pin = Pin {
            id: "{0.0.0.00000000}.{00000000-1234-5678-9999-000000000000}".into(),
            name: "Динамики · USB".into(),
        };
        s.output = Some(pin.clone());
        s.opts.warnings = false;
        s.mix.master = 48;
        for linked in [true, false] {
            let restored = Settings::parse(&s.snapshot(linked)).unwrap();
            assert_eq!(restored.output.as_ref(), Some(&pin));
            assert!(!restored.opts.warnings);
            assert_eq!(restored.mix.master, 0);
        }
        assert!(Pin::parse("render\t\tSpeaker").is_none());
    }

    #[test]
    fn selections_are_preferences_only_and_do_not_restore_processing() {
        let mut settings = Settings::default();
        settings.programs.extend([
            r"C:\Программы\Music.exe".into(),
            r"D:\test\music.exe".into(),
        ]);
        settings.mix.master = 48;
        settings.opts.warnings = false;
        let text = settings.snapshot(true) + "\r\napp\td:\\test\\Music.exe\r\napp\tbad";
        let saved = Settings::parse(&text).unwrap();
        assert_eq!(saved.programs, settings.programs);
        assert!(!saved.mix.enabled && !saved.opts.warnings && saved.output.is_none());
        assert_eq!(saved.mix.master, 0);
    }

    #[test]
    fn safe_restore() {
        let mut s = Settings::default();
        s.favorite = Some(s.mix);
        assert_eq!(Settings::parse(&s.snapshot(false)).unwrap(), s);
        s.mix.master = 48;
        assert_eq!(Settings::parse(&s.snapshot(false)).unwrap().mix.master, 0);
        let m = Settings::parse(&s.snapshot(true)).unwrap().mix;
        assert!(!m.enabled && m.master == 0);
    }
    #[test]
    fn import_retains_wpf_preferences_but_never_arms_boost() {
        let raw = "1,1,6,5,3,4,2,-1,-2,-1,0,1,2,1\r\n1,1,0,24,4,12,0,0,0,0,0,0,0,0\r\n3,1,1,0,0,ru,system4,punch\r\nlocal";
        let mut settings = Settings::parse(raw).unwrap();
        assert!(!settings.opts.warnings && settings.opts.language == 0);
        assert_eq!(settings.favorite.unwrap().master, 24);
        assert_eq!(settings.mix.master, 0);
        assert_eq!(settings.mix.recall(settings.favorite.unwrap()).master, 0);
        settings.mix.held_db = 12;
        assert_eq!(
            Settings::parse(&settings.snapshot(false)).unwrap(),
            settings
        );
    }
}
