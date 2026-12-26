"""Compare the results of two builds of lime-core: the complete lists of 連打 and 快拼, and the next words.

Purpose: a change of the common search (docs/DESIGN_ONE_ENGINE.md, section 6) must not change a result. The script makes a copy of the model in %TEMP%,
adds random data of a user (uses, pairs, and the marks of added, replaced, and removed phrases), and sends the same calls to
both libraries. It prints each kind of call with the number of the lists that are different. It removes the copy.
It works on Windows only. Build both libraries with the features `backup` and `continuous`. The script reads the version of each
library. A library without `lime_core_version` has the structures of version 0.7.0. The commits from 18c0ba9 to 021b699 have
newer structures and no version, so do not use them here. If both libraries have version 0.8.0 or later, the script also
compares the code of each result, and the lists of `cj` with longer and shorter codes. If both have lime_ld_before, it also compares
the lists after a text in the application.

If the model file has no table `phonetic`, the copy gets the one of PHONETIC.db. With the table of DIME, 連打 then uses the shares of
the readings. Some texts have 一 or 不 with the spoken tone.

Use:
  python -I scripts/compare_searches.py OLD.dll NEW.dll MODEL.db PHONETIC.db CJ.db [NUMBER] [SEED]

PHONETIC.db and CJ.db are files of LIME with the tables `phonetic` and `cj`. NUMBER is the number of texts, 150 if it is not given.
"""
import ctypes as c
import random
import shutil
import sqlite3
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.dont_write_bytecode = True
from compare_selection import spoken


class Text(c.Structure):
    # The text has no zero at its end, so `c_char_p` is not correct here.
    _fields_ = [('data', c.c_void_p), ('length', c.c_size_t)]

    @classmethod
    def of(cls, text):
        data = text.encode()
        one = cls(c.cast(data, c.c_void_p), len(data))
        one.bytes = data
        return one

    def read(self):
        return c.string_at(self.data, self.length).decode() if self.length else ''


class Row(c.Structure):
    _fields_ = [('asked', c.c_size_t), ('code', Text), ('word', Text), ('used', c.c_int32)]


class Found7(c.Structure):
    """A result up to version 0.7.0"""
    _fields_ = [('text', Text), ('cuts', c.POINTER(c.c_int32)), ('cut_count', c.c_size_t), ('keys', c.c_int32),
                ('source', c.c_uint32), ('flags', c.c_uint32)]


class Found(c.Structure):
    _fields_ = [*Found7._fields_, ('code', Text)]


class Word(c.Structure):
    _fields_ = [('text', Text), ('before', c.c_int32), ('kind', c.c_int32)]


READ = c.CFUNCTYPE(c.c_int32, c.c_void_p, c.c_int32, c.POINTER(Text), c.c_size_t, c.c_void_p)
VISIT = c.CFUNCTYPE(None, c.c_void_p, c.c_void_p, c.c_size_t)
WORDS = c.CFUNCTYPE(None, c.c_void_p, c.POINTER(Word), c.c_size_t)


class Options(c.Structure):
    _fields_ = [('database', Text), ('phonetic', c.c_int32), ('keyboard', c.c_int32), ('build', c.c_int32),
                ('longest_code', c.c_int32), ('longest_code3r', c.c_int32), ('read', READ), ('context', c.c_void_p),
                ('quick', c.c_int32), ('near_codes', c.c_int32)]


class Table(c.Structure):
    """The options of lime_ld_open_table. The other scripts use it."""
    _fields_ = [('database', Text), ('table', Text), ('keyboard', c.c_int32), ('build', c.c_int32), ('quick', c.c_int32),
                ('sort', c.c_int32), ('near_codes', c.c_int32)]


def version_of(library):
    """The number of lime_version.h, or 700 for a library without the function"""
    function = getattr(library, 'lime_core_version', None)
    return function() if function else 700


class Library:
    def __init__(self, path, model, table):
        self.library = c.CDLL(str(Path(path).resolve()))
        self.library.lime_ld_rows.argtypes = [c.c_void_p, c.POINTER(Row), c.c_size_t]
        self.library.lime_ld_open.argtypes = [c.POINTER(Options), c.POINTER(c.c_void_p)]
        self.library.lime_ld_search.argtypes = [c.c_void_p, Text, VISIT, c.c_void_p]
        self.library.lime_ld_end_input.argtypes = [c.c_void_p]
        self.library.lime_ld_quick.argtypes = [c.c_void_p, c.POINTER(c.c_int32)]
        self.library.lime_ld_close.argtypes = [c.c_void_p, c.c_void_p]
        self.library.lime_next_open.argtypes = [Text, c.POINTER(c.c_void_p)]
        self.library.lime_next_words.argtypes = [c.c_void_p, Text, c.c_int32, c.c_void_p, c.c_size_t, c.c_int32, WORDS, c.c_void_p]
        self.library.lime_next_close.argtypes = [c.c_void_p]
        self.version = version_of(self.library)
        self.before = getattr(self.library, 'lime_ld_before', None)
        if self.before:
            self.before.argtypes = [c.c_void_p, Text, c.c_void_p]
        self.codes = False  # Also compare the code of each result.
        self.model, self.table, self.sessions, self.calls = str(model), table, {}, []
        self.next = c.c_void_p()
        self.check(self.library.lime_next_open(Text.of(self.model), c.byref(self.next)))

    @staticmethod
    def check(result):
        if result:
            raise SystemExit(f'lime-core gives the error {result}.')

    def session(self, name, quick, near):
        if (name, quick, near) in self.sessions:
            return self.sessions[name, quick, near]
        rows, longest = self.table[name]

        def read(_, column, codes, count, answer):
            for asked in range(count):
                keys = codes[asked].read()
                found = rows[column].get(keys, ())
                if column == 2:
                    shorter = [row for size in range(min(len(keys) - 1, 5), 0, -1) for row in rows[0].get(keys[:size], ())]
                    found = [*found, *shorter][:210]
                for code, word in found:
                    texts = Text.of(code), Text.of(word)
                    row = Row(asked, *texts, 0)
                    self.check(self.library.lime_ld_rows(answer, c.byref(row), 1))
            return 0

        call, session = READ(read), c.c_void_p()
        path = Text.of(self.model)
        options = Options(path, int(name == 'phonetic'), 0, 1, *longest, call, None, quick, near)
        self.check(self.library.lime_ld_open(c.byref(options), c.byref(session)))
        if quick:
            state = c.c_int32()
            self.check(self.library.lime_ld_quick(session, c.byref(state)))
            assert state.value == 1, 'The model has no index for 快拼.'
        self.calls.append(call)
        self.sessions[name, quick, near] = session
        return session

    def search(self, name, quick, keys, near=0, before=''):
        """The lists after each key. `before` is the text in the application."""
        session, lists = self.session(name, quick, near), []

        def visit(_, found, count):
            found = c.cast(found, c.POINTER(Found if self.version >= 800 else Found7))
            lists.append([(r.text.read(), r.keys, r.cuts[:r.cut_count], r.source, r.flags, r.code.read() if self.codes else '')
                          for r in found[:count]])

        if before:
            self.check(self.before(session, Text.of(before), None))
        for end in range(1, len(keys) + 1):
            self.check(self.library.lime_ld_search(session, Text.of(keys[:end]), VISIT(visit), None))
        self.check(self.library.lime_ld_end_input(session))
        return lists

    def words(self, text, last):
        lists = []
        visit = WORDS(lambda _, words, count: lists.append([(w.text.read(), w.before, w.kind) for w in words[:count]]))
        self.check(self.library.lime_next_words(self.next, Text.of(text), last, None, 0, 50, visit, None))
        return lists

    def close(self):
        for session in self.sessions.values():
            self.library.lime_ld_close(session, None)
        self.library.lime_next_close(self.next)


def rows_of(path, name):
    """The rows by code, by code without a tone, and by the start of a longer code. And the longest codes of one character"""
    database = sqlite3.connect(path)
    columns = [{}, {}, {}]
    longest = [1, 1]
    rows = database.execute(f"SELECT coalesce(code,''),coalesce(code3r,''),word FROM {name} WHERE word<>'' "
                            'ORDER BY score DESC,basescore DESC,_id')
    for code, bare, word in rows:
        for column, key in enumerate((code, bare)):
            columns[column].setdefault(key, []).append((code, word))
            if len(word) == 1:
                longest[column] = max(longest[column], len(key))
        for size in range(1, len(code)):
            columns[2].setdefault(code[:size], []).append((code, word))
    database.close()
    return columns, longest


def add_phonetic(path, source):
    """Give the copy the table phonetic, in the order of the source."""
    database = sqlite3.connect(path)
    if not database.execute("SELECT 1 FROM sqlite_master WHERE name='phonetic'").fetchone():
        rows = sqlite3.connect(source).execute('SELECT _id,code,code3r,word,score,basescore FROM phonetic ORDER BY _id').fetchall()
        database.execute('CREATE TABLE phonetic(_id INTEGER PRIMARY KEY,code TEXT,code3r TEXT,word TEXT,score INTEGER,basescore INTEGER)')
        database.executemany('INSERT INTO phonetic VALUES(?,?,?,?,?,?)', rows)
        database.commit()
    database.close()


def personal(path, chance):
    """Add the data of a user. The words come from the model, and some phrases are new."""
    database = sqlite3.connect(path)
    words = [w for w, in database.execute("SELECT word FROM ngram WHERE context='' AND length(word)>1 ORDER BY basescore DESC,word LIMIT 20000")]
    own = {(context, word) for context, word in database.execute('SELECT context,word FROM ngram')}
    for word in chance.sample(words, 3000):
        database.execute("UPDATE ngram SET userscore=? WHERE context='' AND word=?", (chance.randint(1, 6), word))
    phrases = chance.sample(words, 1200) + [chance.choice(words)[:1] + chance.choice(words)[-1:] for _ in range(800)]
    for number, word in enumerate(phrases):
        mark = (-1, -1, -2, -3, 4)[number % 5]
        for context in (f'@#t/{number}', '') if number % 3 == 0 and mark in (-1, -3) else (f'@#t/{number}',):
            if (context, word) not in own:
                database.execute('INSERT OR IGNORE INTO ngram(context,word,userscore,customorder) VALUES(?,?,?,?)',
                                 (context, word, chance.randint(0, 2), mark))
    for _ in range(3000):
        one, two = chance.choice(words[:4000]), chance.choice(words[:4000])
        database.execute('INSERT INTO ngram(context,word,userscore) VALUES(?,?,?) ON CONFLICT DO UPDATE SET userscore=excluded.userscore',
                         (one, two, chance.randint(1, 4)))
    database.commit()
    database.close()
    return words, phrases


def main():
    old, new, model, phonetic, cj = sys.argv[1:6]
    number, seed = int(sys.argv[6]) if len(sys.argv) > 6 else 150, int(sys.argv[7]) if len(sys.argv) > 7 else 1
    chance = random.Random(seed)
    folder = Path(tempfile.mkdtemp(prefix='lime-compare-'))
    try:
        copy = folder / 'lime.db'
        shutil.copyfile(model, copy)
        add_phonetic(copy, phonetic)
        words, phrases = personal(copy, chance)
        changing = [word for word in words if word[0] in '一不']
        table = {'phonetic': rows_of(phonetic, 'phonetic'), 'cj': rows_of(cj, 'cj')}
        codes = {name: {} for name in table}
        for name, (columns, _) in table.items():
            for found in columns[0].values():
                for code, word in found:
                    if len(word) == 1:
                        codes[name].setdefault(word, code)
        both = [Library(path, copy, table) for path in (old, new)]
        same_form = all(one.version >= 800 for one in both)
        after_text = all(one.before for one in both)
        for one in both:
            one.codes = same_form
        print('Versions:', *(one.version for one in both))
        results = {}

        def compare(kind, call, text):
            lists = [call(one) for one in both]
            count = results.setdefault(kind, [0, 0, 0])
            count[0] += len(lists[0])
            count[1] += sum(map(len, lists[0]))
            different = [i for i, pair in enumerate(zip(*lists)) if pair[0] != pair[1]]
            count[2] += len(different)
            if different and count[2] < 4:
                print('Different:', kind, text, different[0], [one[different[0]][:6] for one in lists])

        for i in range(number):
            text = chance.choice(phrases if i % 3 == 0 else words) + chance.choice(phrases if i % 4 == 0 else words)
            for name in table:
                if all(one in codes[name] for one in text):
                    parts = [codes[name][one] for one in text]
                    keys = ''.join(parts)
                    if name == 'phonetic':
                        bare = [''.join(key for key in part if key not in '3467 ') for part in parts]
                        keys = ''.join(part if part[-1] in '3467' else part + ' ' for part in parts) if i % 2 else ''.join(bare)
                        short = ''.join(part[:1] for part in bare)[:8]
                        compare('快拼', lambda one: one.search(name, 1, short), short)
                    compare(name, lambda one: one.search(name, 0, keys), keys)
                    if after_text:
                        before = chance.choice(words) if i % 2 else chance.choice(words)[:1]
                        compare(f'{name} after a text', lambda one: one.search(name, 0, keys, before=before), f'{before} {keys}')
                    if name != 'phonetic' and same_form:
                        compare(f'{name} with other codes', lambda one: one.search(name, 0, keys, 1), keys)
            text = chance.choice(words) + chance.choice(changing) + chance.choice(words)[:1]
            if all(one in codes['phonetic'] for one in text):
                keys = ''.join(part if part[-1] in '3467' else part + ' ' for part in spoken(text, [codes['phonetic'][one] for one in text]))
                before = chance.choice(words) if after_text and i % 3 == 0 else ''
                compare('phonetic with spoken tones', lambda one: one.search('phonetic', 0, keys, before=before), f'{before} {keys}')
            last = chance.randint(1, 2)
            compare('next words', lambda one: one.words(text, last), text)
        for kind, (lists, rows, different) in results.items():
            print(f'{kind}: {lists} lists with {rows} results, {different} different lists')
        for one in both:
            one.close()
    finally:
        shutil.rmtree(folder)


if __name__ == '__main__':
    sys.stdout.reconfigure(encoding='utf-8')
    main()
