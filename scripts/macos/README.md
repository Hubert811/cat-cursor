# Custom Cursor for macOS

Run `scripts/macos/package.sh` from the repository root on an Apple silicon Mac with the Rust toolchain, Python 3 and Xcode command line tools. The script builds the Rust binary, converts the pixel cat to an icon at all standard sizes, signs the menu bar app and creates a drag-to-install DMG. It mounts the image read-only, copies the app to a temporary folder and checks the signature, metadata and CLI before placing the DMG in `dist/`.

Local builds use an ad hoc signature by default. For a distribution build, set `CC_SIGN_IDENTITY` to your Developer ID Application identity before running the script. This enables secure timestamps for the app and disk image. Signing a build does not submit it to Apple for notarization.

## Test a signed build

Set `CC_TEST_DMG` to the absolute path of the signed DMG built from this checkout.

```sh
scripts/macos/check-dmg.sh "$CC_TEST_DMG"
cargo test --locked -p cat-app signed_image_replaces -- --ignored
```

The update test exercises the bundle swap on an isolated copy, including rejection of an unexpected version and an ad hoc image. It leaves the installed app and user settings untouched.

## Release assets

Keep both `cat-cursor-v<VERSION>-macos-arm64.dmg` and `cat-cursor-v<VERSION>-macos-arm64.tar.gz` in the same stable release on `Hubert811/cat-cursor` alongside the Windows and Linux archives. The standalone updater expects the flat tarball. In-app updates fetch releases from `Hubert811/cat-cursor` and check the release asset URL, size and SHA-256 before swapping the app. For a Developer ID build, the app updater requires the DMG and candidate bundle to match the installed team and Developer ID certificate chain. For an ad hoc build (no team identifier), it requires both the installed app, the DMG and the candidate bundle to carry valid ad hoc signatures with identifiers `wang.neko-tail.cc` and `wang.neko-tail.cc.dmg`. In both modes it checks `CFBundleIdentifier` and the embedded `CCVersion` before swapping. An ad hoc update never replaces a Developer ID installation. Keep configuration and skins outside the bundle.

For a public release, complete notarization and staple the ticket to the DMG before recording its final checksum. Verify the final image again after stapling.
