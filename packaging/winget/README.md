# winget manifests

Templates for `BarisTanriverdi.Yardmaster` (manifest schema 1.10.0), the Windows app's
per-user NSIS installer. The release workflow renders them with `packaging/render.sh`
and attaches `winget-manifests.zip` to every release. Nothing is submitted to winget
automatically.

To submit a stable release:

1. Download `winget-manifests.zip` from the release and unzip it into an empty folder.
2. On Windows: `winget validate --manifest <folder>`, then optionally
   `winget install --manifest <folder>` (after
   `winget settings --enable LocalManifestFiles` as administrator).
3. Fork `microsoft/winget-pkgs`, copy the three files to
   `manifests/b/BarisTanriverdi/Yardmaster/<version>/`, and open a pull request.
   Or run `wingetcreate submit <folder>`; for later versions,
   `wingetcreate update BarisTanriverdi.Yardmaster --version <version> --urls <setup.exe URL> --submit`.

Pre-releases are not submitted. Full release steps: `docs/release.md`.
