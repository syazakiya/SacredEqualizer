//! Only explicit Rust-channel checks. Never use /latest (the WPF channel).
use crate::platform;
use serde_json::Value;
use std::{fs, io, path::Path, process::Command};
use tempfile::TempPath;

const LIST: &str = "https://api.github.com/repos/syazakiya/SacredEqualizer/releases?per_page=30";
const ROOT: &str = "https://github.com/syazakiya/SacredEqualizer/releases/download";
const NAME: &str = "SacredEqualizerRust.exe";
const CHECK_FAILED: &str = "Не удалось проверить релизы на GitHub. Попробуйте позже.";
const DOWNLOAD_FAILED: &str = "Загрузка не удалась. Проверьте интернет и повторите попытку.";
const LIMIT: u64 = 32 * 1024 * 1024;
type Version = [u32; 4];
const CURRENT: &str = concat!("v", env!("CARGO_PKG_VERSION"), "-rust.3");

pub enum Response {
    Current,
    Available(Release),
    Ready(Download),
}
pub struct Release {
    pub tag: String,
    version: Version,
    digest: String,
    size: u64,
}
pub struct Download {
    pub release: Release,
    path: TempPath,
}

fn version(tag: &str) -> Option<Version> {
    let (core, revision) = tag.strip_prefix('v')?.split_once("-rust.")?;
    let mut fields = core.split('.');
    let mut result = [0; 4];
    for (dest, field) in
        result
            .iter_mut()
            .zip([fields.next()?, fields.next()?, fields.next()?, revision])
    {
        *dest = field.parse().ok()?;
        if dest.to_string() != field {
            return None;
        }
    }
    (fields.next().is_none() && result[3] > 0).then_some(result)
}

fn parse(row: &Value) -> Option<Release> {
    if row["draft"] != false || row["prerelease"] != true {
        return None;
    }
    let tag = row["tag_name"].as_str()?;
    let version = version(tag)?;
    let mut matches = row["assets"]
        .as_array()?
        .iter()
        .filter(|a| a["name"] == NAME);
    let a = matches.next()?;
    let size = a["size"].as_u64()?;
    let digest = a["digest"].as_str()?.strip_prefix("sha256:")?;
    if matches.next().is_some()
        || !(1..=LIMIT).contains(&size)
        || digest.len() != 64
        || !digest.bytes().all(|c| c.is_ascii_hexdigit())
        || a["browser_download_url"] != format!("{ROOT}/{tag}/{NAME}")
    {
        return None;
    }
    Some(Release {
        tag: tag.into(),
        version,
        size,
        digest: digest.to_ascii_uppercase(),
    })
}

fn latest(data: &[u8]) -> Option<Release> {
    let list: Value = serde_json::from_slice(data).ok()?;
    list.as_array()?
        .iter()
        .filter_map(parse)
        .max_by_key(|r| r.version)
}
pub fn check() -> Result<Response, String> {
    let path = tempfile::NamedTempFile::new()
        .map_err(|_| CHECK_FAILED)?
        .into_temp_path();
    platform::fetch(&path, LIST, 2 * 1024 * 1024, 12).map_err(|_| CHECK_FAILED)?;
    let release = latest(&fs::read(path).map_err(|_| CHECK_FAILED)?).ok_or(CHECK_FAILED)?;
    Ok(if release.version > version(CURRENT).unwrap() {
        Response::Available(release)
    } else {
        Response::Current
    })
}
impl Release {
    fn verify(&self, path: &Path) -> io::Result<fs::File> {
        use std::os::windows::fs::MetadataExt;
        let meta = path.symlink_metadata()?;
        if !meta.is_file() || meta.file_attributes() & 0x400 != 0 || meta.len() != self.size {
            return Err(io::Error::other("Invalid update"));
        }
        platform::verify_download(path, &self.digest)
    }
    pub fn download(self) -> Result<Response, String> {
        let exe = std::env::current_exe().map_err(|_| DOWNLOAD_FAILED)?;
        let path = tempfile::NamedTempFile::new_in(exe.parent().ok_or(DOWNLOAD_FAILED)?)
            .map_err(|_| DOWNLOAD_FAILED)?
            .into_temp_path();
        platform::fetch(&path, &format!("{ROOT}/{}/{NAME}", self.tag), self.size, 60)
            .map_err(|_| DOWNLOAD_FAILED)?;
        self.verify(&path).map_err(|_| DOWNLOAD_FAILED)?;
        Ok(Response::Ready(Download {
            release: self,
            path,
        }))
    }
}
impl Download {
    pub fn restart(self) -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        self.swap(&exe, |path| {
            Command::new(path).arg("--after-update").spawn().map(|_| ())
        })
        .map_err(|_| "Не удалось запустить обновление.".into())
    }
    fn swap(self, exe: &Path, launch: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
        if self.release.version <= version(CURRENT).unwrap()
            || self.path.parent() != exe.parent()
            || exe.file_name().is_none_or(|name| {
                name.eq_ignore_ascii_case("SacredEqualizer.exe")
                    || name.eq_ignore_ascii_case("SacredEqualizerSetup.exe")
            })
        {
            return Err(io::Error::other("Invalid target"));
        }
        self.release.verify(&self.path)?;
        let backup = self.path.with_extension("rust.bak");
        if backup.try_exists()? {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        fs::rename(exe, &backup)?;
        if let Err(e) = self.path.persist_noclobber(exe) {
            if !exe.try_exists()? {
                fs::rename(&backup, exe)?;
            }
            return Err(e.error);
        }
        let result = self.release.verify(exe).and_then(|_guard| launch(exe));
        if let Err(e) = result {
            fs::rename(&backup, exe)?;
            return Err(e);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use sha2::{Digest, Sha256};
    fn candidate(tag: &str) -> Value {
        json!({"tag_name":tag,"draft":false,"prerelease":true,"assets":[{"name":NAME,"size":3,"digest":format!("sha256:{:x}",Sha256::digest(b"new")),"browser_download_url":format!("{ROOT}/{tag}/{NAME}")}]})
    }
    #[test]
    fn rejects_wrong_channel_and_ambiguous_assets() {
        let r = candidate("v3.0.10-rust.12");
        let mut draft = r.clone();
        draft["draft"] = json!(true);
        let mut wrong = r.clone();
        wrong["assets"][0]["browser_download_url"] = json!("https://example.org/other");
        let mut dup = r.clone();
        dup["assets"]
            .as_array_mut()
            .unwrap()
            .push(r["assets"][0].clone());
        for row in [
            draft,
            wrong,
            dup,
            candidate("v3.0.11"),
            candidate("v3.0.1-rust.1/../bad"),
        ] {
            assert!(parse(&row).is_none());
        }
        let data = json!([candidate("v3.0.9-rust.8"), r, candidate("v9.0.0")]);
        assert_eq!(
            latest(data.to_string().as_bytes()).unwrap().version,
            [3, 0, 10, 12]
        );
    }
    #[test]
    fn failed_restart_rolls_back_and_bad_payload_is_never_launched() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join(NAME);
        fs::write(&exe, b"old").unwrap();
        for payload in [b"bad", b"new"] {
            let path = tempfile::NamedTempFile::new_in(dir.path())
                .unwrap()
                .into_temp_path();
            fs::write(&path, payload).unwrap();
            let download = Download {
                release: parse(&candidate("v99.0.0-rust.4")).unwrap(),
                path,
            };
            let mut called = false;
            assert!(
                download
                    .swap(&exe, |_| {
                        called = true;
                        Err(io::Error::other("simulated"))
                    })
                    .is_err()
            );
            assert_eq!(called, payload == b"new");
            assert_eq!(fs::read(&exe).unwrap(), b"old");
        }
    }
}
