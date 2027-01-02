# The version of lime-core

## Form

The version is major.minor.number, for example 0.9.559.

- **major.minor** is the target of a release. `version` in `Cargo.toml` holds it. Change it for a new target.
- **number** is the result of `git rev-list --count HEAD`. Nobody edits it.
- `LIME_CORE_VERSION` is major * 10000000 + minor * 100000 + number. Version 0.9.559 is 900559.

The third part of `version` in `Cargo.toml` and in `Cargo.lock` stays 0. A new value for each commit would change both files in each commit.

The database keeps its own version numbers.

## Mechanism

`scripts/build_number.rs` writes `include/lime_build.h`. The path is always this one in the lime-core folder, for every host. Git ignores this file, so a build changes no tracked file. It has `LIME_CORE_VERSION`, `LIME_CORE_VERSION_TEXT`, and `LIME_CORE_COMMIT`.

- Cargo runs the script as the build script of the crate.
- `lime_version.h` includes `lime_build.h`, so a C or C++ host sees the number.
- `src/version.rs` reads the number from the same file. `lime_core_version()` returns it.

The script takes the number from Git. The folder of lime-core must be the top of its own checkout. A submodule is correct.

If Git cannot give the number, the script uses the environment variable `LIME_CORE_BUILD`. `LIME_CORE_COMMIT` is then the commit of the checkout, or `unknown` without Git. This occurs without Git, in a source copy without `.git`, and in a shallow clone. Without the variable, the build fails and tells the reason.

The function `from_git` in the script is the one place that defines the number.

## What each host must do

1. Fetch the full history of lime-core. In `actions/checkout`, set `fetch-depth: 0`. A submodule gets the same depth.
2. Write `lime_build.h` before you compile C or C++ code that includes a lime-core header. Take the headers and the library from the same build.
3. Keep the check at the start: compare `lime_core_version()` with `LIME_CORE_VERSION`.
4. Put `LIME_CORE_VERSION_TEXT` and `LIME_CORE_COMMIT` in the build record.
5. Do not write a fixed version number in host code or in host tests.
6. For a source package without `.git`, set `LIME_CORE_BUILD` to the number of its commit.

A host that builds with Cargo gets step 2 from `cargo build`. Run it before the C, C++, or Swift compile.

A host that compiles with rustc alone does these two commands first, with the lime-core folder `src\rust`:

```
rustc --edition 2024 src\rust\scripts\build_number.rs -o %TEMP%\lime_build_number.exe
%TEMP%\lime_build_number.exe src\rust
```

Run the program for each build. It changes `lime_build.h` only if the content changes. It prints the version and the commit.

## DIME

1. In `src/RustStore.props`, add a target that runs the two commands. It runs before `CompileRustStore` and before `ClCompile`, each time. A program in the build folder can be blocked by a Windows application control policy, so the example uses `%TEMP%`.
2. Add `$(RustStoreSource)..\include\lime_build.h` to `RustStoreInputs`.
3. `RustBackup.props` uses Cargo. Add `scripts\build_number.rs` and `.git` state to its inputs, or let Cargo run each time. With the present `Inputs`, a new commit that changes no listed file does not start Cargo, and the library keeps the old number.
4. Projects that build DIME.dll and DIMESettings in parallel can run the program at the same time. Give each project its own program file name.
5. Set `fetch-depth: 0` in each job that checks out the submodule, also in `DIME_tests.yml`.
6. Do the same two commands in each script that compiles `src/rust/src/lib.rs` with rustc, for example `build_common_database_test.ps1`. A script that compiles an old commit does them only if `scripts/build_number.rs` exists.

## LIME

1. Run `cargo build` before the compile of the code that includes the headers (Gradle or Xcode build phase).
2. If a step copies the headers to another folder, copy `lime_build.h` too.
3. Fetch the full history in CI and in Xcode Cloud. Unshallow the submodule before `cargo build`.
4. The build writes into the lime-core folder. If Xcode script sandboxing is on, permit the output `include/lime_build.h`.
5. Compute the check name from `Cargo.toml` and `include/` after `cargo build` (see below).

## A hash of `include/`

The number is in `include/lime_build.h`. A hash of all files in `include/` catches a new commit if the host computes it after the build of the library. The file is then in the folder and has the number and the commit.

A hash of tracked files only (for example from `git ls-files`) does not catch it. Add `include/lime_build.h` or `LIME_CORE_VERSION_TEXT` to such a check name. `Cargo.toml` gives major.minor only: its third part stays 0.

## What the number cannot see

- Changes without a commit keep the number.
- Two branches can have the same number for different code. Use the commit to tell them apart.
- A rebase or a squash can give a lower number.

## Sync data

The sync text `sync_last` in the database of a device contains `LIME_CORE_VERSION`. After each new version, the first sync run is a full run. The common file and the database versions do not change.
