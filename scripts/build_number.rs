//! Writes `include/lime_build.h`: the version major.minor.number of this build, see docs/BUILD_NUMBER.md.
//!
//! Cargo runs it as the build script of lime-core. A host that compiles with rustc alone builds and runs it first:
//! `rustc --edition 2024 scripts/build_number.rs -o <program>`, then `<program> <folder of lime-core>`.

use std::path::{Path, PathBuf};
use std::process::{Command, exit};
use std::{env, fs, process};

const OUTPUT: &str = "include/lime_build.h";
/// The number takes five digits of `LIME_CORE_VERSION`.
const LIMIT: u32 = 100_000;

fn git(root: &Path, arguments: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(arguments)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .output()
        .map_err(|error| format!("git did not start: {error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// The commit of the folder. A source copy inside the repository of a host must not get the data of the host.
fn head(root: &Path) -> Result<String, String> {
    if !git(root, &["rev-parse", "--show-prefix"])?.is_empty() {
        return Err("the folder is not the top of its own Git checkout".into());
    }
    git(root, &["rev-parse", "HEAD"])
}

/// The number of commits and the commit. This is the one place that says what the number is.
fn from_git(root: &Path) -> Result<(u32, String), String> {
    let commit = head(root)?;
    if git(root, &["rev-parse", "--is-shallow-repository"])? == "true" {
        return Err("the clone is shallow, so it cannot count the commits (use `git fetch --unshallow`, or fetch-depth 0 in CI)".into());
    }
    let number = git(root, &["rev-list", "--count", "HEAD"])?;
    let number = number.parse().map_err(|_| format!("git gave no number: {number}"))?;
    Ok((number, commit))
}

/// The number from Git, else from the variable LIME_CORE_BUILD
fn number(root: &Path) -> Result<(u32, String), String> {
    let found = from_git(root).or_else(|reason| match env::var("LIME_CORE_BUILD") {
        Ok(text) => match text.trim().parse() {
            // A shallow clone knows its commit.
            Ok(number) => Ok((number, head(root).unwrap_or("unknown".into()))),
            Err(_) => Err(format!("LIME_CORE_BUILD is not a number: {text}")),
        },
        Err(_) => Err(format!("no build number: {reason}. Without Git, set LIME_CORE_BUILD to the number of commits of this source")),
    })?;
    if !(1..LIMIT).contains(&found.0) {
        return Err(format!("the build number {} is not from 1 to {}", found.0, LIMIT - 1));
    }
    Ok(found)
}

/// major and minor of `version` in Cargo.toml
fn release(root: &Path) -> Result<(u32, u32), String> {
    let manifest = fs::read_to_string(root.join("Cargo.toml")).map_err(|error| format!("Cargo.toml: {error}"))?;
    let version = manifest.lines().find_map(|line| line.strip_prefix("version = \"")).ok_or("Cargo.toml has no version")?;
    let mut parts = version.split('.').map(|part| part.parse::<u32>());
    match (parts.next(), parts.next()) {
        (Some(Ok(major)), Some(Ok(minor))) if major <= 200 && minor < 100 => Ok((major, minor)),
        _ => Err(format!("Cargo.toml has a wrong version: {version}")),
    }
}

fn write(root: &Path) -> Result<String, String> {
    let (major, minor) = release(root)?;
    let (number, commit) = number(root)?;
    let version = major * 10_000_000 + minor * 100_000 + number;
    let text = format!(
        "\u{feff}/* Written by scripts/build_number.rs. Do not edit. Git ignores this file. */\n\
         #define LIME_CORE_VERSION {version}\n\
         #define LIME_CORE_VERSION_TEXT \"{major}.{minor}.{number}\"\n\
         #define LIME_CORE_COMMIT \"{commit}\"\n"
    );
    let output = root.join(OUTPUT);
    // The same content keeps its date, so nothing is built again. A rename lets two builds run at the same time.
    if fs::read_to_string(&output).ok().as_deref() != Some(text.as_str()) {
        let part = output.with_extension(format!("{}.tmp", process::id()));
        fs::write(&part, &text).and_then(|_| fs::rename(&part, &output)).map_err(|error| format!("{OUTPUT}: {error}"))?;
    }
    Ok(format!("lime-core {major}.{minor}.{number} ({commit})"))
}

/// Tell Cargo when the number can be another one.
fn watch(root: &Path) {
    println!("cargo:rerun-if-env-changed=LIME_CORE_BUILD");
    for file in ["scripts/build_number.rs", "Cargo.toml", OUTPUT] {
        println!("cargo:rerun-if-changed={file}");
    }
    let branch = git(root, &["symbolic-ref", "-q", "HEAD"]).unwrap_or_default();
    for name in ["HEAD", "logs/HEAD", "packed-refs", "shallow", &branch] {
        if name.is_empty() {
            continue;
        }
        if let Ok(path) = git(root, &["rev-parse", "--git-path", name]) {
            let path = root.join(path);
            if path.is_file() {
                println!("cargo:rerun-if-changed={}", path.display());
            }
        }
    }
}

fn main() {
    let cargo = env::var_os("CARGO_MANIFEST_DIR");
    let from_cargo = cargo.is_some() && env::var_os("OUT_DIR").is_some();
    let root = env::args_os().nth(1).or(cargo).map_or_else(|| PathBuf::from("."), PathBuf::from);
    if from_cargo {
        watch(&root);
    }
    match write(&root) {
        Ok(record) if !from_cargo => println!("{record}"),
        Ok(_) => {}
        Err(error) => {
            eprintln!("lime-core: {error}.");
            exit(1);
        }
    }
}
