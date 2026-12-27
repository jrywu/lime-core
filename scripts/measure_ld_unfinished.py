"""Measure 連打 for each key, for two builds of lime-core, and check the examples of docs/DESIGN_LD_UNFINISHED.md with real tables.

    CARGO_PROFILE_RELEASE_STRIP=none cargo build --release --features backup,continuous     (one time for each version)
    python3 scripts/measure_ld_unfinished.py --model lime.db --table dayi=dayi.db --table phonetic=phonetic.db --table cj=cj.db \\
        --table array=array.db --library base=old/liblime_core.dylib --library new=new/liblime_core.dylib --output raw.json

macOS 27 does not load the stripped library, so the build keeps the symbols.

The script copies the model to a temporary folder and puts the rows of the tables into the copy, so it changes none of the files. Each pair
of library and table has its own process, and the libraries take turns. The time is the one of `lime_ld_search` for the input after each
key, with the limit of the apps (50). The memory is the physical footprint of the process, from macOS.
"""
import argparse
import ctypes
import json
import os
import platform
import shutil
import sqlite3
import statistics
import subprocess
import sys
import tempfile
import time
from ctypes import POINTER, Structure, byref, c_char_p, c_int32, c_size_t, c_uint32, c_uint64, c_void_p

LIMIT = 50
WIDE = {"dayi": ["f;", "f;o", "kj/"], "phonetic": ["fm4u", "su3s", "wu0f"], "cj": ["gio", "abo", "oiar"], "array": ["rxa", "asl", "rx;"]}
EXAMPLES = {
    "dayi": {"f;o": ["去", "去哪", "去嗎"], "f;ob": ["去哪"], "f;obp": ["去哪"], "f;obf": ["去哪"], "f;obfp": ["去哪"]},
    "phonetic": {"fm4s": ["去", "去哪"], "fm4s8": ["去哪"], "fm4s83": ["去哪"], "fms8": ["去哪"], "vu0": ["先", "西安"], "su3c": ["你好"],
                 "su3cl3": ["你好"], "sucl": ["你好"], "fm4u": ["去"]},
    "cj": {"gir": ["去", "去哪"], "girsql": ["去哪"]},
    "array": {"rx;": ["去", "去哪"], "rx;g": ["去哪"]},
}


class Utf8(Structure):
    _fields_ = [("text", c_char_p), ("length", c_size_t)]


class Result(Structure):
    _fields_ = [("code", c_int32), ("sqlite", c_int32)]


class Options(Structure):
    _fields_ = [("database", Utf8), ("table", Utf8), ("keyboard", c_int32), ("build", c_int32), ("quick", c_int32), ("sort", c_int32), ("near", c_int32)]


class View(Structure):
    _fields_ = [("text", Utf8), ("cuts", POINTER(c_int32)), ("cut_count", c_size_t), ("keys", c_int32), ("source", c_uint32), ("flags", c_uint32),
                ("code", Utf8)]


Visit = ctypes.CFUNCTYPE(None, c_void_p, POINTER(View), c_size_t)


def utf8(text):
    data = text.encode()
    return Utf8(data, len(data))


def footprint():
    """The current and the highest physical footprint in bytes: `ri_phys_footprint` and `ri_lifetime_max_phys_footprint` of rusage_info_v4"""
    data = (c_uint64 * 40)()
    library = ctypes.CDLL("/usr/lib/libproc.dylib")
    assert library.proc_pid_rusage(os.getpid(), 4, byref(data)) == 0
    # The UUID takes two places.
    return data[9], data[30]


class Session:
    def __init__(self, library, database, table, quick=0):
        self.library = ctypes.CDLL(library)
        for name in ["lime_ld_open_table", "lime_ld_search", "lime_ld_limit", "lime_ld_close"]:
            getattr(self.library, name).restype = Result
        self.library.lime_ld_search.argtypes = [c_void_p, Utf8, Visit, c_void_p]
        self.library.lime_ld_limit.argtypes = [c_void_p, c_int32]
        self.session = c_void_p()
        options = Options(utf8(database), utf8(table), 0, 1, quick, 1, 1)
        self.check(self.library.lime_ld_open_table(byref(options), byref(self.session)))
        self.limit(LIMIT)
        self.count = 0
        self.nothing = Visit(self.see)

    def see(self, _, views, count):
        self.count = count

    @staticmethod
    def check(result):
        assert result.code == 0, (result.code, result.sqlite)

    def limit(self, most):
        self.check(self.library.lime_ld_limit(self.session, most))

    def time(self, keys):
        text = utf8(keys)
        start = time.perf_counter_ns()
        result = self.library.lime_ld_search(self.session, text, self.nothing, None)
        end = time.perf_counter_ns()
        self.check(result)
        return (end - start) / 1e6

    def list(self, keys):
        found = []

        def see(_, views, count):
            for one in views[:count]:
                read = lambda text: ctypes.string_at(text.text, text.length).decode()
                found.append((read(one.text), one.keys, one.cuts[: one.cut_count], one.flags, read(one.code)))

        self.check(self.library.lime_ld_search(self.session, utf8(keys), Visit(see), None))
        return found

    def close(self):
        self.check(self.library.lime_ld_close(self.session, None))


def codes_of(database, table):
    """One code for each character: the first row of the table with the shortest code, and with a tone for 注音"""
    codes = {}
    for code, word in database.execute(f"SELECT code,word FROM {table} WHERE length(word)=1 AND code<>'' ORDER BY length(code),_id"):
        if table != "phonetic" or code[-1] in "3467 ":
            codes.setdefault(word, code)
    if table == "phonetic":
        for code, word in database.execute("SELECT code,word FROM phonetic WHERE length(word)=1 ORDER BY basescore DESC,_id"):
            codes.setdefault(word, code)
    return codes


def prepare(folder, model, tables):
    path = os.path.join(folder, "lime.db")
    shutil.copy(model, path)
    db = sqlite3.connect(path)
    inputs = {}
    for name, source in tables:
        db.execute("ATTACH ? AS source", (source,))
        db.execute(f"DELETE FROM main.{name}")
        db.execute(f"INSERT INTO main.{name}(code,code3r,word,related,score,basescore) SELECT code,code3r,word,related,score,basescore FROM source.{name} ORDER BY _id")
        db.commit()
        db.execute("DETACH source")
        codes = codes_of(db, name)
        rows = db.execute("SELECT word FROM ngram WHERE context='' AND length(word) BETWEEN 2 AND 4 ORDER BY basescore DESC,word LIMIT 4000")
        phrases = [row[0] for row in rows if all(one in codes for one in row[0])]
        typed = ["".join(codes[one] for one in phrase) for phrase in phrases]
        # Common phrases over the whole range, two sentences of 12 phrases, and short inputs with many possible characters
        count = len(typed)
        inputs[name] = {
            "phrases": [typed[i * count // 60] for i in range(60)],
            "long": ["".join(typed[i * 7 + shift] for i in range(12)) for shift in (3, 40, 90)],
            "wide": WIDE[name],
            "session": [typed[i * count // 400] for i in range(400)],
        }
    db.commit()
    db.close()
    return path, inputs


def child(library, database, table, inputs):
    """Type all inputs. A new session has nothing in its memory, so the first round shows the work for new keys."""
    times = {}
    for kind in ["phrases", "long", "wide"]:
        times[kind] = []
        for round_ in range(1 if kind == "phrases" else 3):
            session = Session(library, database, table)
            session.time("")
            for keys in inputs[kind]:
                times[kind] += [(len(keys[:end]), session.time(keys[:end])) for end in range(1, len(keys) + 1)]
            session.close()
    session = Session(library, database, table)
    session.time("")
    memory = [footprint()[0]]
    for number, keys in enumerate(inputs["session"], 1):
        for end in range(1, len(keys) + 1):
            session.time(keys[:end])
        # The user goes back and types the end again.
        session.time(keys[:-1])
        session.time(keys)
        if number % 100 == 0:
            memory.append(footprint()[0])
    memory_long = []
    for keys in inputs["long"]:
        for end in range(1, len(keys) + 1):
            session.time(keys[:end])
        memory_long.append(footprint()[0])
    session.close()
    print(json.dumps({"times": times, "memory": memory, "memory_long": memory_long, "peak": footprint()[1]}))


def percentile(values, part):
    return sorted(values)[min(len(values) - 1, int(len(values) * part))]


def examples(library, database, tables):
    """Look for the texts of the design. A list of all results shows the place of each one."""
    for table, _ in tables:
        session = Session(library, database, table)
        session.limit(0)
        for keys, texts in EXAMPLES[table].items():
            found = session.list(keys)
            names = [one[0] for one in found]
            places = [f"{text} {names.index(text) + 1} {found[names.index(text)][1:]}" if text in names else f"{text} MISSING" for text in texts]
            print(f"{table} {keys} ({len(found)}): {', '.join(places)}")
        session.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    pair = lambda text: tuple(text.split("=", 1))
    parser.add_argument("--model", required=True)
    parser.add_argument("--table", type=pair, action="append", required=True)
    parser.add_argument("--library", type=pair, action="append", required=True)
    parser.add_argument("--rounds", type=int, default=3)
    parser.add_argument("--examples", action="store_true", help="only check the examples with the last library")
    parser.add_argument("--output")
    options = parser.parse_args()
    with tempfile.TemporaryDirectory() as folder:
        database, inputs = prepare(folder, options.model, options.table)
        if options.examples:
            return examples(options.library[-1][1], database, options.table)
        runs, load = [], [os.getloadavg()]
        for number in range(options.rounds):
            for table, _ in options.table:
                for name, library in options.library if number % 2 == 0 else options.library[::-1]:
                    command = [sys.executable, __file__, "--child", library, database, table]
                    output = subprocess.run(command, input=json.dumps(inputs[table]), capture_output=True, text=True, check=True).stdout
                    runs.append({"round": number, "library": name, "table": table, **json.loads(output)})
        load.append(os.getloadavg())
    if options.output:
        about = {"system": platform.platform(), "machine": platform.machine(), "load": load, "limit": LIMIT, "inputs": inputs, "runs": runs}
        with open(options.output, "w", encoding="utf-8") as file:
            json.dump(about, file, ensure_ascii=False)
    print(f"{platform.platform()}, load {load[0][0]:.1f} to {load[1][0]:.1f}")
    print("table library | kind: median / p95 / highest in ms, for each key | memory in MB: highest, start, after 400 phrases, after the long inputs")
    for table, _ in options.table:
        for name, _ in options.library:
            mine = [run for run in runs if run["library"] == name and run["table"] == table]
            parts = []
            for kind in ["phrases", "long", "wide"]:
                values = [one[1] for run in mine for one in run["times"][kind]]
                parts.append(f"{kind} {statistics.median(values):.2f}/{percentile(values, 0.95):.2f}/{max(values):.2f}")
            middle = lambda read: statistics.median(read(run) for run in mine) / 1e6
            memory = [middle(read) for read in (lambda run: run["peak"], lambda run: run["memory"][0], lambda run: run["memory"][-1], lambda run: run["memory_long"][-1])]
            print(f"{table} {name} | {' | '.join(parts)} | {' '.join(f'{one:.1f}' for one in memory)}")


if __name__ == "__main__":
    if sys.argv[1:2] == ["--child"]:
        child(*sys.argv[2:5], json.loads(sys.stdin.read()))
    else:
        main()
