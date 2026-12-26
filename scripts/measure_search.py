"""Measure the time for one key and the memory of the searches of two builds of lime-core.

Purpose: a change of the common search (docs/DESIGN_ONE_ENGINE.md, section 6) must not make a search slower. The script types the same random texts key
by key into 連打 (注音 without tones, and one input of about 200 keys) and into 智慧選字 (注音). Each library runs in its own
process, one after the other and several times. It prints the median, the 95 % value and the slowest time for one key, and the
memory that the process has more after the long input. It also prints the time to open a session of 連打, the first time and the
second time, and the memory for it. If a library has lime_ld_before, the script also types all texts after a text in the
application, and it prints the first key of each input alone, because this key divides the text before the input. A computer with other work gives larger times, so compare only the
two libraries of one run.

Use, on Windows only:
  python -I scripts/measure_search.py OLD.dll NEW.dll MODEL.db PHONETIC.db [ROUNDS]

Build both libraries with the features `backup` and `continuous`. MODEL.db has the table ngram, and PHONETIC.db has the table
phonetic. If PHONETIC.db has the table im, the version of the supplied table is there, and 連打 uses the shares of the readings. ROUNDS is 3 if it is not given. The script works with a copy in %TEMP% and removes it.
"""
import ctypes as c
import json
import random
import shutil
import sqlite3
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.dont_write_bytecode = True
import compare_searches
import compare_selection


class Memory(c.Structure):
    _fields_ = [('size', c.c_uint32), ('faults', c.c_uint32)] + [(name, c.c_size_t) for name in (
        'peak_working', 'working', 'peak_paged', 'paged', 'peak_nonpaged', 'nonpaged', 'pagefile', 'peak_pagefile', 'private')]


def private():
    """The private memory of this process in bytes"""
    found = Memory(size=c.sizeof(Memory))
    kernel = c.WinDLL('kernel32')
    kernel.GetCurrentProcess.restype = c.c_void_p
    kernel.K32GetProcessMemoryInfo.argtypes = [c.c_void_p, c.POINTER(Memory), c.c_uint32]
    assert kernel.K32GetProcessMemoryInfo(kernel.GetCurrentProcess(), c.byref(found), found.size)
    return found.private


def run(library, database, texts):
    """Type all texts with one library. The result has the times in ms for each kind, and the memory in KB."""
    lists, scores, code_of = compare_selection.read_table(database, 'phonetic', False)
    text = compare_searches.Text.of
    dll = c.CDLL(str(Path(library).resolve()))
    dll.lime_ld_open_table.argtypes = [c.POINTER(compare_searches.Table), c.POINTER(c.c_void_p)]
    dll.lime_ld_search.argtypes = [c.c_void_p, compare_searches.Text, compare_searches.VISIT, c.c_void_p]
    dll.lime_ld_end_input.argtypes = [c.c_void_p]
    dll.lime_ld_close.argtypes = [c.c_void_p, c.c_void_p]
    names = text(database), text('phonetic')  # A structure has only the address, so the texts must stay here.
    search, table = c.c_void_p(), compare_searches.Table(*names, 0, 1, 0, 1, 0)
    result, before = {}, private()
    for kind in ('open the first session', 'open the second session'):
        if search:
            dll.lime_ld_close(search, None)
        start = time.perf_counter()
        assert dll.lime_ld_open_table(c.byref(table), c.byref(search)) == 0
        result[kind] = [(time.perf_counter() - start) * 1000]
    result['memory of a session'] = (private() - before) / 1024
    nothing = compare_searches.VISIT(lambda *_: None)

    def type_keys(kind, keys):
        times = result.setdefault(kind, [])
        for end in range(1, len(keys) + 1):
            part = text(keys[:end])
            start = time.perf_counter()
            assert dll.lime_ld_search(search, part, nothing, None) == 0
            times.append((time.perf_counter() - start) * 1000)

    keys = [''.join(x for one in line for x in code_of[one] if x not in '3467 ') for line in texts]
    for one in keys:
        type_keys('連打', one)
        dll.lime_ld_end_input(search)
    if hasattr(dll, 'lime_ld_before'):
        dll.lime_ld_before.argtypes = [c.c_void_p, compare_searches.Text, c.c_void_p]
        for one, line in zip(keys, texts[1:] + texts[:1]):
            assert dll.lime_ld_before(search, text(line), None) == 0
            type_keys('連打 after a text', one)
            result.setdefault('連打 after a text, first key', []).append(result['連打 after a text'][-len(one)])
            dll.lime_ld_end_input(search)
    before = private()
    type_keys('連打, 200 keys', ''.join(keys)[:200])
    result['memory of 200 keys'] = (private() - before) / 1024
    dll.lime_ld_end_input(search)
    dll.lime_ld_close(search, None)

    model = compare_selection.Library(library, database)
    for line in texts:
        units = [(code_of[x], lists[code_of[x]], scores[code_of[x]], 0) for x in line]
        result.setdefault('智慧選字', []).extend(model.time(units, 1))
    model.close()
    print(json.dumps(result))


def main():
    old, new, model, phonetic = sys.argv[1:5]
    rounds = int(sys.argv[5]) if len(sys.argv) > 5 else 3
    sys.stdout.reconfigure(encoding='utf-8')
    with tempfile.TemporaryDirectory(prefix='lime-measure-', ignore_cleanup_errors=True) as folder:
        path = Path(folder) / 'lime.db'
        shutil.copyfile(model, path)
        db = sqlite3.connect(path)
        db.execute('ATTACH ? AS source', (phonetic,))
        db.execute(db.execute("SELECT sql FROM source.sqlite_master WHERE name='phonetic'").fetchone()[0])
        db.execute('INSERT INTO main.phonetic SELECT * FROM source.phonetic')
        if db.execute("SELECT 1 FROM source.sqlite_master WHERE name='im'").fetchone():
            db.execute('CREATE TABLE IF NOT EXISTS im AS SELECT * FROM source.im')
        db.execute('CREATE INDEX phonetic_code ON phonetic(code)')
        db.execute('CREATE INDEX phonetic_code3r ON phonetic(code3r)')
        known = {word for word, in db.execute('SELECT word FROM phonetic WHERE length(word)=1')}
        words = [word for word, in db.execute("SELECT word FROM ngram WHERE context='' AND length(word) BETWEEN 2 AND 4 "
                                              'ORDER BY basescore DESC,word LIMIT 20000') if known.issuperset(word)]
        db.commit()
        db.close()
        chance = random.Random(1)
        texts = [''.join(chance.choice(words) for _ in range(5)) for _ in range(25)]
        found = {old: [], new: []}
        for _ in range(rounds):
            for library in (old, new):
                call = [sys.executable, '-I', __file__, '--one', library, str(path), json.dumps(texts)]
                found[library].append(json.loads(subprocess.run(call, check=True, capture_output=True, text=True).stdout))
    for library in (old, new):
        print(Path(library).name)
        for kind in found[library][0]:
            if kind.startswith('memory'):
                print(f'  {kind}: {statistics.median(one[kind] for one in found[library]):.0f} KB')
                continue
            # The best time of each key in all rounds. The other work of the computer makes a key slower only.
            times = sorted(map(min, zip(*(one[kind] for one in found[library]))))
            print(f'  {kind}: {len(times)} keys, median {statistics.median(times):.3f} ms, 95 % {times[len(times) * 95 // 100]:.3f} ms, '
                  f'slowest {times[-1]:.3f} ms')


if __name__ == '__main__':
    if sys.argv[1:2] == ['--one']:
        run(sys.argv[2], sys.argv[3], json.loads(sys.argv[4]))
    else:
        main()
