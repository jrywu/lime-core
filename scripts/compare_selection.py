# Purpose: compare 智慧選字 of two builds of lime-core. A change of the common search (docs/DESIGN_ONE_ENGINE.md, section 6) must not change a result, except a
#   difference that is wanted. The script sends the same units to both libraries, one after the other. It compares the
#   selected characters after each unit, and the menus with their scores, rounded to 9 digits. It does this four times: without data of a user,
#   with used phrases and pairs, with added phrases, and with corrected characters. In 注音, each second text has 一 and 不 with
#   their spoken tones.
# Use, on Windows only: python -I scripts/compare_selection.py OLD.dll NEW.dll MODEL.db TABLE.db TABLE [NUMBER] [SEED]
#   MODEL.db has the table ngram. TABLE.db has the input table TABLE, for example phonetic or cj. TABLE can be cj:2 for 二碼: each
#   code has only its first and its last key. NUMBER is the number of texts, 40 if it is not given. Build both libraries
#   without features. The script works with copies in %TEMP% and removes them.
import ctypes as c
import math
import random
import shutil
import sqlite3
import sys
import tempfile
import time
from collections import defaultdict
from pathlib import Path


class Text(c.Structure):
    _fields_ = [('data', c.c_void_p), ('length', c.c_size_t)]


class Unit(c.Structure):
    _fields_ = [('words', c.POINTER(Text)), ('count', c.c_size_t), ('scores', c.POINTER(c.c_double)), ('score_count', c.c_size_t),
                ('key', Text), ('value', Text), ('span', c.c_size_t), ('selected', c.c_uint), ('locked', c.c_int),
                ('punctuation', c.c_int), ('kind', c.c_int)]


class Buffer(c.Structure):
    _fields_ = [('data', c.POINTER(Unit)), ('count', c.c_size_t), ('before', Text), ('cursor', c.c_size_t), ('phonetic', c.c_int)]


class Source(c.Structure):
    _fields_ = [('model', c.c_void_p), ('fixture', c.c_void_p), ('lookup', c.c_void_p), ('scan', c.c_void_p)]


class State(c.Structure):
    _fields_ = [('count', c.c_size_t), ('fixed', c.c_size_t), ('skipped', c.c_size_t)]


APPLY = c.CFUNCTYPE(None, c.c_void_p, c.c_size_t, c.c_uint, c.c_int)
ITEM = c.CFUNCTYPE(c.c_int, c.c_void_p, Text, c.c_size_t, c.POINTER(c.c_uint), c.c_size_t, c.c_double)
KEPT = {}


def view(text):
    """The library does not copy each text, so the script keeps all of them."""
    data = KEPT.setdefault(text, c.create_string_buffer(text.encode('utf-16-le') + b'\0\0'))
    return Text(c.addressof(data), len(text.encode('utf-16-le')) // 2)


class Library:
    def __init__(self, path, model):
        self.dll = dll = c.CDLL(str(Path(path).resolve()))
        dll.lime_model_open.argtypes, dll.lime_model_open.restype = [Text, Text, c.c_int, c.c_int], c.c_void_p
        dll.lime_model_close.argtypes, dll.lime_model_close.restype = [c.c_void_p], None
        dll.lime_model_begin.argtypes = [c.c_void_p]
        dll.lime_model_end.argtypes, dll.lime_model_end.restype = [c.c_void_p], None
        dll.lime_graph_new.restype = c.c_void_p
        dll.lime_graph_free.argtypes, dll.lime_graph_free.restype = [c.c_void_p], None
        dll.lime_session_recalculate.argtypes = [c.c_void_p, Source, Buffer, c.POINTER(State)]
        dll.lime_graph_apply.argtypes = [c.c_void_p, c.c_void_p, APPLY]
        dll.lime_graph_menu.argtypes = [Source, Buffer, c.c_void_p, ITEM]
        self.model = dll.lime_model_open(view(str(model)), view(''), 1, 0)
        assert self.model, f'{path} cannot open the model'
        self.source = Source(self.model, None, None, None)

    def close(self):
        self.dll.lime_model_close(self.model)

    def type(self, units, phonetic, menus):
        """All results after each unit. `menus` has the numbers of units that also need the menu."""
        array, keep, results = (Unit * len(units))(), [], []
        for i, (key, words, scores, kind) in enumerate(units):
            texts, values = (Text * len(words))(*map(view, words)), (c.c_double * len(scores))(*scores)
            keep += [texts, values]
            array[i] = Unit(texts, len(words), values, len(scores), view(key), view(words[0]), 0, 0, 0, 0, kind)
        graph, state = self.dll.lime_graph_new(), State()
        for end in range(1, len(units) + 1):
            found = []

            def apply(_, place, selected, evidence):
                found.append((place, selected, evidence))
                array[place].selected, array[place].value = selected, array[place].words[selected]

            def item(_, text, start, choices, count, score):
                found.append((c.string_at(text.data, text.length * 2), start, tuple(choices[:count]), round(score, 9)))
                return 1

            ok = self.dll.lime_session_recalculate(graph, self.source, Buffer(array, end, view(''), end - 1, phonetic), c.byref(state))
            callback = APPLY(apply)
            self.dll.lime_graph_apply(graph, None, callback)
            results.append((ok, state.count, state.fixed, state.skipped, sorted(found)))
            if end in menus:
                found, callback = [], ITEM(item)
                assert self.dll.lime_model_begin(self.model)
                self.dll.lime_graph_menu(self.source, Buffer(array, end, view(''), end - 1, phonetic), None, callback)
                self.dll.lime_model_end(self.model)
                results.append(found)
        self.dll.lime_graph_free(graph)
        return results

    def time(self, units, phonetic):
        """The time in ms for the calculation after each unit, for measure_search.py"""
        array, keep, times = (Unit * len(units))(), [], []
        for i, (key, words, scores, kind) in enumerate(units):
            texts, values = (Text * len(words))(*map(view, words)), (c.c_double * len(scores))(*scores)
            keep += [texts, values]
            array[i] = Unit(texts, len(words), values, len(scores), view(key), view(words[0]), 0, 0, 0, 0, kind)
        graph, state = self.dll.lime_graph_new(), State()
        for end in range(1, len(units) + 1):
            buffer = Buffer(array, end, view(''), end - 1, phonetic)
            start = time.perf_counter()
            assert self.dll.lime_session_recalculate(graph, self.source, buffer, c.byref(state))
            times.append((time.perf_counter() - start) * 1000)
        self.dll.lime_graph_free(graph)
        return times


def read_table(path, name, two_key):
    """{code: characters in their order}, and {character: its code}"""
    lists, amounts, code_of = defaultdict(list), defaultdict(dict), {}
    db = sqlite3.connect(f'file:{Path(path).as_posix()}?mode=ro', uri=True)
    rows = db.execute(f"SELECT code,word,coalesce(basescore,0) FROM [{name}] WHERE length(word)=1 AND code<>'' ORDER BY basescore DESC,_id")
    for code, word, base in rows:
        code = code[0] + code[-1] if two_key and len(code) > 2 else code
        if word not in lists[code]:
            lists[code].append(word)
            amounts[word][code] = max(base, 0) + 1
            code_of.setdefault(word, code)
    db.close()
    scores = {code: [math.log10(amounts[w][code] / sum(amounts[w].values())) for w in words] for code, words in lists.items()}
    return lists, scores, code_of


def spoken(text, codes):
    """The codes with the spoken tones: 一 is ㄧˊ before the fourth tone and ㄧˋ before the others. 不 is ㄅㄨˊ before the fourth tone."""
    codes = list(codes)
    for i, one in enumerate(text[:-1]):
        falls = codes[i + 1][-1] == '4'
        if one == '一':
            codes[i] = 'u6' if falls else 'u4'
        elif one == '不':
            codes[i] = '1j6' if falls else '1j4'
    return codes


def learned(kind, texts, key, chance):
    """Rows of `ngram` for the words of the texts"""
    words = [word for text in texts for word in text]
    if kind == 'used phrases and pairs':
        rows = [('', word, chance.randint(1, 5), None) for word in chance.sample(words, len(words) // 3)]
        rows += [('@' + ' '.join(map(key, word)), word, chance.randint(1, 3), None) for word in chance.sample(words, len(words) // 4)]
        return rows + [(one[0], two[0], chance.randint(1, 3), None) for text in texts for one, two in zip(text[::2], text[1::2])]
    if kind == 'added phrases':
        return [('@' + ' '.join(map(key, word)), word, 0, -1) for word in chance.sample(words, len(words) // 4)]
    if kind == 'corrected characters':
        return [('@' + key(word[0]), word[0], 1, None) for word in chance.sample(words, len(words) // 4)]
    return []


def main():
    old, new, model, tables, name = sys.argv[1:6]
    number, seed = int(sys.argv[6]) if len(sys.argv) > 6 else 40, int(sys.argv[7]) if len(sys.argv) > 7 else 1
    sys.stdout.reconfigure(encoding='utf-8')
    chance = random.Random(seed)
    name, two_key = name.removesuffix(':2'), name.endswith(':2')
    phonetic = int(name == 'phonetic')
    lists, scores, code_of = read_table(tables, name, two_key)

    def key(character):
        return code_of[character] if phonetic else f'#{name[0]}/{code_of[character]}'

    db = sqlite3.connect(f'file:{Path(model).as_posix()}?mode=ro', uri=True)
    words = [w for w, in db.execute("SELECT word FROM ngram WHERE context='' AND length(word) BETWEEN 2 AND 4 AND basescore IS NOT NULL "
                                    'ORDER BY basescore DESC,word LIMIT 20000') if all(x in code_of for x in w)]
    db.close()
    texts = [[chance.choice(words) for _ in range(chance.randint(4, 8))] for _ in range(number)]
    changing = [word for word in words if word[0] in '一不']
    for text in texts[1::2] if phonetic else []:
        text[chance.randrange(len(text))] = chance.choice(changing)
    with tempfile.TemporaryDirectory(prefix='lime-compare-', ignore_cleanup_errors=True) as folder:
        for place, kind in enumerate(['no data of a user', 'used phrases and pairs', 'added phrases', 'corrected characters']):
            path = Path(folder) / f'{place}.db'
            shutil.copyfile(model, path)
            db = sqlite3.connect(path)
            db.executemany('INSERT INTO ngram(context,word,userscore,customorder) VALUES(?,?,?,?) ON CONFLICT(context,word) DO UPDATE '
                           'SET userscore=excluded.userscore,customorder=excluded.customorder', learned(kind, texts, key, chance))
            db.commit()
            db.close()
            libraries = [Library(library, path) for library in (old, new)]
            results = different = 0
            example = ''
            for place, text in enumerate(map(''.join, texts)):
                typed = [code_of[x] for x in text]
                if phonetic and place % 2:
                    typed = spoken(text, typed)
                units = [(code if phonetic else key(x), lists[code], scores[code] if phonetic else [], 8 if two_key else 0) for x, code in zip(text, typed)]
                menus = set(chance.sample(range(1, len(units) + 1), 3))
                one, two = (library.type(units, phonetic, menus) for library in libraries)
                results += len(one)
                if one != two:
                    different += 1
                    example = example or text
            print(f'{name}{":2" * two_key}, {kind}: {number} texts with {results} results, {different} texts with a difference {example}')
            for library in libraries:
                library.close()


if __name__ == '__main__':
    main()
