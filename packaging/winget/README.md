# winget package

Manifests for the [Windows Package Manager](https://learn.microsoft.com/windows/package-manager/)
community repository, [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs). They install
the NSIS installer (`*_x64-setup.exe`) from the GitHub release, per user.

```powershell
winget install Lambdasz.AerialAnalyticsPlatform
```

The installer is not code-signed, so SmartScreen asks for confirmation on the first run.

## First submission (by hand)

1. Fill `InstallerSha256` in the installer manifest with the SHA-256 of the release `.exe`
   (`sha256sum aerial-analytics-platform_<version>_x64-setup.exe`, upper or lower case).
2. Fork `microsoft/winget-pkgs` (under `Lambdasz`, which the release job expects), copy
   `manifests/l/Lambdasz/AerialAnalyticsPlatform/<version>/` to the same path in the fork,
   and open a PR titled `New package: Lambdasz.AerialAnalyticsPlatform version <version>`.
3. Sign the Microsoft CLA when the bot asks. The validation pipeline installs the package in a
   Windows sandbox and scans it; a moderator then merges.

## Later versions

The `publish-winget` job in `.github/workflows/linux-release.yml` opens the PR for each new tag with
[winget-releaser](https://github.com/vedantmgoyal9/winget-releaser), once the first version is in
winget-pkgs. It needs a repository secret `WINGET_TOKEN`: a classic personal access token with the
`public_repo` scope from an account that can push to the `Lambdasz/winget-pkgs` fork. Without the
secret the job does nothing.
