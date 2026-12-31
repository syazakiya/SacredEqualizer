//! Edit only the exact two lines we own. Never reformat the rest of config.txt.
use std::ops::Range;

const MARKER: &str = "# Sacred Equalizer: managed include";
const ADDED: &str = "# Sacred Equalizer: managed include (added newline)";
const INCLUDE: &str = "Include: SacredEqualizer.txt";
const CONFLICT: &str = "Проверьте строки Include в config.txt: подключение SacredEqualizer.txt изменено или дублируется.";
const ENCODING: &str = "Неизвестная или повреждённая кодировка config.txt.";

#[derive(Clone, Copy)]
enum Encoding {
    Utf8,
    Utf16(bool), // little endian
    Utf32(bool),
}

impl Encoding {
    fn decode(bytes: &[u8]) -> Result<(Self, String), String> {
        use Encoding::*;
        // Keep the BOM as part of the decoded text so it cannot be dropped on save.
        let encoding = match bytes {
            [255, 254, 0, 0, ..] => Utf32(true),
            [0, 0, 254, 255, ..] => Utf32(false),
            [255, 254, ..] => Utf16(true),
            [254, 255, ..] => Utf16(false),
            _ => Utf8,
        };
        let text = match encoding {
            Utf8 => String::from_utf8(bytes.to_vec()).map_err(|_| ENCODING)?,
            Utf16(le) => {
                let (words, rest) = bytes.as_chunks::<2>();
                if !rest.is_empty() {
                    return Err(ENCODING.into());
                }
                let read = if le {
                    u16::from_le_bytes
                } else {
                    u16::from_be_bytes
                };
                String::from_utf16(&words.iter().copied().map(read).collect::<Vec<_>>())
                    .map_err(|_| ENCODING)?
            }
            Utf32(le) => {
                let (words, rest) = bytes.as_chunks::<4>();
                if !rest.is_empty() {
                    return Err(ENCODING.into());
                }
                let read = if le {
                    u32::from_le_bytes
                } else {
                    u32::from_be_bytes
                };
                words
                    .iter()
                    .copied()
                    .map(read)
                    .map(char::from_u32)
                    .collect::<Option<String>>()
                    .ok_or(ENCODING)?
            }
        };
        if text
            .strip_prefix('\u{feff}')
            .unwrap_or(&text)
            .contains(['\0', '\u{feff}'])
        {
            return Err(ENCODING.into());
        }
        Ok((encoding, text))
    }

    fn encode(self, text: String) -> Vec<u8> {
        match self {
            Self::Utf8 => text.into_bytes(),
            Self::Utf16(le) => text
                .encode_utf16()
                .flat_map(|w| if le { w.to_le_bytes() } else { w.to_be_bytes() })
                .collect(),
            Self::Utf32(le) => text
                .chars()
                .map(u32::from)
                .flat_map(|w| if le { w.to_le_bytes() } else { w.to_be_bytes() })
                .collect(),
        }
    }
}

fn refers_to_profile(line: &str) -> bool {
    let Some((command, arg)) = line.split_once(':') else {
        return false;
    };
    if !command.trim().eq_ignore_ascii_case("Include") {
        return false;
    }
    // Also catch quoted, absolute and .\relative paths, comments and Win32
    // trailing dots. A similarly named file in a subfolder is ambiguous too.
    let profile = |path: &str| {
        let name = path
            .trim()
            .trim_matches('"')
            .rsplit(['/', '\\', ':'])
            .next()
            .unwrap_or_default()
            .trim_end_matches([' ', '.']);
        let lower = name.to_ascii_lowercase();
        name.eq_ignore_ascii_case(super::PROFILE)
            || (lower.starts_with("sacred~") && lower.ends_with(".txt"))
    };
    profile(arg) || arg.split_once('#').is_some_and(|(path, _)| profile(path))
}

fn line(text: &str) -> (&str, &str) {
    let end = text.find(['\r', '\n']).unwrap_or(text.len());
    let tail = &text[end..];
    let len = if tail.starts_with("\r\n") {
        2
    } else {
        usize::from(!tail.is_empty())
    };
    (&text[..end], &tail[..len])
}

pub(super) struct Config {
    encoding: Encoding,
    text: String,
    block: Option<Range<usize>>,
}

impl Config {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let (encoding, text) = Encoding::decode(bytes)?;
        let mut block = None;
        let mut pos = text.len() - text.trim_start_matches('\u{feff}').len();
        while pos < text.len() {
            let mut start = pos;
            let (command, newline) = line(&text[pos..]);
            pos += command.len() + newline.len();
            if command == MARKER || command == ADDED {
                let (include, end) = line(&text[pos..]);
                if block.is_some() || include != INCLUDE {
                    return Err(CONFLICT.into());
                }
                pos += include.len() + end.len();
                // If commands now follow the block, they need this separator.
                if command == ADDED && pos == text.len() {
                    let before = &text[..start];
                    if !before.ends_with(newline) {
                        return Err(CONFLICT.into());
                    }
                    start -= newline.len();
                }
                block = Some(start..pos);
            } else if refers_to_profile(command)
                || command
                    .trim_start()
                    .get(..MARKER.len())
                    .is_some_and(|s| s.eq_ignore_ascii_case(MARKER))
            {
                return Err(CONFLICT.into());
            }
        }
        Ok(Self {
            encoding,
            text,
            block,
        })
    }

    pub fn linked(&self) -> bool {
        self.block.is_some()
    }

    pub fn toggle(mut self) -> Vec<u8> {
        if let Some(block) = self.block {
            self.text.replace_range(block, "");
        } else {
            let text = self.text.trim_start_matches('\u{feff}');
            let newline = match line(text).1 {
                "\n" => "\n",
                "\r" => "\r",
                _ => "\r\n",
            };
            let needs_break = !text.is_empty() && !text.ends_with(['\n', '\r']);
            if needs_break {
                self.text.push_str(newline);
            }
            self.text.push_str(if needs_break { ADDED } else { MARKER });
            self.text.push_str(newline);
            self.text.push_str(INCLUDE);
            self.text.push_str(newline);
        }
        self.encoding.encode(self.text)
    }
}
