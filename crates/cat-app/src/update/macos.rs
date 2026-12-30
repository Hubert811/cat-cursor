//! Keep the signature, icon and version in sync by installing an entire signed bundle.
use super::*;
use std::{ffi::CString, os::unix::ffi::OsStrExt, process::Command};

pub(super) fn install(app: &Path, data: &[u8], version: &str) -> Result<()> {
    let work = tempfile::tempdir()?;
    let file = work.path().join("update.dmg");
    fs::write(&file, data)?;
    install_image(app, &file, version)
}

fn run(command: &mut Command) -> Result<String> {
    let output = command.output()?;
    if !output.status.success() {
        return Err(format!(
            "{} failed: {}",
            command.get_program().to_string_lossy(),
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

fn signature_details(path: &Path) -> Result<String> {
    let output = Command::new("/usr/bin/codesign")
        .args(["--display", "--verbose=4"])
        .arg(path)
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "codesign could not read signature: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into());
    }
    Ok(String::from_utf8(output.stderr)?)
}

fn verify(path: &Path, team: &str, identifier: &str) -> Result<()> {
    let requirement = format!(
        r#"=identifier "{identifier}" and anchor apple generic and certificate leaf[subject.OU] = "{team}" and certificate leaf[field.1.2.840.113635.100.6.1.13] exists"#
    );
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict", "--deep", "-R", &requirement])
        .arg(path))?;
    Ok(())
}

fn verify_adhoc(path: &Path, identifier: &str) -> Result<()> {
    run(Command::new("/usr/bin/codesign")
        .args([
            "--verify",
            "--strict",
            "--deep",
            "-R",
            &format!(r#"=identifier "{identifier}""#),
        ])
        .arg(path))?;
    let details = signature_details(path)?;
    let teamless = details
        .lines()
        .filter_map(|s| s.strip_prefix("TeamIdentifier="))
        .all(|t| t == "not set");
    if !details.lines().any(|s| s == "Signature=adhoc") || !teamless {
        return Err("Expected an ad hoc signature without a team identifier".into());
    }
    Ok(())
}

fn verify_artifact(path: &Path, team: Option<&str>, identifier: &str) -> Result<()> {
    match team {
        Some(team) => verify(path, team, identifier),
        None => verify_adhoc(path, identifier),
    }
}

fn copy_from_image(image: &Path, candidate: &Path) -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mount = temp.path().join("volume");
    run(Command::new("/usr/bin/hdiutil")
        .args([
            "attach",
            "-readonly",
            "-quiet",
            "-nobrowse",
            "-noautoopen",
            "-mountpoint",
        ])
        .arg(&mount)
        .arg(image))?;
    let copy = run(Command::new("/usr/bin/ditto")
        .arg(mount.join("Custom Cursor.app"))
        .arg(candidate));
    run(Command::new("/usr/bin/hdiutil")
        .args(["detach", "-quiet"])
        .arg(&mount))?;
    copy.map(|_| ())
}

fn install_image(app: &Path, image: &Path, version: &str) -> Result<()> {
    if !app.symlink_metadata()?.is_dir() {
        return Err("Expected an installed application".into());
    }
    let details = signature_details(app)?;
    let team = details
        .lines()
        .find_map(|s| s.strip_prefix("TeamIdentifier="))
        .filter(|s| s.len() == 10 && s.bytes().all(|c| c.is_ascii_alphanumeric()));
    verify_artifact(app, team, "wang.neko-tail.cc")?;
    verify_artifact(image, team, "wang.neko-tail.cc.dmg")?;

    let stage = tempfile::tempdir_in(app.parent().ok_or("No application directory")?)?;
    let candidate = stage.path().join("Custom Cursor.app");
    copy_from_image(image, &candidate)?;
    verify_artifact(&candidate, team, "wang.neko-tail.cc")?;
    let plist = candidate.join("Contents/Info.plist");
    let found = run(Command::new("/usr/bin/plutil")
        .args(["-extract", "CCVersion", "raw", "-o", "-"])
        .arg(&plist))?;
    let bundle_id = run(Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleIdentifier", "raw", "-o", "-"])
        .arg(&plist))?;
    if found.trim() != version
        || bundle_id.trim() != "wang.neko-tail.cc"
        || !candidate
            .join("Contents/MacOS/cat-cursor")
            .symlink_metadata()?
            .is_file()
    {
        return Err("Unexpected macOS application version or layout".into());
    }
    let from = CString::new(candidate.as_os_str().as_bytes())?;
    let to = CString::new(app.as_os_str().as_bytes())?;
    // SAFETY: Both pointers remain NUL-terminated for the duration of this
    // single, same-volume exchange. Failure leaves the original app in place.
    if unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_SWAP) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{os::unix::fs::MetadataExt, path::PathBuf};

    // Run against the signed output of scripts/macos/package.sh in a temporary location.
    #[test]
    #[ignore = "requires CC_TEST_DMG signed with Developer ID"]
    fn signed_image_replaces_the_bundle_only_when_version_and_signature_match() {
        let dmg = std::path::PathBuf::from(std::env::var_os("CC_TEST_DMG").unwrap());
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("Renamed.app");
        copy_from_image(&dmg, &app).unwrap();
        let original = app.metadata().unwrap().ino();
        let version = env!("CARGO_PKG_VERSION");
        assert!(install_image(&app, &dmg, "0.0.0").is_err());
        let bad = dir.path().join("unsigned.dmg");
        fs::copy(&dmg, &bad).unwrap();
        assert!(
            Command::new("/usr/bin/codesign")
                .args([
                    "--force",
                    "--sign",
                    "-",
                    "--identifier",
                    "wang.neko-tail.cc.dmg"
                ])
                .arg(&bad)
                .status()
                .unwrap()
                .success()
        );
        assert!(install_image(&app, &bad, version).is_err());
        assert_eq!(app.metadata().unwrap().ino(), original);
        install(&app, &fs::read(&dmg).unwrap(), version).unwrap();
        assert_ne!(app.metadata().unwrap().ino(), original);
        assert!(
            Command::new("/usr/bin/codesign")
                .args(["--verify", "--strict", "--deep"])
                .arg(&app)
                .status()
                .unwrap()
                .success()
        );
    }

    fn make_adhoc_dmg(
        dir: &Path,
        name: &str,
        version: &str,
        bundle_id: &str,
        dmg_id: &str,
    ) -> PathBuf {
        let image = dir.join(format!("{name}-src"));
        let app = image.join("Custom Cursor.app");
        let macos = app.join("Contents/MacOS");
        fs::create_dir_all(&macos).unwrap();
        fs::copy(std::env::current_exe().unwrap(), macos.join("cat-cursor")).unwrap();
        fs::write(
            app.join("Contents/Info.plist"),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleIdentifier</key><string>{bundle_id}</string>
<key>CFBundleExecutable</key><string>cat-cursor</string>
<key>CFBundleName</key><string>Custom Cursor</string>
<key>CFBundleVersion</key><string>{version}</string>
<key>CFBundleShortVersionString</key><string>{version}</string>
<key>CCVersion</key><string>{version}</string>
</dict></plist>"#
            ),
        )
        .unwrap();
        run(Command::new("/usr/bin/codesign")
            .args(["--force", "--sign", "-", "--identifier", bundle_id])
            .arg(&app))
        .unwrap();
        let dmg = dir.join(format!("{name}.dmg"));
        run(Command::new("/usr/bin/hdiutil")
            .args(["create", "-fs", "HFS+", "-format", "UDZO", "-srcfolder"])
            .arg(&image)
            .arg(&dmg))
        .unwrap();
        run(Command::new("/usr/bin/codesign")
            .args(["--force", "--sign", "-", "--identifier", dmg_id])
            .arg(&dmg))
        .unwrap();
        dmg
    }

    #[test]
    fn adhoc_image_replaces_bundle_only_when_adhoc_version_and_identifiers_match() {
        let version = env!("CARGO_PKG_VERSION");
        let dir = tempfile::tempdir().unwrap();
        let good = make_adhoc_dmg(
            dir.path(),
            "good",
            version,
            "wang.neko-tail.cc",
            "wang.neko-tail.cc.dmg",
        );
        let installed = dir.path().join("Renamed.app");
        copy_from_image(&good, &installed).unwrap();
        let original = installed.metadata().unwrap().ino();

        assert!(install_image(&installed, &good, "0.0.0").is_err());
        assert_eq!(installed.metadata().unwrap().ino(), original);

        let wrong_dmg_id = make_adhoc_dmg(
            dir.path(),
            "wrong-dmg-id",
            version,
            "wang.neko-tail.cc",
            "com.example.other.dmg",
        );
        assert!(install(&installed, &fs::read(&wrong_dmg_id).unwrap(), version).is_err());
        assert_eq!(installed.metadata().unwrap().ino(), original);

        let wrong_bundle_id = make_adhoc_dmg(
            dir.path(),
            "wrong-bundle-id",
            version,
            "com.example.other",
            "wang.neko-tail.cc.dmg",
        );
        assert!(install(&installed, &fs::read(&wrong_bundle_id).unwrap(), version).is_err());
        assert_eq!(installed.metadata().unwrap().ino(), original);

        let unsigned_dir = dir.path().join("unsigned-installed");
        fs::create_dir(&unsigned_dir).unwrap();
        let unsigned_app = unsigned_dir.join("Plain.app");
        copy_from_image(&good, &unsigned_app).unwrap();
        run(Command::new("/usr/bin/codesign")
            .arg("--remove-signature")
            .arg(&unsigned_app))
        .unwrap();
        assert!(install(&unsigned_app, &fs::read(&good).unwrap(), version).is_err());

        install(&installed, &fs::read(&good).unwrap(), version).unwrap();
        assert_ne!(installed.metadata().unwrap().ino(), original);
        verify_adhoc(&installed, "wang.neko-tail.cc").unwrap();
    }

    #[test]
    #[ignore = "requires CC_TEST_DEV_ID_APP and CC_TEST_ADHOC_DMG"]
    fn developer_id_app_rejects_adhoc_update_without_downgrade() {
        let source = std::path::PathBuf::from(std::env::var_os("CC_TEST_DEV_ID_APP").unwrap());
        let dmg = std::path::PathBuf::from(std::env::var_os("CC_TEST_ADHOC_DMG").unwrap());
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("DevId.app");
        run(Command::new("/usr/bin/ditto").arg(&source).arg(&app)).unwrap();
        let original = app.metadata().unwrap().ino();
        assert!(install(&app, &fs::read(&dmg).unwrap(), "0.6.1").is_err());
        assert_eq!(app.metadata().unwrap().ino(), original);
    }
}
