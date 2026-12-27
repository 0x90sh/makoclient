# macOS

**State:** packaging and CI are written but have not been run, and nothing has been tested on a real Mac.

## What is built

`Mako Client.app` holds the Slint launcher (`Contents/MacOS/mako-launcher`) and the client next to it
(`Contents/MacOS/mako-client`, where the launcher looks for it). Both are universal (arm64 and x86_64), need macOS 11
or newer and use each target's default CPU. Symbols are not stripped, so crash backtraces keep their names.
`Info.plist` and the entitlements are in `tools/macos/`; the icon is made from `web/assets/mako-logo-512.png`. The
bundle identifier `eu.makomc.launcher` is the same as the name of the launcher's data folders.

```
rustup target add aarch64-apple-darwin x86_64-apple-darwin
tools/package-launcher-macos.sh              # universal
tools/package-launcher-macos.sh --arch arm64 # one architecture, about half the build time
```

The output is `.local/release/<version>/MakoClient-<version>-macos-<arch>.dmg` with `SHA256SUMS-macos`.

## CI and releases

The `macos` job in `ci.yml` runs clippy and the tests on an Apple silicon runner. `release-macos.yml` builds the disk
image and runs only by hand (`gh workflow run release-macos.yml --ref <branch>`, with `-f tag=v…` to attach it to a
release). It does not run when a release is published, so no untested disk image reaches players; that trigger comes
back once someone has tested the app on a real Mac.

## Signing and notarisation

Without secrets the app is signed ad-hoc. That is enough to run on Apple silicon, but macOS blocks a copy downloaded
with a browser until the player chooses Open Anyway under System Settings → Privacy & Security. `web/install.sh`
downloads with curl, which does not mark files as quarantined. An ad-hoc signature is new with every build, so macOS
may ask again for keychain or local network access after an update.

With an Apple Developer account, add these secrets to the GitHub environment `macos-release` and limit that
environment to `v*` tags (manual runs then need `--ref <tag>`):

| Secret | What |
| --- | --- |
| `MACOS_CERTIFICATE` | "Developer ID Application" certificate and private key, exported as .p12, base64 |
| `MACOS_CERTIFICATE_PASSWORD` | Password of that .p12 |
| `MACOS_NOTARY_APPLE_ID` | Apple ID used for notarisation |
| `MACOS_NOTARY_TEAM_ID` | Developer team ID |
| `MACOS_NOTARY_PASSWORD` | App-specific password of that Apple ID |

The certificate alone signs with Developer ID; all five also notarise and staple the app and the disk image.

## Not done

- No self-update and no update feed: the launcher has no signing key for macOS.
- To check on real Macs (Apple silicon and Intel): first start after a browser download, install with `install.sh`,
  Microsoft sign-in and the keychain, starting the game from the launcher, sound, LAN discovery, the icon.
