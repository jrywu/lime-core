"""Compare the 連打 search of lime-core with the prototype, and measure its places, time, and memory.

Purpose: the numbers in docs/LIME_CORE_LD_QP.md, section 13. The script writes to %TEMP% only and removes its files.
It copies the model and adds the LIME tables of commit be9fa5ad. Nothing of these tables goes into the repository.

Use:
  python scripts/evaluate_ld_core.py --lime PATH_TO_LIMEIME --model COPY_OF_LIME_DB [--before OLDER_MODEL]

--lime    the LIME repository
--model   a DIME model database with the change of txt/ld_qp/build_phrase_db_scores.patch
--before  the model before the change. The script then also compares 智慧選字 and 二碼模式 with both models.
--part    run only one part: compare, places, extra (one more tone key), time, or selection
--data    keep the data in this folder, and use it again in the next run. Delete the folder afterwards.
"""
import argparse
import os
import shutil
import sqlite3
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PARTS = ["compare", "places", "extra", "time", "selection"]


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


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--lime", required=True)
    parser.add_argument("--model", required=True)
    parser.add_argument("--before")
    parser.add_argument("--part", choices=PARTS)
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
