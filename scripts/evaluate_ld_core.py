"""Compare the 連打 search of lime-core with the prototype, and measure its places, time, and memory.

Purpose: the numbers in docs/LIME_CORE_LD_QP.md, section 13. The script writes to %TEMP% only and removes its files.
It copies the model and adds the LIME tables of commit be9fa5ad. Nothing of these tables goes into the repository.

Use:
  python scripts/evaluate_ld_core.py --lime PATH_TO_LIMEIME --model COPY_OF_LIME_DB [--before OLDER_MODEL]

--lime    the LIME repository
--model   a DIME model database with the change of txt/ld_qp/build_phrase_db_scores.patch
--before  the model before the change. The script then also compares 智慧選字 and 二碼模式 with both models.
--part    run only one part: compare, places, extra (one more tone key), between (Space between syllables), time, or selection
          learned (only with --part and --before): a lower limit for the base score of a learned phrase. It downloads UD Chinese-GSD.
--data    keep the data in this folder, and use it again in the next run. Delete the folder afterwards.
"""
import argparse
import hashlib
import os
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PARTS = ["compare", "places", "extra", "between", "time", "selection"]
UD = "https://raw.githubusercontent.com/UniversalDependencies/UD_Chinese-GSD/r2.17/zh_gsd-ud-{}.conllu"
UD_FILES = {"dev": "09374c8361400861a536ae94a1d7710e1cdd72285c32b9764d94d2d956b4ae02",
            "test": "ff01a3d01d62b623756396085e78bdaeefb7c2b7935a890dde5b18e92712d54f"}


def database(model, tables, target):
    """The model and the tables of the input methods in one file, as DIME will have them."""
    shutil.copy(model, target)
    db = sqlite3.connect(target)
    for name, source in tables:
        db.execute("ATTACH DATABASE ? AS source", (str(source),))
        db.execute(db.execute("SELECT sql FROM source.sqlite_master WHERE name=?", (name,)).fetchone()[0])
        db.execute(f"INSERT INTO main.{name} SELECT * FROM source.{name}")
        db.execute(f"CREATE INDEX {name}_idx_code ON {name}(code)")
        db.commit()
        db.execute("DETACH DATABASE source")
    # LIME has this index for phonetic. The worker for the Dayi table adds the column for dayi.
    db.execute("CREATE INDEX phonetic_idx_code3r ON phonetic(code3r)")
    db.execute("UPDATE dayi SET code3r=CASE WHEN length(code)>2 THEN substr(code,1,1)||substr(code,-1) ELSE code END WHERE length(word)=1")
    db.execute("CREATE INDEX dayi_idx_code3r ON dayi(code3r)")
    db.commit()
    db.close()


def prepare(args, work):
    subprocess.run([sys.executable, str(ROOT / "scripts/ld_qp_prototype/run_ld_qp_prototype.py"), "--lime", args.lime, "--model", args.model,
                    "--only", "dump", "--keep", str(work)], check=True, stdout=subprocess.DEVNULL, env={**os.environ, "PYTHONUTF8": "1"})
    tables = [(name, work / f"{name}.db") for name in ("phonetic", "dayi", "array")]
    database(args.model, tables, work / "lime.db")
    # The table `phonetic` with phrases is a separate download of LIME with the same table name.
    database(args.model, [("phonetic", work / "phoneticcomplete.db"), *tables[1:]], work / "complete.db")
    # The marker shows that no file is only a part.
    (work / "ready").touch()


def learned_samples(work):
    """Phrases that the user learns, phrases with the same keys, other phrases, and texts, for the part learned."""
    db = sqlite3.connect(work / "lime.db")
    db.execute("ATTACH DATABASE ? AS old", (str(work / "before.db"),))
    codes = {}
    for im in ("phonetic", "dayi", "array"):
        codes[im] = {}
        for code, word in db.execute(f"SELECT code,word FROM {im} WHERE length(word)=1 AND length(code)>0 ORDER BY _id"):
            codes[im].setdefault(word, []).append(code)
    two = lambda code: code[0] + code[-1] if len(code) > 1 else code
    readings = {}
    for context, word, _ in db.execute("SELECT context,word,basescore FROM ngram WHERE context LIKE '@%' AND length(word)>1 ORDER BY basescore DESC,context"):
        keys = context[1:].split(" ")
        if len(keys) == len(word) and all(k in codes["phonetic"].get(c, ()) for k, c in zip(keys, word)) and all(c in codes["dayi"] and c in codes["array"] for c in word):
            readings.setdefault(word, keys)
    base = dict(db.execute("SELECT word,basescore FROM main.ngram WHERE context='' AND length(word)>1"))
    old = dict(db.execute("SELECT word,basescore FROM old.ngram WHERE context='' AND length(word)>1"))
    db.close()
    mixed = lambda words: sorted(words, key=lambda w: hashlib.sha256(w.encode()).digest())
    known = [w for w in base if w in readings]
    groups = {"new, -7.5": [w for w in known if w not in old and base[w] == -7.5], "new, with a score": [w for w in known if w not in old and base[w] > -7.5],
              "old, below -6": [w for w in known if w in old and base[w] < -6], "old, -6 or more": [w for w in known if w in old and base[w] >= -6]}
    rows, used = [], set()
    def add(use, group, text, sounds):
        used.add(text)
        rows.append((use, group, text, "|".join(sounds), *("|".join(codes[im][c][0] for c in text) for im in ("dayi", "array"))))
    # A phrase with a lower score and the best phrase with the same keys. The user learns the first one.
    forms = {"same sound": lambda w: " ".join(readings[w]), "same two-key code": lambda w: " ".join(two(codes["dayi"][c][0]) for c in w)}
    for name, form in forms.items():
        same = {}
        for w in known:
            same.setdefault(form(w), []).append(w)
        count = 0
        for w in mixed(known):
            best = max(same[form(w)], key=lambda x: (base[x], x))
            if count < 300 and base[w] < base[best] and w not in used and best not in used:
                add("learn", name, w, readings[w])
                add("other", name, best, readings[best])
                count += 1
    for name, words in groups.items():
        for i, w in enumerate([w for w in mixed(words) if w not in used][:600]):
            add("learn" if i < 300 else "other", name, w, readings[w])
    # Texts of UD, as in evaluate_phonetic.py of DIME: only characters with one reading.
    for split, checksum in UD_FILES.items():
        data = urllib.request.urlopen(UD.format(split)).read()
        assert hashlib.sha256(data).hexdigest() == checksum, split
        for line in data.decode().splitlines():
            if not line.startswith("# text = "):
                continue
            part = ""
            for c in line[9:] + " ":
                if len(codes["phonetic"].get(c, ())) == 1 and "\u4e00" <= c <= "\u9fff" and c in codes["dayi"] and c in codes["array"]:
                    part += c
                    continue
                if len(part) >= 3:
                    add("other", f"UD {split}", part, [codes["phonetic"][x][0] for x in part])
                part = ""
    (work / "learned.tsv").write_text("".join("\t".join(row) + "\n" for row in rows), encoding="utf-8", newline="\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--lime", required=True)
    parser.add_argument("--model", required=True)
    parser.add_argument("--before")
    parser.add_argument("--part", choices=[*PARTS, "learned"])
    parser.add_argument("--data", type=Path)
    args = parser.parse_args()
    sys.stdout.reconfigure(encoding="utf-8")
    work = args.data or Path(tempfile.mkdtemp(prefix="ld_core_"))
    try:
        if not (work / "ready").exists():
            prepare(args, work)
        before = work / "before.db"
        if args.before:
            # A later run can add or change the older model.
            before.unlink(missing_ok=True)
            database(args.before, [(name, work / f"{name}.db") for name in ("phonetic", "dayi", "array")], before)
        if args.part == "learned":
            learned_samples(work)
        elif args.part in (None, "selection") and not before.exists():
            print("The part selection has only one model. Use --before to compare two models.")
        env = {**os.environ, "LIME_LD_DATA": str(work)}
        command = ["cargo", "test", "--release", "--offline", "--features", "continuous", "--target", "x86_64-pc-windows-msvc"]
        subprocess.run([*command, "--no-run"], cwd=ROOT, check=True, stderr=subprocess.DEVNULL)
        # The part `time` runs alone, so that the other parts do not disturb it.
        parts = [args.part] if args.part else PARTS
        run = lambda part: subprocess.Popen([*command, "--quiet", f"evaluation::{part}", "--", "--ignored", "--nocapture"], cwd=ROOT, env=env,
                                            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding="utf-8")
        failed = False
        for group in ([p for p in parts if p != "time"], [p for p in parts if p == "time"]):
            for part, process in [(p, run(p)) for p in group]:
                out, errors = process.communicate()
                print(f"== {part}\n" + "\n".join(line for line in out.splitlines() if line.startswith("|") or line.startswith("- ")))
                if process.returncode:
                    failed = True
                    print(errors[-3000:])
        sys.exit(failed)
    finally:
        if not args.data:
            shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
