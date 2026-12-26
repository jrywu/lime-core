"""Measure LD and QP with all data in SQLite.

Purpose: find which data of the search can stay in the database. docs/DESIGN_LD_QP.md, section 2, has the result. This is throwaway measurement code.
The script builds the derived table code_index in %TEMP%. Each phrase has one row for its joined code
without tones (kind 1) and one row for its QP code (kind 2). LD reads the rows for each end part of the input.
It keeps the best 30 paths for each position in memory. It reports database size, build time, lookups,
time for each key, places of the sample phrases, and private memory of a new process.

Use:
  python scripts/ld_qp_prototype/run_ld_qp_prototype.py --lime PATH_TO_LIMEIME --model COPY_OF_LIME_DB --keep FOLDER
  python scripts/ld_qp_prototype/run_sqlite_layout.py --model COPY_OF_LIME_DB --samples FOLDER

The time includes the Python overhead. Unfinished last codes read single characters only.
"""
import argparse
import ctypes
import math
import os
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time
from collections import defaultdict
from ctypes import wintypes
from pathlib import Path

TONES = str.maketrans("", "", "3467 ")
PATHS, SINGLES, LIMIT = 30, 40, 64


def private_memory():
    class Counters(ctypes.Structure):
        _fields_ = [("cb", wintypes.DWORD), ("faults", wintypes.DWORD)] + [(n, ctypes.c_size_t) for n in
                    ("peak_set", "set", "peak_paged", "paged", "peak_nonpaged", "nonpaged", "pagefile", "peak_pagefile", "private")]
    counters = Counters(cb=ctypes.sizeof(Counters))
    kernel = ctypes.WinDLL("kernel32")
    kernel.GetCurrentProcess.restype = wintypes.HANDLE
    kernel.K32GetProcessMemoryInfo.argtypes = [wintypes.HANDLE, ctypes.c_void_p, wintypes.DWORD]
    kernel.K32GetProcessMemoryInfo(kernel.GetCurrentProcess(), ctypes.byref(counters), counters.cb)
    return counters.private


def build(path, samples, model, im):
    """Copy the model, add the single characters of one IM, and derive the code index."""
    shutil.copyfile(model, path)
    db = sqlite3.connect(path)
    before = os.path.getsize(path)
    begin = time.perf_counter()
    single = [line.split("\t") for line in (samples / f"{im}.tsv").read_text(encoding="utf-8").splitlines()]
    bare = (lambda c: c.translate(TONES)) if im == "phonetic" else (lambda c: c)
    codes, first = defaultdict(set), defaultdict(set)
    for code, word in single:
        if bare(code):
            codes[word].add(bare(code))
            first[word].add(code[0])
    db.execute("CREATE TABLE code_index(kind INTEGER, code TEXT, rank REAL, word TEXT, PRIMARY KEY(kind,code,rank,word)) WITHOUT ROWID")
    words = {}
    for word, base in db.execute("SELECT word,max(basescore) FROM ngram WHERE context='' OR context LIKE '@%' GROUP BY word"):
        words[word] = base

    def rows():
        for word, base in words.items():
            if len(word) == 1:
                for code in codes.get(word, ()):
                    yield 1, code, -base, word
                continue
            if len(word) > 8:
                continue
            for kind, source in ((1, codes), (2, first)):
                out = [""]
                for ch in word:
                    out = [a + b for a in out for b in sorted(source.get(ch, ()))][:LIMIT]
                for code in out:
                    yield kind, code, -base, word

    data = sorted(set(rows()))
    db.execute("CREATE TABLE phrase(word TEXT PRIMARY KEY, base REAL) WITHOUT ROWID")
    size = os.path.getsize(path)
    with db:
        db.executemany("INSERT INTO phrase VALUES(?,?)", sorted((w, b) for w, b in words.items() if len(w) > 1))
    phrase_size = os.path.getsize(path) - size
    ready = time.perf_counter() - begin
    with db:
        db.executemany("INSERT INTO code_index VALUES(?,?,?,?)", data)
    total = time.perf_counter() - begin
    counts = dict(db.execute("SELECT kind,count(*) FROM code_index GROUP BY kind"))
    db.close()
    print(f"{im}: LD rows={counts[1]} QP rows={counts[2]} added size={(os.path.getsize(path) - before - phrase_size) / 1e6:.1f} MB "
          f"build={total:.2f} s (Python, of which insert {total - ready:.2f} s); table of all phrases={phrase_size / 1e6:.1f} MB")


class Decoder:
    def __init__(self, path, bonus):
        self.db = sqlite3.connect(f"{Path(path).resolve().as_uri()}?mode=ro", uri=True)
        self.db.execute("PRAGMA cache_size=-2000")
        self.bonus, self.lookups, self.rows = bonus, 0, 0
        before = private_memory()
        self.longest = self.db.execute("SELECT max(length(code)) FROM code_index WHERE kind=1").fetchone()[0]
        self.cache = private_memory() - before  # This read of all LD rows fills the page cache.
        self.reset()

    def query(self, sql, *values):
        rows = self.db.execute(sql, values).fetchall()
        self.lookups += 1
        self.rows += len(rows)
        return rows

    def reset(self):
        self.text, self.at, self.follow = "", [[(0.0, "", "")]], {}

    def following(self, word):
        """Transitions after one word. The session keeps them until the input ends."""
        if word not in self.follow:
            pairs, mass = {}, 0.0
            for context in (word, "~" + word):
                for other, base in self.query("SELECT word,basescore FROM ngram WHERE context=? AND word<'@'", context) + \
                        self.query("SELECT word,basescore FROM ngram WHERE context=? AND word>='A'", context):
                    if context == word:
                        mass += 10 ** base
                    pairs[other] = max(base, pairs.get(other, -99))
            self.follow[word] = math.log10(max(0.001, 1 - mass)), pairs
        return self.follow[word]

    def key(self, key):
        self.text += key
        end, best = len(self.text), {}
        for start in range(max(0, end - self.longest), end):
            if not self.at[start]:
                continue
            code, singles = self.text[start:end], 0
            for rank, word in self.query("SELECT rank,word FROM code_index WHERE kind=1 AND code=? ORDER BY rank LIMIT 200", code):
                base = -rank
                if len(word) == 1:
                    singles += 1
                    if singles > SINGLES:
                        continue
                else:
                    base += self.bonus
                for score, text, last in self.at[start]:
                    if last:
                        fallback, pairs = self.following(last)
                        value = max(score + fallback + base, score + pairs[word] if word in pairs else -999)
                    else:
                        value = base
                    if value > best.get(text + word, (-999,))[0]:
                        best[text + word] = value, text + word, word
        self.at.append(sorted(best.values(), reverse=True)[:PATHS])
        return self.at[-1]


def run(path, samples, im):
    decoder = Decoder(path, 0.75 if im == "phonetic" else 0.0)
    opened = private_memory()
    result, times, lookups, rows, quick = defaultdict(list), [], [], [], []
    scan_ms, scan_rows = [], []
    for number, line in enumerate((samples / f"sample_{im}.tsv").read_text(encoding="utf-8").splitlines()):
        group, word, codes = line.split("\t")
        if number % 5 or group not in ("model", "prebuilt", "outside"):
            continue
        decoder.reset()
        for key in codes.replace(" ", "") if im != "phonetic" else codes.translate(TONES):
            before = decoder.lookups, decoder.rows
            begin = time.perf_counter()
            paths = decoder.key(key)
            times.append((time.perf_counter() - begin) * 1e3)
            lookups.append(decoder.lookups - before[0])
            rows.append(decoder.rows - before[1])
        result[group].append(next((i + 1 for i, p in enumerate(paths) if p[1] == word), 0))
        code = "".join(c[0] for c in codes.split(" "))
        begin = time.perf_counter()
        decoder.db.execute("SELECT word,rank FROM code_index WHERE kind=2 AND code=? ORDER BY rank LIMIT 10", (code,)).fetchall()
        quick.append((time.perf_counter() - begin) * 1e3)
        # Without LD rows: read all phrases that start with one of the possible first characters, one time for each start.
        text = decoder.text
        for start in range(len(text)):
            if not decoder.at[start]:
                continue
            begin, count = time.perf_counter(), 0
            for end in range(start + 1, min(len(text), start + 5) + 1):
                heads = [w for w, in decoder.db.execute("SELECT word FROM code_index WHERE kind=1 AND code=? ORDER BY rank LIMIT 200", (text[start:end],)) if len(w) == 1]
                for head in heads[:SINGLES]:
                    count += len(decoder.db.execute("SELECT word,base FROM phrase WHERE word>? AND word<?", (head, chr(ord(head) + 1))).fetchall())
            scan_ms.append((time.perf_counter() - begin) * 1e3)
            scan_rows.append(count)
    after = private_memory()

    def spread(values):
        values = sorted(values)
        return f"median={values[len(values) // 2]:.3g} p95={values[int(len(values) * 0.95)]:.3g} max={values[-1]:.3g}"

    for group, places in result.items():
        share = [100 * sum(0 < p <= k for p in places) / len(places) for k in (1, 5, 10)]
        print(f"{im} LD {group}: n={len(places)} first={share[0]:.1f}% top5={share[1]:.1f}% top10={share[2]:.1f}%")
    print(f"{im} each key: ms {spread(times)}; lookups {spread(lookups)}; rows {spread(rows)}")
    print(f"{im} without LD rows, each start position: ms {spread(scan_ms)}; phrase rows {spread(scan_rows)}")
    print(f"{im} QP lookup: ms {spread(quick)}")
    print(f"{im} private memory: page cache {decoder.cache / 1e6:.1f} MB, more after all inputs, with Python data {(after - opened) / 1e6:.1f} MB")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--model", required=True)
    parser.add_argument("--samples", required=True, type=Path)
    parser.add_argument("--run", nargs=2, help=argparse.SUPPRESS)
    args = parser.parse_args()
    sys.stdout.reconfigure(encoding="utf-8")
    if args.run:
        run(args.run[0], args.samples, args.run[1])
        return
    work = Path(tempfile.mkdtemp(prefix="ld_qp_sqlite_"))
    try:
        for im in ("phonetic", "dayi", "array"):
            build(work / f"{im}.db", args.samples, args.model, im)
            sys.stdout.flush()
            # A new process gives a clean memory figure.
            subprocess.run([sys.executable, __file__, "--model", args.model, "--samples", str(args.samples),
                            "--run", str(work / f"{im}.db"), im], check=True)
    finally:
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
