# Builds and releases

Nothing here runs on its own. Pushes are only tested.

| Workflow | Started | Produces |
| --- | --- | --- |
| CI | every push and pull request | test results; nothing to download |
| Nightly build | by hand | installers and portable folders for x64 and ARM64, as workflow artifacts |
| Release | by hand | a GitHub release with installers, portable zips, checksums and source |

## Nightly build

Actions > **Nightly build** > Run workflow, on `main`.

The README's nightly links go through nightly.link to the artifacts of the
latest successful run. A nightly build calls itself, for example,
`0.1.0 (nightly 391ec31)` under Settings > Updates.

## Release

1. Set the new version in `Cargo.toml` (`[workspace.package] version`), run
   `cargo check` so `Cargo.lock` follows, commit, push, wait for CI.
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
   SHA256SUMS.txt
   ```

   GitHub adds the source as zip and tar.gz.
4. Look the draft over, edit the notes, publish it.

Do not rename the files. The updater finds its download by these names.

## How the updater uses a release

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

## The installer

`installer/AlphaControl.iss`, built with Inno Setup (already on GitHub's
Windows machines). It installs per user by default, without administrator
rights. Never change its `AppId`: that is how an update finds the existing
installation.
