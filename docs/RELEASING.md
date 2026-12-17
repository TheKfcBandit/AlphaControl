# Builds and releases

| Workflow | Trigger | Output |
| --- | --- | --- |
| Tests | Push, pull request | Test results. No downloads |
| Nightly build | Manual | Workflow artifacts: Windows portable (x64, ARM64), Linux x64, macOS ARM64 |
| Release | Manual | GitHub release with all downloads, checksums and source |

## Nightly build

Actions > **Nightly build** > Run workflow, on `main`.

The artifacts are on the run's page (GitHub login required). A nightly build
identifies itself as, for example, `0.1.0 (nightly 391ec31)` under
Settings > Updates.

## Release

1. Set the new version in `Cargo.toml` (`[workspace.package] version`), run
   `cargo check` so `Cargo.lock` follows, commit, push, wait for the tests.
2. Actions > **Release** > Run workflow, on that commit. Enter the same
   version. Leave "draft" ticked.
3. The workflow refuses to run if the version does not match `Cargo.toml` or
   the release already exists. Otherwise it tests, builds, and creates a
   draft release tagged `v<version>` with:

   ```
   AlphaControl-<version>-windows-x64-setup.exe
   AlphaControl-<version>-windows-arm64-setup.exe
   AlphaControl-<version>-windows-x64-portable.zip
   AlphaControl-<version>-windows-arm64-portable.zip
   AlphaControl-<version>-linux-x64.tar.gz
   AlphaControl-<version>-linux-arm64.tar.gz
   AlphaControl-<version>-macos-x64.tar.gz
   AlphaControl-<version>-macos-arm64.tar.gz
   SHA256SUMS.txt
   ```

   GitHub adds the source as zip and tar.gz.
4. Review the draft, edit the notes, publish it.

Do not rename the files. The updater finds its download by these names.

## How the updater uses a release

Self-update is Windows only. Linux and macOS builds show the notification
with a link to the release page.

- It reads `releases/latest` of this repository, so drafts and pre-releases
  reach nobody.
- A copy is offered a release with a higher version number. A nightly build
  is also offered the release with the same number, because it was built
  before that release.
- Installed copies (a file `AlphaControl.installed` sits beside the exe, put
  there by the installer) take the `setup.exe` for their architecture and
  run it with `/SILENT /RELAUNCH=1`.
- Portable copies take the `portable.zip`, move the running executables
  aside as `*.old`, put the new ones in place and start them. The `*.old`
  files are deleted on the next start.
- A download is only used if its address is under this repository's
  releases and its SHA-256 matches `SHA256SUMS.txt` from the same release.
  That guards against a damaged or swapped file, not against a compromised
  GitHub account. Signing the builds would be the next step.

## Linux and macOS

- Linux: built on Ubuntu 22.04 (glibc 2.35), linked against the system
  OpenSSL 3. The archive contains both executables and the udev rule from
  `packaging/linux`.
- macOS: an ad-hoc signed `AlphaControl.app` and `alphactl`. Not notarized,
  so the quarantine attribute has to be removed after download.
- Neither has been tested with a camera. Bluetooth is not implemented there.

## The installer

`installer/AlphaControl.iss`, built with Inno Setup (already on GitHub's
Windows machines). It installs per user by default, without administrator
rights. Never change its `AppId`: that is how an update finds the existing
installation.
