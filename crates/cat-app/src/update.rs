//! Fetch only official stable releases, stage the verified executable next to
//! the running binary and switch it for the next launch. Never extract paths.
use std::{
    fs,
    io::{Cursor, Read, Write},
    path::Path,
    sync::Mutex,
};

use crate::{skins::Result, workshop};
use semver::Version;
use serde::Deserialize;

const LATEST: &str = "https://api.github.com/repos/enorsona/cat-cursor/releases/latest";
const DOWNLOAD: &str = "https://github.com/enorsona/cat-cursor/releases/download";
const MAX_BYTES: usize = 64 * 1024 * 1024;

// A second check in the same session must not undo an already staged update.
static STAGED: Mutex<Option<Version>> = Mutex::new(None);

#[derive(Clone, Copy)]
enum Target {
    Linux,
    Mac,
    Windows,
}

impl Target {
    fn current() -> Result<Self> {
        match (std::env::consts::OS, std::env::consts::ARCH) {
            ("macos", "aarch64") => Ok(Self::Mac),
            ("linux", "x86_64") => Ok(Self::Linux),
            ("windows", "x86_64") => Ok(Self::Windows),
            _ => Err("No official update for this platform".into()),
        }
    }

    fn suffix(self) -> &'static str {
        match self {
            Self::Linux => "linux-x86_64.tar.gz",
            Self::Mac => "macos-arm64.tar.gz",
            Self::Windows => "windows-x86_64.zip",
        }
    }

    fn binary(self) -> &'static str {
        if matches!(self, Self::Windows) {
            "cat-cursor.exe"
        } else {
            "cat-cursor"
        }
    }

    // Catch a mislabeled release before replacing a working installation.
    fn matches(self, data: &[u8]) -> bool {
        if data.len() < 64 {
            return false;
        }
        match self {
            Self::Linux => data.starts_with(b"\x7fELF\x02\x01") && data[18..20] == [62, 0],
            Self::Mac => data.starts_with(b"\xcf\xfa\xed\xfe\x0c\x00\x00\x01"),
            Self::Windows => {
                let pe = u32::from_le_bytes(data[60..64].try_into().unwrap()) as usize;
                data.starts_with(b"MZ")
                    && data
                        .get(pe..)
                        .is_some_and(|b| b.starts_with(b"PE\0\0\x64\x86"))
            }
        }
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: usize,
    digest: Option<String>,
    browser_download_url: String,
}

impl Release {
    fn newer_than(&self, current: &Version) -> Result<Option<Version>> {
        if self.draft || self.prerelease {
            return Ok(None);
        }
        let version = Version::parse(
            self.tag_name
                .strip_prefix('v')
                .ok_or("Expected a v-prefixed version")?,
        )?;
        Ok(
            (version.pre.is_empty() && version.build.is_empty() && version > *current)
                .then_some(version),
        )
    }

    fn asset(&self, target: Target) -> Result<&Asset> {
        let name = format!("cat-cursor-{}-{}", self.tag_name, target.suffix());
        let url = format!("{DOWNLOAD}/{}/{name}", self.tag_name);
        let mut matches = self.assets.iter().filter(|a| a.name == name);
        let asset = matches.next().ok_or("Missing platform asset")?;
        let digest = asset
            .digest
            .as_deref()
            .and_then(|d| d.strip_prefix("sha256:"))
            .ok_or("Release lacks a SHA-256 digest")?;
        if matches.next().is_some()
            || asset.browser_download_url != url
            || asset.state != "uploaded"
            || !(1..=MAX_BYTES).contains(&asset.size)
            || digest.len() != 64
            || !digest.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err("Invalid GitHub release asset".into());
        }
        Ok(asset)
    }
}

impl Asset {
    fn executable(&self, data: &[u8], target: Target) -> Result<Vec<u8>> {
        let checksum = format!("sha256:{}", workshop::digest(data));
        if self.size != data.len() || self.digest.as_ref() != Some(&checksum) {
            return Err("Release size or SHA-256 mismatch".into());
        }
        let mut binary = Vec::new();
        let mut read = |name: &[u8], size: u64, file: &mut dyn Read| -> Result<()> {
            if name.is_empty()
                || name == b"."
                || name == b".."
                || name.iter().any(|c| matches!(c, b'/' | b'\\' | b':' | 0))
            {
                return Err("Unexpected path inside release".into());
            }
            if name == target.binary().as_bytes() {
                if !binary.is_empty() || !(1..=MAX_BYTES as u64).contains(&size) {
                    return Err("Invalid executable entry".into());
                }
                file.take(size + 1).read_to_end(&mut binary)?;
                if binary.len() as u64 != size || !target.matches(&binary) {
                    return Err("Incorrect executable format".into());
                }
            }
            Ok(())
        };
        if matches!(target, Target::Windows) {
            let mut zip = zip::ZipArchive::new(Cursor::new(data))?;
            if zip.len() > 128 {
                return Err("Too many ZIP entries".into());
            }
            for i in 0..zip.len() {
                let mut file = zip.by_index(i)?;
                if !file.is_file() || file.is_symlink() || file.encrypted() {
                    return Err("Expected a regular file inside ZIP".into());
                }
                let name = file.name_raw().to_vec();
                read(&name, file.size(), &mut file)?;
            }
        } else {
            let decoded = flate2::read::GzDecoder::new(data).take(2 * MAX_BYTES as u64);
            let mut tar = tar::Archive::new(decoded);
            for (i, entry) in tar.entries()?.enumerate() {
                let mut file = entry?;
                if i >= 128 || !file.header().entry_type().is_file() {
                    return Err("Unexpected tar entry".into());
                }
                let name = file.path_bytes().into_owned();
                read(&name, file.size(), &mut file)?;
            }
        }
        if binary.is_empty() {
            return Err("Missing executable".into());
        }
        Ok(binary)
    }
}

fn replace(destination: &Path, data: &[u8]) -> Result<()> {
    let parent = destination.parent().ok_or("No executable directory")?;
    if !fs::symlink_metadata(destination)?.is_file() {
        return Err("Expected a regular executable".into());
    }
    let mut stage = tempfile::NamedTempFile::new_in(parent)?;
    stage.write_all(data)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        stage
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o755))?;
    }
    stage.as_file().sync_all()?;
    #[cfg(target_os = "macos")]
    if !std::process::Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict"])
        .arg(stage.path())
        .output()?
        .status
        .success()
    {
        return Err("macOS signature verification failed".into());
    }
    #[cfg(not(windows))]
    stage.persist(destination)?;
    #[cfg(windows)]
    {
        // Try atomic replacement first. A running Windows image may be
        // renamed but cannot always be overwritten.
        let stage = match stage.persist(destination) {
            Ok(_) => return Ok(()),
            Err(error) if matches!(error.error.raw_os_error(), Some(5 | 32)) => error.file,
            Err(error) => return Err(error.into()),
        };
        let old = tempfile::tempdir_in(parent)?;
        let backup = old.path().join("cat-cursor.exe");
        fs::rename(destination, &backup)?;
        if let Err(error) = stage.persist_noclobber(destination) {
            if let Err(restore) = fs::rename(&backup, destination) {
                let _ = old.keep();
                return Err(format!(
                    "Update failed ({error}), restore failed ({restore}), backup at {}",
                    backup.display()
                )
                .into());
            }
            return Err(error.into());
        }
    }
    Ok(())
}

pub fn check(install: bool) -> Result<Option<String>> {
    let release: Release = serde_json::from_slice(&workshop::release(LATEST, 1024 * 1024)?)?;
    let mut staged = STAGED.lock().map_err(|_| "Update interrupted")?;
    let current = Version::parse(env!("CARGO_PKG_VERSION"))?;
    let Some(version) = release.newer_than(staged.as_ref().unwrap_or(&current))? else {
        return Ok(None);
    };
    let target = Target::current()?;
    let asset = release.asset(target)?;
    if install {
        let exe = std::env::current_exe()?;
        if exe.file_name().and_then(|s| s.to_str()) != Some(target.binary()) {
            return Err("Only the installed cat-cursor executable can be updated".into());
        }
        let before = fs::metadata(&exe)?.modified()?;
        let data = workshop::release(&asset.browser_download_url, asset.size)?;
        let binary = asset.executable(&data, target)?;
        if fs::metadata(&exe)?.modified()? != before {
            return Err("Installation changed during download".into());
        }
        replace(&exe, &binary)?;
        *staged = Some(version.clone());
    }
    Ok(Some(version.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::GzEncoder};

    fn mock_release(archive: &[u8]) -> Release {
        let name = "cat-cursor-v1.2.3-linux-x86_64.tar.gz".to_string();
        Release {
            tag_name: "v1.2.3".into(),
            draft: false,
            prerelease: false,
            assets: vec![Asset {
                state: "uploaded".into(),
                browser_download_url: format!("{DOWNLOAD}/v1.2.3/{name}"),
                name,
                size: archive.len(),
                digest: Some(format!("sha256:{}", workshop::digest(archive))),
            }],
        }
    }

    fn tarball(names: &[&str]) -> Vec<u8> {
        let mut archive = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
        for name in names {
            let mut data = [0; 64];
            data[..6].copy_from_slice(b"\x7fELF\x02\x01");
            data[18] = 62;
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            archive.append_data(&mut header, name, &data[..]).unwrap();
        }
        archive.into_inner().unwrap().finish().unwrap()
    }

    #[test]
    fn stable_releases_only_and_never_downgrade() {
        let mut release = mock_release(b"test");
        assert!(
            release
                .newer_than(&Version::new(1, 2, 2))
                .unwrap()
                .is_some()
        );
        assert!(
            release
                .newer_than(&Version::new(1, 2, 3))
                .unwrap()
                .is_none()
        );
        assert!(
            release
                .newer_than(&Version::new(1, 3, 0))
                .unwrap()
                .is_none()
        );
        release.draft = true;
        assert!(
            release
                .newer_than(&Version::new(1, 2, 2))
                .unwrap()
                .is_none()
        );
        release.draft = false;
        release.tag_name = "v1.2.3-rc.1".into();
        assert!(
            release
                .newer_than(&Version::new(1, 2, 2))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn download_url_and_digest_are_both_mandatory() {
        let bytes = tarball(&["cat-cursor", "README.md"]);
        let mut release = mock_release(&bytes);
        let asset = release.asset(Target::Linux).unwrap();
        assert_eq!(asset.executable(&bytes, Target::Linux).unwrap().len(), 64);
        let mut corrupted = bytes.clone();
        corrupted[4] ^= 1;
        assert!(asset.executable(&corrupted, Target::Linux).is_err());
        assert!(release.asset(Target::Mac).is_err());
        release.assets[0].browser_download_url = "https://example.org/unrelated".into();
        assert!(release.asset(Target::Linux).is_err());
        let mut release = mock_release(&bytes);
        release.assets[0].digest = None;
        assert!(release.asset(Target::Linux).is_err());
    }

    #[test]
    fn archives_cannot_supply_paths_or_duplicate_binaries() {
        for names in [
            vec!["cat-cursor", "subdir/other"],
            vec!["cat-cursor", "cat-cursor"],
            vec!["other"],
        ] {
            let bytes = tarball(&names);
            let release = mock_release(&bytes);
            assert!(
                release
                    .asset(Target::Linux)
                    .unwrap()
                    .executable(&bytes, Target::Linux)
                    .is_err()
            );
        }
    }

    #[test]
    fn staged_replacement_only_touches_the_test_executable() {
        let dir = tempfile::tempdir().unwrap();
        let dst = dir.path().join(Target::current().unwrap().binary());
        fs::write(&dst, b"old version").unwrap();
        let config = dir.path().join("config.toml");
        fs::write(&config, b"user settings").unwrap();
        let data = fs::read(std::env::current_exe().unwrap()).unwrap();
        replace(&dst, &data).unwrap();
        assert_eq!(fs::metadata(&dst).unwrap().len(), data.len() as u64);
        assert_eq!(fs::read(config).unwrap(), b"user settings");
        #[cfg(target_os = "macos")]
        {
            assert!(replace(&dst, b"invalid Mach-O").is_err());
            assert_eq!(fs::metadata(&dst).unwrap().len(), data.len() as u64);
        }
    }
}
