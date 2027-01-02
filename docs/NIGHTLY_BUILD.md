# The nightly package of lime-core

GitHub Actions builds lime-core one time. The nightly builds of DIME 2 and LIME 7 use these files. There is no GitHub release and no tag. The package is in the lime-core repository.

## 1. Design

| Part | File |
|---|---|
| Workflow, started by a person | `.github/workflows/nightly.yml` |
| Build, check, publish, fetch | `scripts/nightly_package.py` |
| Targets and forms. Change a form here. | `scripts/nightly_targets.json` |

1. Start the workflow with a full commit ID of `jrywu/lime-core-common`.
2. The workflow builds all zips on GitHub runners. It checks the version, the commit, and the SHA-256 values.
3. It keeps the artifact `lime-core-nightly` for 14 days.
4. Test that artifact.
5. Start the workflow again with `publish_run`. This run builds nothing. It puts the same files on the branch `nightly-package`.

The publish job checks that the named run of this workflow was successful. It cannot check that a person tested the files.

### Why a separate branch

The version number of lime-core is the number of commits of the source commit. The package commit is not in the history of that commit. Thus it changes no version number, and `jrywu/lime-core-common` does not move.

The branch `nightly-package` has one commit without a parent. Each publish replaces it and keeps the three newest packages (`keep` in the targets file).

```
index.json
packages/<source commit>/manifest.json
packages/<source commit>/<name>.zip
```

### Size

- The size of one package is in section 6.
- Each night adds one package. The oldest of the three leaves the branch. The branch does not grow after three nights.
- GitHub removes objects without a reference at a time that we do not control. The repository size on GitHub can be larger for some time.
- A full clone gets all branches. `actions/checkout` with `fetch-depth: 0` does this too, also for a submodule. Thus each such clone downloads up to three packages. To prevent this, set the branch name to a ref outside `refs/heads`. This is not done.
- GitHub refuses a file of 100 MB or more. The publish step checks this.

## 2. Contents

| Zip | Contents |
|---|---|
| `windows-x86`, `-x64`, `-arm64`, `-arm64ec` | `dime-release`, `dime-debug`, `tests-release`, `tests-debug` (`lime_core.lib`). x86 also has `settings-release` and `settings-debug`. |
| `android-arm64-v8a`, `-armeabi-v7a`, `-x86_64`, `-x86` | `lib/liblime_core.a`, `include/sqlite3.h` of the bundled SQLite |
| `ios` | `iphoneos-arm64`, `iphonesimulator-arm64`, `iphonesimulator-x86_64` (`liblime_core.a`), minimum 16.0 |
| `macos` | `universal/liblime_core.a` for arm64 and x86_64, minimum 13.0 |
| `common` | `emoji.bin`, `desktop.sql`, `scripts/*.py`, two test text files, the license files |

Each zip has `include/` with all headers and `lime_build.h` of the same build.

`manifest.json` has `commit`, `version`, `rust`, `run`, and the size and SHA-256 of each zip.

## 3. One build cannot give one library

One workflow run serves all programs. One library file cannot.

| Program | Compiler | Features and cfg | Windows CRT, Release |
|---|---|---|---|
| `DIME.dll` (x86, x64, ARM64, ARM64EC) | `rustc` | none | static (`+crt-static`) |
| `DIMETests` (same targets) | `rustc` | `--cfg feature="model-tests"` | dynamic |
| `DIMESettings` (x86 only) | `cargo` | `backup` | static |
| LIME | `cargo` | `backup,continuous` | none |

- `DIME.dll` and `DIMETests` must not share a library. The test functions must not be in `DIME.dll`.
- Release uses `opt-level=3`. Debug uses the defaults of `rustc`. `DIMESettings` uses the release profile of Cargo in both configurations, with other flags for Debug.
- The crate types in `Cargo.toml` are `cdylib` and `staticlib`. Each app links a static library.
- The toolchain is Rust 1.100.1.
- The path remaps make panic messages show `lime-core/` and `cargo`.
- All data files that DIME needs are in the library (`include_bytes!` and `include_str!`).
- The native libraries that DIME links (`ntdll.lib` and others) do not change.
- The ARM64X link of `DIME.dll` needs the ARM64 and the ARM64EC library.

## 4. Fetch and verify

The repository is public. GitHub Actions and Xcode Cloud need no secret.

The app takes the commit of its submodule. It does not use `latest`.

```
https://raw.githubusercontent.com/jrywu/lime-core/nightly-package/packages/<commit>/manifest.json
https://raw.githubusercontent.com/jrywu/lime-core/nightly-package/packages/<commit>/<name>.zip
```

The same steps with the script:

```
python scripts/nightly_package.py fetch windows-x64 --commit <commit> --out <folder>
```

The script checks these items:

1. The manifest names the commit.
2. The SHA-256 of the zip agrees with the manifest.
3. `lime_build.h` in the zip has the same version and commit.

The script is only in a lime-core commit that contains this change. An app with an older pin needs a copy of these steps.

The manifest and the zips come from the same place. The SHA-256 finds a damaged file. It does not protect against a person who can write to the branch.

### How an app nightly knows that the package is ready

`manifest.json` for the commit exists on the branch only after a successful publish. One push adds the manifest and all zips together.

- An HTTP 404 means that the package is not ready, or that it left the branch.
- GitHub can cache a raw URL for some minutes.
- In that case the app builds lime-core from its submodule, as it does now. Alternatively, the app job waits and tries again.
- Nothing starts the app nightlies automatically. A person starts them after the publish.

## 5. Changes in each app

### DIME (not done)

1. Add a step that fetches `windows-<arch>.zip` for the commit of `src/rust`.
2. Copy `include/lime_build.h` to `src/rust/include/`.
3. In `src/RustStore.props`, copy the library of the correct form to `$(IntDir)lime_core.lib`, and skip `CompileRustStore`. Use `tests-*` for `DIMETests` and `dime-*` for `DIME`. The ARM64X link then finds the ARM64 library at its present path.
4. In `src/RustBackup.props`, point `RustBackupLib` at `settings-*`, and skip `CompileRustBackup`.
5. Skip `WriteLimeBuildHeader` when the package is in use.
6. Keep the build from source as the default for development and as the fallback.

The license files and `New-DimeNotice.ps1` still read `src/rust`. Keep the submodule.

### LIME (forms confirmed by LIME, changes not done)

1. In `scripts/build_lime_core.py`, add a path that fetches `android-<abi>` or `ios` in place of `cargo rustc`.
2. Android: link `lib/liblime_core.a` into `liblimecore.so` with `include/sqlite3.h`. Keep the mark file and the page size of 16 KB.
3. iOS: join the simulator libraries with `lipo`, then add the mark file.
4. macOS: use `universal/liblime_core.a` in `scripts/build_macos_core.sh`.
5. Xcode Cloud: fetch in `ci_post_clone.sh`.
6. Keep the build from source as the fallback.

## 6. State

### Sizes

SIZES

### Not done

- The workflow did not run on GitHub.
- The iOS and macOS builds were not tried. There is no Apple computer for the local tests.
- No app links a package library. DIME and LIME are not changed.
- A comparison of a package library with a library that DIME builds is not done.

## 7. Open questions

1. GitHub offers a manual start only for a workflow that is on the default branch. `nightly.yml` must be on `main`. `main` is behind `jrywu/lime-core-common`.
2. Can the branch rules of the repository block the force push to `nightly-package`?
3. DIME and LIME pin different lime-core commits now. One package serves both only if both pin the same commit. Who selects it?
4. Is the manual test between build and publish correct for an unattended nightly? The app nightlies cannot use the package before the publish.
5. Does LIME need a debug or a test form of the library?
