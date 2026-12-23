"""Run the LD and QP cases on the unmodified Android search classes.

Purpose: check txt/ld_qp_cases.json against the Android code that defines the behavior.
The script reads a LIME commit with `git archive`. It does not change the LIME folder.
It compiles SearchServer, LimeDB, and their data classes in %TEMP%, then removes the files.
Small stand-ins replace the Android framework. SQLite access goes through JDBC.
The host part (LIMEService.commitTyped and Backspace) is a short copy in Harness.java.
The script does not run iOS code.

Use:
  python scripts/run_ld_qp_reference.py --lime C:/path/to/limeime
  python scripts/run_ld_qp_reference.py --lime C:/path/to/limeime --show CASE_ID

Requirements: JDK 17 or later, the Android SDK (android.jar), and the sqlite-jdbc JAR of Android Studio.
Exit code 0 means that each case with an "android" expectation gives the expected result.
"""
import argparse
import json
import os
import shutil
import sqlite3
import subprocess
import sys
import tarfile
import tempfile
from io import BytesIO
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
HERE = Path(__file__).resolve().parent / "ld_qp_reference"
SOURCE = "LimeStudio/app/src/main/java"
REPLACED = ["LIMEService.java", "ui/LIMESettings.java", "global/LIMEUtilities.java"]
COLUMNS = "_id INTEGER primary key autoincrement, code text, code3r text, word text, related text, score integer, basescore integer"


def javac(out, classpath, sources, *more):
    text = "\n".join('"' + Path(s).as_posix() + '"' for s in sources)
    listing = out.with_suffix(".txt")
    listing.write_text(text, encoding="utf-8")
    subprocess.run(["javac", "-encoding", "UTF-8", "-nowarn", "-proc:none", "-implicit:class", "-XDignore.symbol.file",
                    "-d", str(out), "-cp", os.pathsep.join(map(str, classpath)), *more, f"@{listing}"], check=True)


def build(work, args):
    data = subprocess.run(["git", "-C", args.lime, "archive", args.commit, SOURCE], check=True, capture_output=True).stdout
    with tarfile.open(fileobj=BytesIO(data)) as tar:
        tar.extractall(work, filter="data")
    source = work / SOURCE
    for name in REPLACED:
        (source / "org/limeime" / name).unlink()
    lime, android = work / "lime", work / "android"
    lime.mkdir(), android.mkdir()
    javac(lime, [args.android_jar], [*(HERE / "compile").rglob("*.java"), source / "org/limeime/SearchServer.java"],
          "-sourcepath", str(source))
    javac(android, [args.android_jar], (HERE / "runtime").rglob("*.java"))
    javac(lime, [android, lime, args.android_jar], [HERE / "Harness.java"])
    return os.pathsep.join(map(str, [android, lime, args.android_jar, args.jdbc_jar]))


def no_tone(code):
    return "".join(c for c in code if c not in "3467 ")


def database(path, case):
    db = sqlite3.connect(path)
    table = case["table"]
    db.execute(f"CREATE TABLE {table}({COLUMNS})")
    db.execute("CREATE TABLE related(_id integer primary key autoincrement, pword, cword, score integer default 0 not null, basescore integer default 0)")
    db.execute("CREATE TABLE dictionary(word TEXT PRIMARY KEY, basescore INTEGER NOT NULL DEFAULT 0, score INTEGER NOT NULL DEFAULT 0)")
    db.execute("CREATE TABLE im(_id INTEGER primary key autoincrement, code text, title text, desc text, keyboard text, disable boolean, selkey text, endkey text, spacestyle text)")
    db.execute("CREATE TABLE emoji_data(value TEXT PRIMARY KEY, cp TEXT NOT NULL, group_name TEXT NOT NULL, subgroup TEXT NOT NULL, sort_order INTEGER NOT NULL, name_en TEXT, name_tw TEXT, tags_en TEXT, tags_tw TEXT, version REAL NOT NULL)")
    db.execute("INSERT INTO emoji_data VALUES('*','2A','none','none',0,'','','','',1)")
    db.execute("INSERT INTO dictionary(word) VALUES('zzzz')")
    for code, word, score, base in case.get("rows", []):
        db.execute(f"INSERT INTO {table}(code,code3r,word,score,basescore) VALUES(?,?,?,?,?)",
                   (code, no_tone(code) if table == "phonetic" else None, word, score, base))
    db.executemany("INSERT INTO related(pword,cword,score,basescore) VALUES(?,?,?,?)", case.get("related", []))
    db.executemany("INSERT INTO dictionary(word,basescore) VALUES(?,1)", [(w,) for w in case.get("dictionary", [])])
    db.commit()
    db.close()


def snapshot(path, case):
    db = sqlite3.connect(path)
    result = {
        "table": {r[0]: list(r[1:]) for r in db.execute(f"SELECT _id,code,code3r,word,score FROM {case['table']}")},
        "related": {r[0]: list(r[1:]) for r in db.execute("SELECT _id,pword,cword,score FROM related")},
    }
    db.close()
    return result


def unit(u):
    return [str(u.get("id", 1) or ""), u["code"], u["word"], u.get("kind", "exact"), str(u.get("score", 0))]


def commands(case, defaults):
    """Return (command, key of the step result) pairs."""
    for name, value in {**defaults, **case.get("settings", {})}.items():
        kind = "b" if isinstance(value, bool) else "i" if isinstance(value, int) else "s"
        yield ["pref", name, kind, str(value).lower() if kind == "b" else str(value)], None
    for step in case["steps"]:
        if "type" in step:
            for i, key in enumerate(step["type"]):
                yield ["key", key], "view" if i == len(step["type"]) - 1 else None
        elif "backspace" in step:
            for i in range(step["backspace"]):
                yield ["backspace"], "view" if i == step["backspace"] - 1 else None
        elif "pick" in step:
            yield ["pick", step["pick"]], "pick"
        elif "finish" in step:
            yield ["finish"], None
        elif "phrase" in step:
            units = step["phrase"]
            for i, u in enumerate(units):
                yield ["ld", *unit(u), "1" if i == len(units) - 1 else "0"], None
        elif "commit" in step:
            yield ["commit", *unit(step["commit"])], None
        elif "split" in step:
            yield ["split", *unit(step["split"]), step["input"]], "split"
        elif "remap" in step:
            yield ["remap", step["remap"]], "remap"
        elif "dual" in step:
            yield ["dual", "1" if step["dual"] else "0"], None
        elif "history" in step:
            yield ["stack", *[x for pair in step["history"] for x in pair]], None
        else:
            raise ValueError(step)


def view(fields):
    items = fields[2:]
    return {"buffer": fields[1], "candidates": [items[i:i + 3] for i in range(0, len(items), 3)]}


def decode(kind, line):
    fields = line.split("\t")
    if fields[0] == "error":
        return {"error": fields[1]}
    if kind == "view":
        return view(fields)
    if kind == "pick":
        return {"consumed": int(fields[1]), **view(fields[2:])}
    if kind == "split":
        return {"consumed": int(fields[1])}
    return {"code": fields[1]}


def execute(data, args, work, classpath):
    process = subprocess.Popen(["java", "-Dfile.encoding=UTF-8", "-XX:+UseSerialGC", "-cp", classpath, "Harness"],
                               stdin=subprocess.PIPE, stdout=subprocess.PIPE, encoding="utf-8")

    def send(fields):
        process.stdin.write("\t".join(fields) + "\n")
        process.stdin.flush()
        line = process.stdout.readline().rstrip("\n")
        if not line:
            raise RuntimeError("The Java process stopped.")
        return line

    results = {}
    for number, case in enumerate(data["cases"]):
        path = work / f"{number}.db"
        database(path, case)
        before = snapshot(path, case)
        send(["open", case["table"], path.as_posix()])
        steps = []
        for command, kind in commands(case, data["settings"]):
            line = send(command)
            if kind or line.startswith("error"):
                steps.append(decode(kind, line))
        after = snapshot(path, case)
        writes = {name: [row for key, row in after[name].items() if before[name].get(key) != row] for name in after}
        results[case["id"]] = {"steps": steps, "writes": writes}
    process.stdin.close()
    process.wait()
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--lime", required=True, help="LIME repository")
    parser.add_argument("--commit", help="LIME commit. The default is the commit in the case file.")
    parser.add_argument("--cases", type=Path, default=ROOT / "txt/ld_qp_cases.json")
    parser.add_argument("--show", action="append", default=[], help="Print the result of this case ('all' for each case).")
    sdk = Path(os.environ.get("ANDROID_HOME") or Path(os.environ.get("LOCALAPPDATA", "")) / "Android/Sdk")
    parser.add_argument("--android-jar", type=Path, default=max(sdk.glob("platforms/android-*/android.jar"), default=None))
    studio = Path(os.environ.get("ProgramFiles", "")) / "Android/Android Studio/plugins/android/lib"
    parser.add_argument("--jdbc-jar", type=Path, default=max(studio.glob("sqlite-jdbc-*.jar"), default=None))
    args = parser.parse_args()
    sys.stdout.reconfigure(encoding="utf-8")
    data = json.loads(args.cases.read_text(encoding="utf-8"))
    args.commit = args.commit or data["reference"]["commit"]
    work = Path(tempfile.mkdtemp(prefix="ld_qp_"))
    try:
        results = execute(data, args, work, build(work, args))
    finally:
        shutil.rmtree(work, ignore_errors=True)
    failed = checked = 0
    for case in data["cases"]:
        actual, expected = results[case["id"]], case["expect"].get("android")
        if case["id"] in args.show or "all" in args.show:
            print(case["id"], json.dumps(actual, ensure_ascii=False))
        if expected is None:
            continue
        checked += 1
        if actual != expected:
            failed += 1
            print(f"FAIL {case['id']}\n  expected {json.dumps(expected, ensure_ascii=False)}\n  actual   {json.dumps(actual, ensure_ascii=False)}")
    print(f"{checked - failed} of {checked} cases passed on LIME {args.commit}.")
    return failed != 0


if __name__ == "__main__":
    sys.exit(main())
