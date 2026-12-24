"""Compare the next words of lime-core with the table `related` of LIME, and measure the time and the memory.

Purpose: include/lime_next.h with a real model and real texts. The script calls the C functions of a release build. It reads all
files and writes none. It prints only shares and times, and no text and no score.

Use:
  cargo build --release --all-features
  python scripts/evaluate_next_words.py --library target/release/lime_core.dll --model MODEL --related LIME_DB --texts TEXT ...

--model    a model database of DIME. No other program can change it during the test.
--related  lime.db of LIME, with the supplied table `related`
--texts    UTF-8 texts that the model does not contain, one sentence in each line. A space or U+3000 is a border between two words.
           A file without borders gives only the case of single characters.
--places   the number of places in each text and case. The places are always the same for the same texts.
--time     only the time and the memory

The cases:
  characters   the user commits each character alone
  words        the user commits each word. The numbers are for the commits with two or more characters.
A result is correct if the text of the author continues with it. `saved` is the average number of characters that the longest correct
result of the first five gives. The list of LIME is the statement of LimeDB.getRelatedPhrase without learned pairs.
"""
import argparse
import ctypes as C
import random
import re
import sqlite3
import sys
import time
from pathlib import Path

CHINESE = re.compile('[\u3400-\u4dbf\u4e00-\u9fff\U00020000-\U000323af]+')


class Text(C.Structure):
    _fields_ = [('data', C.c_char_p), ('size', C.c_size_t)]


class Result(C.Structure):
    _fields_ = [('code', C.c_int32), ('sqlite', C.c_int32)]


class Word(C.Structure):
    _fields_ = [('data', C.c_void_p), ('size', C.c_size_t), ('before', C.c_int32), ('kind', C.c_int32)]


VISIT = C.CFUNCTYPE(None, C.c_void_p, C.POINTER(Word), C.c_size_t)


def utf8(text):
    data = text.encode()
    return Text(data, len(data))


class Next:
    def __init__(self, library, model):
        self.library = C.CDLL(str(Path(library).resolve()))
        self.library.lime_next_open.restype = self.library.lime_next_words.restype = Result
        self.library.lime_next_close.restype = None
        self.library.lime_next_close.argtypes = [C.c_void_p]
        self.library.lime_next_open.argtypes = [Text, Text, C.POINTER(C.c_void_p)]
        self.library.lime_next_words.argtypes = [C.c_void_p, Text, C.c_int32, C.c_void_p, C.c_size_t, C.c_int32, VISIT, C.c_void_p]
        self.handle, self.found = C.c_void_p(), []
        self.visit = VISIT(self.take)
        self.check(self.library.lime_next_open(utf8(str(model)), utf8(''), C.byref(self.handle)))

    @staticmethod
    def check(result):
        if result.code:
            raise SystemExit(f'error {result.code}, SQLite {result.sqlite}')

    def take(self, _, words, count):
        self.found = [C.string_at(words[i].data, words[i].size).decode() for i in range(count)]

    def words(self, text, last, limit):
        self.check(self.library.lime_next_words(self.handle, utf8(text), last, None, 0, limit, self.visit, None))
        return self.found

    def close(self):
        self.library.lime_next_close(self.handle)


def places(path):
    """For each case: the text before the cursor, the last commit, and the text after it"""
    single, words = [], []
    for line in Path(path).read_text(encoding='utf-8-sig').splitlines():
        parts = re.split('[ \u3000]+', line.strip())
        borders = len(parts) > 1
        full, starts, at = ''.join(parts), {}, 0
        for part in parts:
            starts[at + len(part)] = part
            at += len(part)
        for run in CHINESE.finditer(full):
            for i in range(run.start() + 1, run.end()):
                before, after = full[run.start():i], full[i:run.end()]
                single.append((before, full[i - 1], after))
                if borders and len(starts.get(i, '')) > 1 and CHINESE.fullmatch(starts[i]):
                    words.append((before, starts[i], after))
    return {'characters': single, 'words': words}


def related(database, commit):
    """The first page of LIME: the pairs of the commit, and then the pairs of its last character"""
    rows = database.execute('SELECT cword FROM related WHERE (pword=? OR pword=?) AND cword IS NOT NULL '
                            'ORDER BY length(pword) DESC, basescore DESC LIMIT 15', (commit, commit[-1]))
    return list(dict.fromkeys(row[0] for row in rows))


def shares(label, lists, cases):
    first, saved, empty = [0, 0, 0], 0, 0
    for found, (_, _, after) in zip(lists, cases):
        right = [i for i, word in enumerate(found[:10]) if after.startswith(word)]
        for i, count in enumerate((1, 5, 10)):
            first[i] += bool(right) and right[0] < count
        saved += max((len(found[i]) for i in right if i < 5), default=0)
        empty += not found
    count = len(cases)
    numbers = ' '.join(f'{100 * n / count:7.1f}' for n in [*first, empty])
    print(f'    {label:28}{numbers} {saved / count:7.2f}')


def memory():
    """The private memory of this process in bytes. Only Windows."""
    class Counters(C.Structure):
        _fields_ = [('size', C.c_uint32), ('faults', C.c_uint32)] + [(f'n{i}', C.c_size_t) for i in range(9)]
    if sys.platform != 'win32':
        return 0
    counters = Counters(size=C.sizeof(Counters))
    kernel = C.windll.kernel32
    kernel.GetCurrentProcess.restype = C.c_void_p
    kernel.K32GetProcessMemoryInfo(C.c_void_p(kernel.GetCurrentProcess()), C.byref(counters), counters.size)
    return counters.n8


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ('library', 'model', 'related'):
        parser.add_argument(f'--{name}', required=True)
    parser.add_argument('--texts', nargs='+', required=True)
    parser.add_argument('--places', type=int, default=2000)
    parser.add_argument('--time', action='store_true')
    options = parser.parse_args()
    core = Next(options.library, options.model)
    lime = sqlite3.connect(f'{Path(options.related).resolve().as_uri()}?mode=ro&immutable=1', uri=True)
    everything = []
    for path in options.texts:
        for case, cases in places(path).items():
            cases = random.Random(1).sample(cases, min(options.places, len(cases)))
            everything += cases
            if options.time or not cases:
                continue
            print(f'{Path(path).stem}, {case}, {len(cases)} places')
            print(f'    {"":28}{"first":>7} {"1-5":>7} {"1-10":>7} {"empty":>7} {"saved":>7}')
            shares('table of LIME', [related(lime, last) for _, last, _ in cases], cases)
            shares('lime-core, last commit', [core.words(last, len(last), 10) for _, last, _ in cases], cases)
            shares('lime-core, text', [core.words(text, len(last), 10) for text, last, _ in cases], cases)
    core.close()
    # A new handle, so the first calls read the file and the memory is only for this handle.
    before, start, times = memory(), time.perf_counter(), []
    core = Next(options.library, options.model)
    opened = time.perf_counter() - start
    for text, last, _ in everything:
        start = time.perf_counter()
        core.words(text, len(last), 15)
        times.append((time.perf_counter() - start) * 1000)
    used = memory() - before
    times.sort()
    middle, most = times[len(times) // 2], times[len(times) * 95 // 100]
    print(f'open {opened * 1000:.1f} ms. {len(times)} calls: middle {middle:.2f} ms, 95 % {most:.2f} ms, longest {times[-1]:.2f} ms')
    print(f'memory of the open handle after the calls: {used / 1e6:.1f} MB')
    core.close()


if __name__ == '__main__':
    main()
