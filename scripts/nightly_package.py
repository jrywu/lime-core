#!/usr/bin/env python3
"""Makes, checks, publishes, and fetches the nightly packages of lime-core. See docs/NIGHTLY_BUILD.md.

  plan                                            prints the job matrix for GitHub
  build PACKAGE --source DIR --out DIR            builds one zip from a checkout with its full history
  manifest --dir DIR --commit SHA [--version V]   checks the zips and writes manifest.json
  verify --dir DIR --commit SHA                   checks the SHA-256, the commit, and the version
  publish --dir DIR --repo DIR [--branch NAME]    puts a verified package on the package branch
  fetch PACKAGE --commit SHA --out DIR            downloads one zip, checks it, and unpacks it

The targets and the forms are in nightly_targets.json.
"""
import argparse
import glob
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import urllib.request
import zipfile
from pathlib import Path

CONFIG = json.loads(Path(__file__).with_name("nightly_targets.json").read_text(encoding="utf-8"))
URL = "https://raw.githubusercontent.com/jrywu/lime-core/{branch}/packages/{commit}"
BRANCH = "nightly-package"
LIMIT = 100 * 1000 * 1000  # GitHub refuses a larger file in a push.


def run(command, env=None, **options):
    sys.stdout.flush()
    return subprocess.run([str(part) for part in command], env=env, check=True, **options)


def output(command, env=None, **options):
    return run(command, env, stdout=subprocess.PIPE, text=True, encoding="utf-8", **options).stdout.strip()


def sha256(file):
    with open(file, "rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def full_commit(text):
    if not re.fullmatch("[0-9a-f]{40}", text):
        sys.exit(f"A full commit ID of 40 hex digits is necessary: {text}")
    return text


def build_header(text):
    """The version and the commit in lime_build.h."""
    version = re.search(r'#define LIME_CORE_VERSION_TEXT "([^"]+)"', text)
    commit = re.search(r'#define LIME_CORE_COMMIT "([^"]+)"', text)
    if not version or not commit:
        sys.exit("lime_build.h has no version or no commit.")
    return version.group(1), commit.group(1)


def source_version(source):
    """The version that this checkout must give, counted without build_number.rs."""
    if output(["git", "-C", source, "rev-parse", "--is-shallow-repository"]) != "false":
        sys.exit("The history of the source is not complete.")
    major, minor = re.search(r'^version = "(\d+)\.(\d+)\.', (source / "Cargo.toml").read_text(encoding="utf-8"), re.MULTILINE).groups()
    number = output(["git", "-C", source, "rev-list", "--count", "HEAD"])
    return f"{major}.{minor}.{number}", output(["git", "-C", source, "rev-parse", "HEAD"])


def write_header(source, work, env):
    program = work / ("build_number.exe" if os.name == "nt" else "build_number")
    run(["rustc", "--edition", "2024", source / "scripts" / "build_number.rs", "-o", program], env)
    run([program, source], env)
    found = build_header((source / "include" / "lime_build.h").read_text(encoding="utf-8-sig"))
    if found != source_version(source):
        sys.exit(f"lime_build.h says {found}. The source is {source_version(source)}.")


def remaps(source, env):
    """Panic messages contain source paths. They must not contain the folders of the build computer."""
    home = env.get("CARGO_HOME") or str(Path.home() / ".cargo")
    return [f"--remap-path-prefix={home}=cargo", f"--remap-path-prefix={source}=lime-core"]


def cargo_library(source, work, target, features, flags, env):
    env = dict(env, CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags))
    folder = work / "cargo"
    run(["cargo", "rustc", "--manifest-path", source / "Cargo.toml", "--locked", "--release", "--features", features,
         "--target", target, "--target-dir", folder, "--lib", "--crate-type", "staticlib"], env)
    name = "lime_core.lib" if "windows" in target else "liblime_core.a"
    return folder / target / "release" / name


def windows(entry, source, work, stage, env):
    for form in entry["forms"]:
        recipe = CONFIG["windows_forms"][form]
        library = stage / form / "lime_core.lib"
        library.parent.mkdir(parents=True)
        if recipe["tool"] == "rustc":
            # The same command as src/RustStore.props of DIME.
            options = list(recipe["options"])
            if form.endswith("-release"):
                options += ["--remap-path-prefix", f"{source / 'src'}{os.sep}=lime-core/src/"]
            run(["rustc", "--edition", "2024", "--crate-name", "lime_core", "--crate-type", "staticlib", "--target", entry["target"],
                 *options, source / "src" / "lib.rs", "-o", library], env)
        else:
            # The same command as src/RustBackup.props of DIME.
            flags = recipe["rustflags"] + (remaps(source, env) if recipe["remap"] else [])
            shutil.copyfile(cargo_library(source, work / form, entry["target"], recipe["features"], flags, env), library)


def android(entry, source, work, stage, env):
    ndk = Path(env["ANDROID_HOME"]) / "ndk" / CONFIG["ndk"]
    host = {"win32": "windows-x86_64", "darwin": "darwin-x86_64"}.get(sys.platform, "linux-x86_64")
    tools = ndk / "toolchains" / "llvm" / "prebuilt" / host / "bin"
    end, exe = (".cmd", ".exe") if os.name == "nt" else ("", "")
    name = entry["target"].replace("-", "_")
    env = dict(env, **{f"CC_{name}": str(tools / f"{entry['clang']}{CONFIG['android_api']}-clang{end}"),
                       f"AR_{name}": str(tools / f"llvm-ar{exe}")})
    (stage / "lib").mkdir()
    library = cargo_library(source, work, entry["target"], CONFIG["app_features"], remaps(source, env), env)
    shutil.copyfile(library, stage / "lib" / library.name)
    # LIME compiles its C code with the header of exactly the bundled SQLite.
    found = json.loads(output(["cargo", "metadata", "--format-version", "1", "--locked", "--manifest-path", source / "Cargo.toml",
                               "--features", CONFIG["app_features"], "--filter-platform", entry["target"]], env))
    folder = [Path(item["manifest_path"]).parent / "sqlite3" for item in found["packages"] if item["name"] == "libsqlite3-sys"]
    shutil.copyfile(folder[0] / "sqlite3.h", stage / "include" / "sqlite3.h")


def ios(entry, source, work, stage, env):
    env = dict(env, IPHONEOS_DEPLOYMENT_TARGET=CONFIG["ios_minimum"])
    for folder, target in entry["targets"].items():
        library = cargo_library(source, work, target, CONFIG["app_features"], remaps(source, env), env)
        (stage / folder).mkdir()
        shutil.copyfile(library, stage / folder / library.name)


def macos(entry, source, work, stage, env):
    env = dict(env, MACOSX_DEPLOYMENT_TARGET=CONFIG["macos_minimum"])
    libraries = [cargo_library(source, work, target, CONFIG["app_features"], remaps(source, env), env) for target in entry["targets"]]
    (stage / "universal").mkdir()
    run(["xcrun", "lipo", "-create", *libraries, "-output", stage / "universal" / "liblime_core.a"], env)


def zip_folder(folder, file):
    with zipfile.ZipFile(file, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
        for item in sorted(folder.rglob("*")):
            if item.is_file():
                archive.write(item, item.relative_to(folder).as_posix())


def build(options):
    source, out = Path(options.source).resolve(), Path(options.out).resolve()
    out.mkdir(parents=True, exist_ok=True)
    # The build number must come from Git.
    env = {name: value for name, value in os.environ.items() if name not in ("LIME_CORE_BUILD", "RUSTFLAGS")}
    env["RUSTUP_TOOLCHAIN"] = CONFIG["rust"]
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temporary:
        work = Path(temporary)
        stage = work / "stage"
        stage.mkdir()
        write_header(source, work, env)
        shutil.copytree(source / "include", stage / "include", ignore=shutil.ignore_patterns("*.tmp"))
        if options.package == "common":
            for pattern in CONFIG["common_files"]:
                found = glob.glob(pattern, root_dir=source)
                if not found:
                    sys.exit(f"The source has no file {pattern}.")
                for name in found:
                    (stage / name).parent.mkdir(parents=True, exist_ok=True)
                    shutil.copyfile(source / name, stage / name)
        else:
            entry = CONFIG["packages"][options.package]
            {"windows": windows, "android": android, "ios": ios, "macos": macos}[entry["system"]](entry, source, work, stage, env)
        zip_folder(stage, out / f"{options.package}.zip")
    print(f"{options.package}.zip {(out / f'{options.package}.zip').stat().st_size} bytes")


def expected_files():
    return sorted(f"{name}.zip" for name in [*CONFIG["packages"], "common"])


def check_zips(folder, commit):
    """All zips are present, and each one has the headers of the same build of this commit."""
    present = sorted(file.name for file in folder.glob("*.zip"))
    if present != expected_files():
        sys.exit(f"The zips are {present}. They must be {expected_files()}.")
    versions = set()
    for name in present:
        with zipfile.ZipFile(folder / name) as archive:
            version, found = build_header(archive.read("include/lime_build.h").decode("utf-8-sig"))
        if found != commit:
            sys.exit(f"{name} is from {found}, not from {commit}.")
        versions.add(version)
    if len(versions) != 1:
        sys.exit(f"The zips have different versions: {sorted(versions)}")
    return versions.pop()


def manifest(options):
    folder, commit = Path(options.dir), full_commit(options.commit)
    version = check_zips(folder, commit)
    if options.version and options.version != version:
        sys.exit(f"The version is {version}, not {options.version}.")
    files = {name: {"sha256": sha256(folder / name), "size": (folder / name).stat().st_size} for name in expected_files()}
    record = {"format": 1, "commit": commit, "version": version, "rust": CONFIG["rust"], "run": options.run, "files": files}
    (folder / "manifest.json").write_text(json.dumps(record, indent=2) + "\n", encoding="utf-8", newline="\n")
    print(f"lime-core {version} ({commit}), {sum(item['size'] for item in files.values())} bytes")


def read_manifest(data, commit):
    record = json.loads(data)
    if record.get("format") != 1 or record.get("commit") != commit:
        sys.exit(f"The manifest is not for the commit {commit}.")
    return record


def verify_folder(folder, commit):
    record = read_manifest((folder / "manifest.json").read_text(encoding="utf-8"), full_commit(commit))
    if check_zips(folder, commit) != record["version"] or sorted(record["files"]) != expected_files():
        sys.exit("The manifest does not agree with the zips.")
    for name, item in record["files"].items():
        if sha256(folder / name) != item["sha256"]:
            sys.exit(f"The SHA-256 of {name} is wrong.")
    return record


def verify(options):
    record = verify_folder(Path(options.dir), options.commit)
    print(f"Correct: lime-core {record['version']} ({record['commit']})")


def publish(options):
    """The branch has one commit without a parent. It keeps the newest packages, so the repository does not grow each night."""
    folder, repo = Path(options.dir).resolve(), Path(options.repo).resolve()
    record = verify_folder(folder, options.commit)
    commit, ref = record["commit"], f"refs/heads/{options.branch}"
    large = [name for name, item in record["files"].items() if item["size"] >= LIMIT]
    if large:
        sys.exit(f"GitHub refuses files of this size: {large}")
    git = ["git", "-C", repo]
    line = output([*git, "ls-remote", "origin", ref])
    old, kept = line.split()[0] if line else "", []
    if old:
        run([*git, "fetch", "--depth", "1", "--no-tags", "origin", ref])
        kept = [item for item in json.loads(output([*git, "show", f"{old}:index.json"]))["packages"] if item["commit"] != commit]
    packages = [{"commit": commit, "version": record["version"]}, *kept][:CONFIG["keep"]]
    with tempfile.TemporaryDirectory() as temporary:
        env = dict(os.environ, GIT_INDEX_FILE=str(Path(temporary) / "index"))

        def add(file, name):
            blob = output([*git, "hash-object", "-w", "--no-filters", file], env)
            run([*git, "update-index", "--add", "--cacheinfo", f"100644,{blob},{name}"], env)

        run([*git, "read-tree", "--empty"], env)
        for item in packages[1:]:
            run([*git, "read-tree", f"--prefix=packages/{item['commit']}/", f"{old}:packages/{item['commit']}"], env)
        for name in ["manifest.json", *expected_files()]:
            add(folder / name, f"packages/{commit}/{name}")
        index = Path(temporary) / "index.json"
        index.write_text(json.dumps({"latest": commit, "packages": packages}, indent=2) + "\n", encoding="utf-8", newline="\n")
        add(index, "index.json")
        tree = output([*git, "write-tree"], env)
        new = output([*git, "commit-tree", tree, "-m", f"Nightly package {record['version']}, lime-core {commit}"], env)
    # The push fails if another run changed the branch after ls-remote.
    run([*git, "push", f"--force-with-lease={ref}:{old}", "origin", f"{new}:{ref}"])
    print(f"Published {record['version']} on {options.branch} ({new}).")


def download(url, file):
    if "://" in url:
        with urllib.request.urlopen(url, timeout=120) as response, open(file, "wb") as stream:
            shutil.copyfileobj(response, stream)
    else:
        shutil.copyfile(url, file)


def fetch(options):
    commit = full_commit(options.commit)
    base = options.base or URL.format(branch=BRANCH, commit=commit)
    out = Path(options.out).resolve()
    with tempfile.TemporaryDirectory() as temporary:
        work = Path(temporary)
        download(f"{base}/manifest.json", work / "manifest.json")
        record = read_manifest((work / "manifest.json").read_text(encoding="utf-8"), commit)
        name = f"{options.package}.zip"
        download(f"{base}/{name}", work / name)
        if sha256(work / name) != record["files"][name]["sha256"]:
            sys.exit(f"The SHA-256 of {name} is wrong.")
        with zipfile.ZipFile(work / name) as archive:
            if build_header(archive.read("include/lime_build.h").decode("utf-8-sig")) != (record["version"], commit):
                sys.exit(f"{name} does not agree with the manifest.")
            archive.extractall(out)
    print(f"lime-core {record['version']}: {name} is in {out}")


def plan(options):
    matrix = [{"package": name, "runner": entry["runner"], "system": entry["system"],
               "rust_targets": " ".join([entry["target"]] if "target" in entry else
                                        entry["targets"].values() if isinstance(entry["targets"], dict) else entry["targets"])}
              for name, entry in CONFIG["packages"].items()]
    matrix.append({"package": "common", "runner": "ubuntu-latest", "system": "common", "rust_targets": ""})
    print(f"matrix={json.dumps({'include': matrix})}")
    print(f"rust={CONFIG['rust']}")
    print(f"ndk={CONFIG['ndk']}")


def main(arguments=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(required=True)

    def command(work, *names):
        added = commands.add_parser(work.__name__)
        added.set_defaults(work=work)
        for name in names:
            added.add_argument(name, **({"required": True} if name.startswith("--") else {"choices": [*CONFIG["packages"], "common"]}))
        return added

    command(plan)
    command(build, "package", "--source", "--out")
    added = command(manifest, "--dir", "--commit")
    added.add_argument("--version", default="")
    added.add_argument("--run", default="")
    command(verify, "--dir", "--commit")
    command(publish, "--dir", "--repo", "--commit").add_argument("--branch", default=BRANCH)
    command(fetch, "package", "--commit", "--out").add_argument("--base", help="another URL or folder with the package")
    options = parser.parse_args(arguments)
    try:
        options.work(options)
    except subprocess.CalledProcessError as problem:
        sys.exit(f"error: {Path(problem.cmd[0]).name} failed with {problem.returncode}")


if __name__ == "__main__":
    main()
