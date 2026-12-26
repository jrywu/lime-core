"""Find the sample phrases of the prototype in the candidate list of LIME today.

Purpose: supply the numbers of LIME 6 for the choice of the search in docs/DESIGN_LD_QP.md, sections 3 and 9. This is throwaway measurement code.
The script types each fourth sample phrase into the unmodified Android search classes.
It uses the full tables of LIME commit be9fa5ad, without personal learning.
A place is the position of the phrase in the list. The echo of the typed keys does not count.

Use:
  python scripts/ld_qp_prototype/run_ld_qp_prototype.py --lime PATH_TO_LIMEIME --model COPY_OF_LIME_DB --keep FOLDER
  python scripts/ld_qp_prototype/run_lime_baseline.py --lime PATH_TO_LIMEIME --samples FOLDER

The requirements are the same as for scripts/run_ld_qp_reference.py.
"""
import argparse
import os
import shutil
import sqlite3
import subprocess
import sys
import tempfile
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import run_ld_qp_reference as reference
from run_ld_qp_prototype import COMMIT, TONES


def codes_of(name, table, word, codes):
    """Return the LD input and the QP input for one phrase."""
    if table == "phonetic":
        bare = [c.translate(TONES) for c in codes]
        return {"tones": "".join(codes), "no tones": "".join(bare), "QP": "".join(c[0] for c in codes)}
    short = "".join(c[0] + (c[-1] if len(c) > 1 else "") for c in codes) if len(codes) == 2 else "".join(c[0] for c in codes[:4])
    return {"LD": "".join(codes), "QP": short}


def measure(job):
    name, table, args, work, classpath = job
    path = work / f"{name}_run.db"
    rows = sqlite3.connect(Path(args.samples) / f"{name}.db")
    source = next(n for n, in rows.execute("SELECT name FROM sqlite_master WHERE type='table'") if n in ("phonetic", "dayi", "custom"))
    data = [list(r) for r in rows.execute(f"SELECT code,word,score,basescore FROM {source} WHERE code<>'' AND word<>'' ORDER BY _id")]
    rows.close()
    reference.database(path, {"table": table, "rows": data})
    db = sqlite3.connect(path)
    db.execute(f"CREATE INDEX c1 ON {table}(code)")
    db.execute(f"CREATE INDEX c2 ON {table}(code3r)")
    db.execute(f"CREATE INDEX c3 ON {table}(word)")
    db.commit()
    db.close()
    process = subprocess.Popen(["java", "-Dfile.encoding=UTF-8", "-XX:+UseSerialGC", "-cp", classpath, "Harness"],
                               stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, encoding="utf-8")

    def send(*fields):
        process.stdin.write("\t".join(fields) + "\n")
        process.stdin.flush()
        return process.stdout.readline().rstrip("\n")

    send("open", table, path.as_posix())
    send("pref", "similiar_list", "s", "20")
    result = defaultdict(list)
    lines = (Path(args.samples) / f"sample_{table}.tsv").read_text(encoding="utf-8").splitlines()
    for line in lines[::4]:
        group, word, codes = line.split("\t")
        for kind, keys in codes_of(name, table, word, codes.split(" ")).items():
            for key in keys:
                last = send("key", key)
            words = [w for w, k in zip(last.split("\t")[2::3], last.split("\t")[4::3]) if k != "composing"]
            place = words.index(word) + 1 if word in words else 0
            result[kind, group, len(word)].append(place)
            result[kind, group, 0].append(place)
            for _ in keys:
                send("backspace")
            send("finish")
    process.stdin.close()
    process.wait()
    text = [f"== {name}, LIME today"]
    for (kind, group, length), places in sorted(result.items()):
        share = [100 * sum(0 < p <= k for p in places) / len(places) for k in (1, 5, 10)]
        text.append(f"{kind} {group} length {length or 'all'}: n={len(places)} first={share[0]:.1f}% top5={share[1]:.1f}% top10={share[2]:.1f}%")
    return "\n".join(text)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--lime", required=True)
    parser.add_argument("--samples", required=True, help="The folder of --keep")
    args = parser.parse_args()
    args.commit = COMMIT
    sdk = Path(os.environ.get("ANDROID_HOME") or Path(os.environ.get("LOCALAPPDATA", "")) / "Android/Sdk")
    args.android_jar = max(sdk.glob("platforms/android-*/android.jar"))
    args.jdbc_jar = max((Path(os.environ["ProgramFiles"]) / "Android/Android Studio/plugins/android/lib").glob("sqlite-jdbc-*.jar"))
    sys.stdout.reconfigure(encoding="utf-8")
    work = Path(tempfile.mkdtemp(prefix="ld_qp_base_"))
    try:
        classpath = reference.build(work, args)
        jobs = [(n, t, args, work, classpath) for n, t in
                (("phonetic", "phonetic"), ("phoneticcomplete", "phonetic"), ("dayi", "dayi"), ("dayiunip", "dayi"))]
        with ThreadPoolExecutor(2) as pool:
            for text in pool.map(measure, jobs):
                print(text, flush=True)
    finally:
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
