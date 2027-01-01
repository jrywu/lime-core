# Purpose: search many inputs with lime-core and count the faults of the order of the 連打 list.
# See docs/#013_ISSUE.md for the faults. It reads the inputs and the tables from a lime.db and never writes to it.
#
# Use:
#   python -I scripts/bulk_ld_check.py LIME_DB --dll LIME_CORE_DLL --out RESULT.json [--tables DIR] [--sample N]
#   python -I scripts/bulk_ld_check.py --compare BEFORE.json AFTER.json --out REPORT.txt
#
# LIME_DB       a common lime.db. It can have empty input tables.
# --dll         lime_core.dll of `cargo build --release --features continuous,backup`
# --tables      the folder Database of LIME. The script fills each empty table of a copy in %TEMP% from <table>.zip, and
#               the table phonetic from phoneticcomplete.zip. These rows never go into the repository.
# --phrases, --characters, --combinations: the number of most frequent phrases (2 to 4 characters) and single characters,
#               and the largest number of code combinations of one phrase. The sample of combinations is fixed (hash of the text).
# --sample N    use only each Nth input. --jobs: processes. --only: table names with commas. --layouts: keyboards with commas, for example standard.
# --quick       search with 快拼 on. LIME_DB needs the index of scripts/build_quick_index.py.
# --limit       the length of each list that the script reads (lime_ld_limit). A text after it counts as missing.
import argparse
import ctypes as c
import hashlib
import itertools
import json
import math
import multiprocessing
import os
import random
import shutil
import sqlite3
import sys
import tempfile
import time
import zipfile
from concurrent.futures import ProcessPoolExecutor, as_completed
from pathlib import Path

TABLES = ['phonetic', 'dayi', 'cj', 'cj4', 'cj5', 'array', 'array10', 'ez', 'ecj', 'hs', 'pinyin', 'scj', 'wb']
UNFINISHED, OTHER_TONE, LOOSE = 4, 2, 16
BUILT = 8
TONES = '3467 '
# Rule 12: a phrase is clearly rarer if its score, a base 10 logarithm, is this much lower.
CLEARLY = 1.0
# LIME_LD_KEYS_...
LAYOUTS = {'standard': 0, 'eten': 1, 'hsu': 4, 'eten26': 5}
ETEN = ("abcdefghijklmnopqrstuvwxyz12347890-=;',./!@#$&*()<>?_+:\"", '81v2uzrc9bdxasiqoknwme,j.l7634f0p;/-yh5tg7634f0p;5tg/yh-')
MEANINGS = {
    'hsu': 'aho b1 cvg d26 eu, fz3 gek hci i9 j54r kd; lx/- ma0 nsp o. pq rb8 sn7 tw um vft wl xj y8 zy q` ,< .>',
    'eten26': 'a8 b1 cvg d27 eu fz6 gr5 hc- i9 jb3 kd4 lx/ ma0 nsp oi pq. qyo rk sn tw; um vef wh, xj yt zl ,< .>',
}
RULES = {1: 'loose text before a known phrase for all keys', 2: 'result that leaves keys before a known phrase for all keys',
         3: 'no result takes all keys and the first one takes fewer than another one', 4: 'known phrase with complete codes is missing or after place 3',
         5: 'phrase with another reading before a phrase with its own reading', 6: 'target lost or falls after a correct key',
         9: 'like 1, for a known longer word (not all its characters are typed)', 10: 'like 2, for a known longer word',
         11: 'like 5, for a known longer word with its own reading',
         12: 'clearly rarer known phrase before a more frequent one, both with a typed key for each character and all keys',
         '5 old': 'like 5, if a last syllable without a tone must be the full reading', '11 old': 'like 11, with the same old definition'}


class Utf8(c.Structure):
    # Not c_char_p: ctypes reads such a field up to a NUL, and the texts have none.
    _fields_ = [('data', c.c_void_p), ('size', c.c_size_t)]


class Status(c.Structure):
    _fields_ = [('code', c.c_int32), ('sqlite', c.c_int32)]


class TableOptions(c.Structure):
    _fields_ = [('database', Utf8), ('table', Utf8), ('keyboard', c.c_int32), ('build', c.c_int32), ('quick', c.c_int32),
                ('sort', c.c_int32), ('near', c.c_int32)]


class Result(c.Structure):
    _fields_ = [('text', Utf8), ('cuts', c.POINTER(c.c_int32)), ('cut_count', c.c_size_t), ('keys', c.c_int32),
                ('source', c.c_uint32), ('flags', c.c_uint32), ('code', Utf8)]


VISIT = c.CFUNCTYPE(None, c.c_void_p, c.POINTER(Result), c.c_size_t)


def view(text):
    data = text.encode('utf-8')
    buffer = c.create_string_buffer(data, len(data))
    result = Utf8(c.addressof(buffer), len(data))
    result.buffer = buffer
    return result


class Session:
    """A session of lime_ld_open_table."""

    def __init__(self, dll, database, table, keyboard=0, build=1, quick=0, sort=1, near=1, limit=100):
        # PyDLL: the thread keeps the interpreter lock during a call. Without it, the callback can end the process.
        self.dll = c.PyDLL(dll)
        self.dll.lime_ld_open_table.restype = self.dll.lime_ld_search.restype = Status
        self.dll.lime_ld_end_input.restype = self.dll.lime_ld_limit.restype = Status
        self.dll.lime_ld_end_input.argtypes = [c.c_void_p]
        self.dll.lime_ld_limit.argtypes = [c.c_void_p, c.c_int32]
        self.dll.lime_ld_search.argtypes = [c.c_void_p, Utf8, VISIT, c.c_void_p]
        self.handle = c.c_void_p()
        names = view(database), view(table)
        options = TableOptions(*names, keyboard, build, quick, sort, near)
        status = self.dll.lime_ld_open_table(c.byref(options), c.byref(self.handle))
        assert status.code == 0, (table, status.code, status.sqlite)
        assert self.dll.lime_ld_limit(self.handle, limit).code == 0
        self.found = []
        self.visit = VISIT(self.collect)

    def collect(self, _, results, count):
        for i in range(count):
            one = results[i]
            text = c.string_at(one.text.data, one.text.size).decode('utf-8')
            self.found.append((text, one.keys, tuple(one.cuts[:one.cut_count]), one.source, one.flags))

    def search(self, keys):
        self.found = []
        text = view(keys)
        status = self.dll.lime_ld_search(self.handle, text, self.visit, None)
        assert status.code == 0, (keys, status.code, status.sqlite)
        return self.found

    def end(self):
        self.dll.lime_ld_end_input(self.handle)


def prepare(source, tables, work):
    """A copy of the database with rows in each input table that has a zip file."""
    target = work / 'lime.db'
    shutil.copy(source, target)
    db = sqlite3.connect(target)
    for table in TABLES:
        if not db.execute("SELECT 1 FROM sqlite_master WHERE name=?", (table,)).fetchone():
            continue
        archive = Path(tables or '') / ('phoneticcomplete.zip' if table == 'phonetic' else table + '.zip')
        if not tables or db.execute(f'SELECT 1 FROM {table} LIMIT 1').fetchone() or not archive.exists():
            continue
        with zipfile.ZipFile(archive) as packed:
            name = packed.namelist()[0]
            packed.extract(name, work / table)
        db.execute('ATTACH ? AS other', (str(work / table / name),))
        found = db.execute("SELECT name FROM other.sqlite_master WHERE type='table' AND name=?", (table,)).fetchone()
        if found:
            columns = [row[1] for row in db.execute(f'PRAGMA other.table_info({table})')]
            both = ','.join(row[1] for row in db.execute(f'PRAGMA main.table_info({table})') if row[1] in columns and row[1] != '_id')
            db.execute(f'INSERT INTO main.{table}({both}) SELECT {both} FROM other.{table} ORDER BY _id')
        db.commit()
        db.execute('DETACH other')
    db.close()
    return target


def model(database, phrases, characters):
    db = sqlite3.connect(f'file:{database}?mode=ro', uri=True)
    scores = dict(db.execute("SELECT word,basescore FROM ngram WHERE context='' AND basescore IS NOT NULL"))
    readings = {}
    for context, word in db.execute("SELECT context,word FROM ngram WHERE context>='@' AND context<'A' AND basescore IS NOT NULL AND length(word)>1"):
        readings.setdefault(word, []).append(context[1:].split(' '))
    pairs = {(a, b) for a, b in db.execute("SELECT context,word FROM ngram WHERE context<>'' AND context<'@' OR context>='A' AND context<'~'")}
    db.close()
    best = sorted(scores, key=lambda w: (-scores[w], w))
    return (scores, readings, pairs, [w for w in best if 2 <= len(w) <= 4][:phrases], [w for w in best if len(w) == 1][:characters])


def bare(code):
    return ''.join(key for key in code if key not in TONES)


def typed_keys(layout, code):
    if layout == 'standard':
        return code
    if layout == 'eten':
        back = {}
        for key, standard in zip(*ETEN):
            back.setdefault(standard, key)
    else:
        back = {}
        for entry in MEANINGS[layout].split(' '):
            for standard in entry[1:]:
                back.setdefault(standard, entry[0])
    return ''.join(back.get(key, key) for key in code)


def table_codes(database, table):
    db = sqlite3.connect(f'file:{database}?mode=ro', uri=True)
    codes, phrases = {}, set()
    for code, word in db.execute(f"SELECT code,word FROM {table} WHERE word<>'' AND code<>'' ORDER BY _id"):
        word = word.strip()
        if len(word) == 1:
            if code not in codes.setdefault(word, []):
                codes[word].append(code)
        elif word:
            phrases.add((word, code))
    db.close()
    return codes, phrases


def combinations(table, word, codes, most):
    """The first code of each character, and then a fixed sample of the other combinations."""
    all_codes = [codes[ch] for ch in word]
    total = math.prod(len(one) for one in all_codes)
    result = []
    for number in [0, *sorted(random.Random(table + word).sample(range(1, total), min(most - 1, total - 1)))]:
        chosen = []
        for one in all_codes:
            number, place = divmod(number, len(one))
            chosen.append(one[place])
        result.append(tuple(chosen))
    return result


def inputs(args, table, forms, database, scores, phrases, characters, pairs):
    """(kind, target, typed code of each character) in the standard keys of the table"""
    codes, rows = table_codes(database, table)
    tones = forms
    found = []
    for word in phrases:
        if all(ch in codes for ch in word):
            found.extend(('phrase', word, one) for one in combinations(table, word, codes, args.combinations))
    for word in characters:
        if word in codes:
            found.extend(('character', word, (one,)) for one in codes[word])
    # Two known words that the model does not know as a pair: the right result is a joined text.
    words = [w for w in phrases if len(w) == 2 and all(ch in codes for ch in w)][:600]
    for one, two in zip(words[::2], words[1::2]):
        if (one, two) not in pairs and one + two not in scores:
            found.append(('two words', one + two, tuple(codes[ch][0] for ch in one + two)))
    found = found[::args.sample]
    if tones == 'toned':
        return [(kind, word, tuple(code if code[-1] in '3467 ' else code + ' ' for code in one)) for kind, word, one in found]
    if tones == 'toneless':
        return [(kind, word, tuple(bare(code) for code in one)) for kind, word, one in found]
    return found


def own_fit(readings, word, cuts, typed, started, old=False):
    # A last syllable without a tone or Space is open, so it can be the start of the reading (not in the old definition).
    started = started or not old and not set(typed[sum(cuts[:-1]):sum(cuts)]) & set('3467 ')
    found = readings.get(word)
    if not found:
        return None
    for reading in found:
        if len(reading) != len(word):
            continue
        at = 0
        for i, size in enumerate(cuts):
            part, own = bare(typed[at:at + size]), bare(reading[i])
            at += size
            if not (own == part or started and i + 1 == len(cuts) and own.startswith(part)):
                break
            tone = next((k for k in reversed(typed[at - size:at]) if k in '3467'), None)
            mine = next((k for k in reversed(reading[i]) if k in '3467'), None)
            if tone and tone != '7' and mine != '7' and word[i] not in '一不' and mine != tone:
                break
        else:
            return True
    return False


class Judge:
    def __init__(self, scores, readings, standard_phonetic, own=False):
        # own: the keys tell which reading of a phrase fits, so rule 12 compares only phrases with the same status.
        self.scores, self.readings, self.standard, self.own = scores, readings, standard_phonetic, own

    def known(self, one, size):
        text, keys, _, source, flags = one
        # A row for another tone than the typed one is not a match of the typed keys.
        return len(text) >= 2 and keys == size and source != BUILT and source != 0 and not flags & OTHER_TONE

    def faults(self, found, typed):
        size = len(typed)
        faults = []
        whole = any(len(t) == 1 and k == size and not f & (UNFINISHED | OTHER_TONE) for t, k, _, _, f in found)
        known = [i for i, one in enumerate(found) if self.known(one, size)]
        # A longer word has characters without a typed key, so it has fewer cuts than characters.
        longer = {i for i in known if found[i][2] and len(found[i][2]) < len(found[i][0])}
        for typed_all, loose_rule, leaves_rule in (([i for i in known if i not in longer], 1, 2), (sorted(longer), 9, 10)):
            if not whole and typed_all:
                last = typed_all[-1]
                if any(one[4] & LOOSE for one in found[:last]):
                    faults.append(loose_rule)
                if any(one[1] < size for one in found[:last]):
                    faults.append(leaves_rule)
        if found and not any(one[1] == size for one in found) and found[0][1] < max(one[1] for one in found):
            faults.append(3)
        if self.standard and not whole:
            fits = [(own_fit(self.readings, found[i][0], found[i][2], typed, bool(found[i][4] & UNFINISHED)), i in longer)
                    for i in known[:15]]
            other = next((n for n, (fit, _) in enumerate(fits) if fit is False), len(fits))
            for rule, is_longer in (5, False), (11, True):
                if (True, is_longer) in fits[other:]:
                    faults.append(rule)
            fits = [(own_fit(self.readings, found[i][0], found[i][2], typed, bool(found[i][4] & UNFINISHED), True), i in longer)
                    for i in known[:15]]
            other = next((n for n, (fit, _) in enumerate(fits) if fit is False), len(fits))
            for rule, is_longer in ('5 old', False), ('11 old', True):
                if (True, is_longer) in fits[other:]:
                    faults.append(rule)
        if not whole:
            # The highest score that comes later, for each status
            best = {}
            for i in reversed(known):
                text, _, cuts, _, flags = found[i]
                if len(cuts) != len(text) or text not in self.scores:
                    continue
                status = own_fit(self.readings, text, cuts, typed, bool(flags & UNFINISHED)) if self.own else None
                if best.get(status, -99) - self.scores[text] >= CLEARLY:
                    faults.append(12)
                    break
                best[status] = max(best.get(status, -99), self.scores[text])
        return faults, whole, known


def loose_after_characters(found):
    """The texts of a variant that lime-core does not have: a LOOSE text also comes after the single characters."""
    last = max((i for i, one in enumerate(found) if len(one[0]) == 1 and not one[4] & OTHER_TONE), default=-1)
    moved = [one[0] for one in found[:last] if one[4] & LOOSE]
    texts = [one[0] for one in found[:last + 1] if not one[4] & LOOSE or len(one[0]) == 1]
    return texts + moved + [one[0] for one in found[last + 1:]]


def run(job):
    args, database, table, layout, forms, scores, readings, pairs, phrases, characters = job
    cases = inputs(args, table, forms, database, scores, phrases, characters, pairs)
    keyboard = LAYOUTS[layout]
    # Only build 1 (智慧組詞 on): a list with the option off has no joined text and keeps its result.
    session = Session(args.dll, str(database), table, keyboard=keyboard, build=1, quick=int(args.quick), limit=args.limit)
    judge = Judge(scores, readings, table == 'phonetic' and layout == 'standard', table == 'phonetic' and layout in ('standard', 'eten'))
    name = f'{table}/{layout}/{forms}' if table == 'phonetic' else table
    totals = {r: 0 for r in RULES}
    searches, times, examples, places, no_reading = 0, [], {}, {}, set()
    empty, short = 0, 0

    def example(rule, typed, word, found):
        kept = examples.setdefault(str(rule), [])
        kept.append((scores.get(word, -99), name, typed, word, [f'{t}{k}' for t, k, _, _, _ in found[:4]]))
        if len(kept) > 60:
            kept.sort(reverse=True)
            del kept[30:]

    def better(found, known, word):
        return sum(1 for i in known if scores.get(found[i][0], -99) > scores.get(word, -99))

    def fit(word, codes, standard):
        # False: the target is typed with a reading of a character that is not its own one in the model (注音 only).
        if table != 'phonetic' or len(word) != len(codes):
            return None
        cuts = [len(code) for code in codes]
        cuts[-1] = len(standard) - sum(cuts[:-1])
        return own_fit(readings, word, cuts, standard, True)

    def variant_place(found, word):
        texts = loose_after_characters(found)
        return texts.index(word) if word in texts else None

    for kind, word, codes in cases:
        full = ''.join(codes)
        typed_all = typed_keys(layout, full)
        previous, lost = None, set()
        started = len(''.join(codes[:-1])) + 1
        for end in range(1, len(typed_all) + 1):
            typed, standard = typed_all[:end], full[:end]
            begin = time.perf_counter()
            found = session.search(typed)
            times.append(time.perf_counter() - begin)
            searches += 1
            empty += not found
            short += bool(found) and not any(one[1] == len(typed) for one in found)
            faults, whole, known = judge.faults(found, standard)
            for rule in faults:
                if rule not in lost or end == len(typed_all):
                    example(rule, typed, word, found)
                lost.add(rule)
            place = next((i for i, one in enumerate(found) if one[0] == word), None)
            # Rule 6
            if kind != 'character' and end > 1 and previous is not None and (place is None or previous < 10 and place >= 20):
                if better(found, known, word) < (20 if place is not None else 100):
                    lost.add(6)
                    example(6, typed, word, found)
            previous = place
            if end == len(typed_all) and kind != 'character':
                # Rule 4: all codes are complete.
                if (kind == 'phrase' and word in scores and not whole and fit(word, codes, standard) is not False
                        and (place is None or place >= 3) and better(found, known, word) < 3):
                    lost.add(4)
                    example(4, typed, word, found)
                places[f'final {kind} {word} {typed}'] = [place, fit(word, codes, standard), variant_place(found, word)]
            elif end >= started and kind == 'phrase':
                stage = 'started' if end == started else 'last'
                places[f'{stage} {kind} {word} {typed}'] = [place, fit(word, codes, standard), variant_place(found, word)]
            if judge.standard:
                no_reading.update(found[i][0] for i in known[:5] if found[i][0] not in readings)
        for rule in lost:
            totals[rule] += 1
        session.end()
    return name, {'inputs': len(cases), 'searches': searches, 'totals': totals, 'times': times[::20], 'examples': examples,
                  'places': places, 'no_reading': len(no_reading),
                  'empty': empty, 'short': short}


# The comparison part for the later test with everything off (lime-core issue 14). No mode runs it yet. The reference
# is the rows of exactly the typed code in table order. DIME (origin/master) can differ for these reasons, which are listed and
# are not faults: a custom table before or after the main table, wildcard keys, a punctuation table of 注音, the Array short,
# special, phrase and Unicode extension tables, Dayi shortcuts, the Big5 filter table, 繁簡 conversion of the output, 注音 any-tone
# search, and AutoCompose with longer codes.
def table_rows(database, table, code):
    db = sqlite3.connect(f'file:{database}?mode=ro', uri=True)
    rows = [word.strip() for word, in db.execute(f"SELECT word FROM {table} WHERE code=? AND word<>'' ORDER BY _id", (code,))]
    db.close()
    return [word for word in rows if word]


def differences(rows, found):
    """(cause, text) for each difference between the reference rows and the candidates of lime-core"""
    expected = list(dict.fromkeys(rows))
    result = [('missing row', word) for word in expected if word not in found]
    result += [('not a row of this code', word) for word in found if word not in expected]
    if len(rows) != len(expected):
        result.append(('the table has the same row two times', ' '.join(rows)))
    if not result and found != expected:
        result.append(('other order', ' '.join(found)))
    return result


def search(args):
    work = Path(tempfile.mkdtemp(prefix='lime-bulk-'))
    try:
        database = prepare(args.database, args.tables, work)
        scores, readings, pairs, phrases, characters = model(database, args.phrases, args.characters)
        db = sqlite3.connect(database)
        present = [t for t in TABLES if db.execute('SELECT 1 FROM sqlite_master WHERE name=?', (t,)).fetchone()
                   and db.execute(f'SELECT 1 FROM {t} LIMIT 1').fetchone()]
        db.close()
        if args.only:
            present = [t for t in present if t in args.only.split(',')]
        jobs = []
        for table in present:
            variants = [(layout, forms) for layout in LAYOUTS for forms in ('toned', 'toneless')] if table == 'phonetic' else [('standard', 'codes')]
            variants = [one for one in variants if not args.layouts or one[0] in args.layouts.split(',')]
            for layout, forms in variants:
                jobs.append((args, database, table, layout, forms, scores, readings, pairs, phrases, characters))
        results = {}
        # A process that ends without a result gives an error here, and no endless wait.
        with ProcessPoolExecutor(args.jobs, mp_context=multiprocessing.get_context('spawn')) as pool:
            for job in as_completed([pool.submit(run, one) for one in jobs]):
                name, result = job.result()
                results[name] = result
                print(name, result['inputs'], 'inputs', result['searches'], 'searches', flush=True)
        Path(args.out).write_text(json.dumps({'tables': present, 'scores': {w: scores[w] for w in phrases}, 'results': results}, ensure_ascii=False), encoding='utf-8')
    finally:
        shutil.rmtree(work, ignore_errors=True)


def summary(data):
    lines = []
    for name, one in sorted(data['results'].items()):
        times = sorted(one['times'])
        mean = sum(times) / len(times) * 1000 if times else 0
        p95 = times[int(len(times) * .95)] * 1000 if times else 0
        lines.append(f"{name}: inputs {one['inputs']}, searches {one['searches']}, ms {mean:.2f} mean {p95:.2f} p95, "
                     f"phrases without a reading {one['no_reading']}, empty lists {one.get('empty')}, "
                     f"lists without a result for all keys {one.get('short')}")
    return lines


def report(args):
    before, after = (json.loads(Path(p).read_text(encoding='utf-8')) for p in args.compare) if len(args.compare) == 2 else (
        json.loads(Path(args.compare[0]).read_text(encoding='utf-8')), None)
    out = ['Faults are counted per input (all its prefixes), per rule: ' + '; '.join(f'{k}={v}' for k, v in RULES.items()), '']
    out.append('table | rule | before' + (' | after' if after else ''))
    sums = {}
    for name in sorted(before['results']):
        for rule in RULES:
            pair = [data['results'][name]['totals'][str(rule)] for data in (before, after) if data]
            sums[rule] = [a + b for a, b in zip(sums.get(rule, [0] * len(pair)), pair)]
            if any(pair):
                out.append(f'{name} | {rule} | ' + ' | '.join(map(str, pair)))
    out += ['', 'TOTAL | rule | before' + (' | after' if after else '')]
    out += [f'all | {r} | ' + ' | '.join(map(str, v)) for r, v in sorted(sums.items(), key=lambda one: str(one[0]))]
    out += ['', 'Search time before'] + summary(before)
    if after:
        out += ['', 'Search time after'] + summary(after)
        worse, better, fallen, other = [], 0, [], []
        for name in sorted(before['results']):
            old, new = before['results'][name]['places'], after['results'][name]['places']
            for key, (place, own, _) in old.items():
                now = new.get(key, [None])[0]
                a, b = (999 if place is None else place), (999 if now is None else now)
                if b > a and own is False:
                    other.append((a == 0, b - a, name, key, place, now))
                elif b > a:
                    worse.append((a == 0, b - a, name, key, place, now))
                    if key.split()[1] == 'two':
                        fallen.append((name, key, place, now))
                elif b < a:
                    better += 1
        first = sum(1 for one in worse if one[0])
        out += ['', f'Target places: {better} better, {len(worse)} worse, {first} lost the first place, joined texts of two words that fell: {len(fallen)}']
        counts = {}
        for one in worse:
            table = (one[2], one[3].split()[0])
            counts[table] = counts.get(table, 0) + 1
        out += [f'worse {name} {stage}: {n}' for (name, stage), n in sorted(counts.items())]
        out += ['', f'Targets typed with a reading that is not their own one (they go back on purpose, not counted above): {len(other)}']
        out += [f'{name} {key}: {place} -> {now}' for _, _, name, key, place, now in sorted(other, reverse=True)[:10]]
        out += ['', '50 worst places that got worse (first places first):']
        out += [f'{name} {key}: {place} -> {now}' for _, _, name, key, place, now in sorted(worse, reverse=True)[:50]]
        # Each phrase one time, with its largest change. A phrase can be in both lists.
        moved = ({}, {})
        for name in sorted(before['results']):
            new = after['results'][name]['places']
            for key, (place, _, _) in before['results'][name]['places'].items():
                stage, kind, word = key.split()[:3]
                now = new.get(key, [None])[0]
                a, b = (999 if place is None else place), (999 if now is None else now)
                if kind == 'phrase' and a != b:
                    side = moved[b > a]
                    if word not in side or abs(b - a) > side[word][0]:
                        side[word] = (abs(b - a), name, key, place, now)
        for title, side in zip(('better', 'worse'), moved):
            order = sorted(side, key=lambda w: (-before['scores'].get(w, -99), w))
            out += ['', f'Phrases that got {title}: {len(side)}. The 30 most frequent, each with its largest change:']
            out += [f'{w} {before["scores"].get(w, -99):.2f} {side[w][1]} {side[w][2]}: {side[w][3]} -> {side[w][4]}' for w in order[:30]]
        out += ['', 'Joined texts of two words that fell (at most 30):'] + [f'{n} {k}: {a} -> {b}' for n, k, a, b in fallen[:30]]
    chosen = after or before
    gains, losses = [], []
    for name, one in sorted(chosen['results'].items()):
        for key, (place, _, variant) in one['places'].items():
            a, b = (999 if place is None else place), (999 if variant is None else variant)
            if a != b:
                (gains if b < a else losses).append((a == 0 or b == 0, abs(b - a), name, key, place, variant))
    out += ['', 'Variant, measured only: a LOOSE text also comes after the single characters. Target places against the version above: '
            f'{len(gains)} better, {len(losses)} worse, {sum(1 for one in losses if one[4] == 0)} lose the first place']
    for title, rows in (('better', gains), ('worse', losses)):
        out += [f'variant {title} {name} {key}: {a} -> {b}' for _, _, name, key, a, b in sorted(rows, reverse=True)[:15]]
    worst = []
    for one in chosen['results'].values():
        for key, kept in one['examples'].items():
            worst += [(row[0], key, row) for row in kept[:30]]
    worst.sort(key=lambda w: (-w[0], w[1]))
    out += ['', f'50 worst remaining cases ({"after" if after else "before"}), most frequent target first:']
    shown = {}
    for _, key, (_, name, typed, word, first) in worst:
        if shown.get(key, 0) < 5 and sum(shown.values()) < 50:
            shown[key] = shown.get(key, 0) + 1
            out.append(f'rule {key} {name} keys={typed!r} target={word} list={" ".join(first)}')
    Path(args.out).write_text('\n'.join(out) + '\n', encoding='utf-8')


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('database', nargs='?', type=Path)
    parser.add_argument('--dll')
    parser.add_argument('--tables')
    parser.add_argument('--out', required=True)
    parser.add_argument('--compare', nargs='+')
    parser.add_argument('--phrases', type=int, default=5000)
    parser.add_argument('--characters', type=int, default=500)
    parser.add_argument('--combinations', type=int, default=2)
    parser.add_argument('--sample', type=int, default=1)
    parser.add_argument('--limit', type=int, default=100)
    parser.add_argument('--jobs', type=int, default=max(1, (os.cpu_count() or 4) - 4))
    parser.add_argument('--only')
    parser.add_argument('--layouts')
    parser.add_argument('--quick', action='store_true')
    args = parser.parse_args()
    if args.compare:
        report(args)
    else:
        search(args)


if __name__ == '__main__':
    main()
