"""Compare the rows and the time of two builds of lime-core for the tables `cj` and `dayi`.

Purpose: `cj.rs` and `dayi.rs` use the common reader. The change must not change a row, its order, or the time for a key.
The script makes a copy of the database in %TEMP%. It gives random selections to `cj`. It fills `dayi` with the rows of `cj`
and with shortcuts, and it adds rows of a user. Then it sends the same searches to both libraries. It prints the number of
the different lists and the median time of one call in microseconds. It removes the copy.
It works on Windows only. Build both libraries without features.

Use:
  python -I scripts/compare_tables.py OLD.dll NEW.dll LIME.db [NUMBER] [SEED]

LIME.db is a common database with the table `cj`. NUMBER is the number of texts for each search, 300 if it is not given.
"""
import ctypes as c
import random
import shutil
import sqlite3
import statistics
import sys
import tempfile
import time
from pathlib import Path


class Text(c.Structure):
    _fields_ = [('data', c.c_void_p), ('length', c.c_size_t)]

    @classmethod
    def of(cls, text):
        data = text.encode('utf-16-le')
        one = cls(c.cast(data, c.c_void_p), len(data) // 2)
        one.keep = data
        return one


class Pair(c.Structure):
    _fields_ = [('first', Text), ('second', Text)]


VISIT = c.CFUNCTYPE(None, c.c_void_p, c.c_int, Text, Text)
VERSION = 'dime-dayi-2-compare'
CJ = {'supplied': 0, 'exact': 1, 'codes': 2, 'pattern': 3, 'word': 4}
DAYI = {'exact': 0, 'shortcut': 1, 'pattern': 2, 'word': 3}


class Library:
    def __init__(self, path, database, read_only):
        self.dll = dll = c.CDLL(str(Path(path).resolve()))
        dll.lime_model_open.argtypes = [Text, Text, c.c_int, c.c_int]
        dll.lime_model_open.restype = c.c_void_p
        dll.lime_model_close.argtypes = [c.c_void_p]
        dll.lime_model_close.restype = None
        dll.lime_model_cj_rows.argtypes = [c.c_void_p, c.c_int, Text, VISIT, c.c_void_p]
        dll.lime_model_dayi_rows.argtypes = [c.c_void_p, Text, c.c_int, Text, VISIT, c.c_void_p]
        dll.lime_model_dayi_store.argtypes = [c.c_void_p, Text, c.POINTER(Pair), c.c_size_t, c.POINTER(Pair), c.c_size_t, c.c_size_t]
        self.model = dll.lime_model_open(Text.of(str(database)), Text.of(''), read_only, 0)
        assert self.model, f'{path} cannot open the database'

    def close(self):
        self.dll.lime_model_close(self.model)

    def rows(self, table, search, text, version=VERSION):
        found = []

        def visit(_, number, code, word):
            found.append((number, c.string_at(code.data, code.length * 2), c.string_at(word.data, word.length * 2)))

        visit = VISIT(visit)
        if table == 'cj':
            return self.dll.lime_model_cj_rows(self.model, CJ[search], Text.of(text), visit, None), found
        return self.dll.lime_model_dayi_rows(self.model, Text.of(version), DAYI[search], Text.of(text), visit, None), found

    def time(self, table, search, text):
        visit = VISIT(lambda *_: None)
        text, version = Text.of(text), Text.of(VERSION)
        start = time.perf_counter_ns()
        if table == 'cj':
            self.dll.lime_model_cj_rows(self.model, CJ[search], text, visit, None)
        else:
            self.dll.lime_model_dayi_rows(self.model, version, DAYI[search], text, visit, None)
        return (time.perf_counter_ns() - start) / 1000


def prepare(library, database, choose):
    db = sqlite3.connect(database)
    rows = db.execute("SELECT code,word FROM cj WHERE length(code)>0 AND trim(word)<>'' ORDER BY _id").fetchall()
    db.execute(f"UPDATE cj SET score=abs(random())%5 WHERE _id%7={choose.randrange(7)}")
    db.commit()
    db.close()
    native = choose.sample(rows, min(30000, len(rows)))
    short = [(code[0] + code[-1], word) for code, word in native if len(code) > 2]
    full = native + short
    keep = [(Text.of(code), Text.of(word)) for code, word in full]
    pairs = (Pair * len(full))(*[Pair(code, word) for code, word in keep])
    opened = Library(library, database, 0)
    assert opened.dll.lime_model_dayi_store(opened.model, Text.of(VERSION), None, 0, pairs, len(full), len(native)) == 1
    opened.close()
    db = sqlite3.connect(database)
    db.executemany('INSERT INTO dayi(code,word,score,basescore) VALUES(?,?,1,0)', [(code, '我') for code, _ in native[:200]])
    db.commit()
    db.close()
    return native


def texts(native, search, count, choose):
    for _ in range(count):
        code, word = choose.choice(native)
        if search == 'word':
            yield choose.choice([word, word, '我', '𠀀', ''])
        elif search in ('codes', 'pattern'):
            place = choose.randrange(len(code))
            yield choose.choice([code[:place + 1] + '*', code[:place] + '?' + code[place + 1:], code[0] + '*' + code[-1], code[:place] + '?*'])
        elif search == 'shortcut':
            yield choose.choice([code[0] + code[-1], code])
        else:
            yield choose.choice([code, code[0], code[:2], code[0] + code[-1], code + 'z'])


def main():
    old_path, new_path, source = sys.argv[1:4]
    count = int(sys.argv[4]) if len(sys.argv) > 4 else 300
    choose = random.Random(int(sys.argv[5]) if len(sys.argv) > 5 else 1)
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        database = Path(folder) / 'lime.db'
        shutil.copyfile(source, database)
        native = prepare(old_path, database, choose)
        old, new = Library(old_path, database, 1), Library(new_path, database, 1)
        for table, searches in (('cj', CJ), ('dayi', DAYI)):
            for search in searches:
                # A word and a pattern without a start read the complete table.
                number = count // 5 if search in ('word', 'pattern', 'codes') else count
                asked = list(texts(native, search, number, choose))
                different = found = 0
                for text in asked:
                    one, two = old.rows(table, search, text), new.rows(table, search, text)
                    found += len(one[1])
                    if one != two:
                        different += 1
                        print('different:', table, search, text, len(one[1]), len(two[1]))
                times = {old: [], new: []}
                for text in asked:
                    order = [old, new]
                    choose.shuffle(order)
                    best = {library: min(library.time(table, search, text) for _ in range(5)) for library in order}
                    for library in order:
                        times[library].append(best[library])
                before, after = (statistics.median(times[library]) for library in (old, new))
                print(f'{table} {search}: {number} lists with {found} rows, {different} different, {before:.1f} us before, {after:.1f} us after')
        wrong = [library.rows('dayi', 'exact', native[0][0], 'dime-dayi-2-other') for library in (old, new)]
        assert wrong == [(0, []), (0, [])], wrong
        old.close()
        new.close()


main()
