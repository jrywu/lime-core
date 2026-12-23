# Purpose: make the download files (.limedb) of LIME from the tables cj, cj5, phonetic, and phoneticcomplete.
#   pack_related_table.py makes the file of the table related.
#   A .limedb file is a ZIP file with one SQLite file. Released LIME can import it on Android and iOS.
#   Each word that LIME already has keeps its present basescore. The script reads the present values from the LIME files.
# Use: python scripts/pack_lime_tables.py <output folder> --present <LIME file>... --dictionary <ZIP file>...
#     --model <model lime.db> --model-license <license file of the model> [<file with the authors>]
#   A LIME file is a table package (.zip, .limedb) or a SQLite file. Give all present packages.
#   cj and cj5 keep each code and each first candidate of the present packages. files.tsv has the two counts of this check.
#   --dictionary is the two dictionaries that read_moe_dictionaries.py describes. They find the wrong present codes of phrases.
#   The files keep these codes too, after all other candidates.
#   The phrases of phoneticcomplete without -frequency have the order of data/phrase_counts.tsv and the counts of McBopomofo.
#   --model is the language model of DIME. It has a small share in this order.
#   data/phrase_corrections.tsv corrects this order for single phrases. It does not change the model.
#   NOTICE-phoneticcomplete-mcb.txt belongs to these files. NOTICE.txt belongs to all other files.
#   Copy files.tsv to scripts/lime_package_files.tsv after a change of the files. Do not commit the other files or the present values.
# data/README.md explains the files, the sets, and the values.
import argparse
import hashlib
import io
import math
import re
import sqlite3
import sys
import tempfile
import zipfile
from concurrent.futures import ProcessPoolExecutor
from contextlib import closing
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import build_cangjie_tables as cangjie
import build_phonetic_tables as phonetic
import read_moe_dictionaries as dictionaries

# The present values of LIME are lower than the counts of McBopomofo. This is the median of value / count.
LIME_SCALE = 0.467
# Increase these numbers after a change of the rows in the packages.
CANGJIE_RULES = 4
# cj with the set hkscs has its own number, because only this file has the clean symbols of the damaged rows.
HKSCS_RULES = 5
PHONETIC_RULES = {'phonetic': 2, 'phoneticcomplete': 6}
# The files with phrase values have their own number, because the order of the phrases does not change them.
FREQUENCY_RULES = 3
HIGHEST = 1_000_000
# The share of the language model in the order of the phrases, next to our three kinds of text with the share 1/3 each.
MODEL_SHARE = 0.1
# The model has no row for a rare character. This is the score of the engine for it.
UNKNOWN = -10.0
# The date in the ZIP files and in the table im. It is fixed, so the same input gives the same files.
DATE = (2026, 12, 23, 0, 0, 0)
FILES = {
    'cj': [('cj3plus', 'small'), ('cj3plus-full', 'full'), ('cj3plus-big5', 'big5'), ('cj3plus-hkscs', 'hkscs')],
    'cj5': [('cj5plus', 'small'), ('cj5plus-full', 'full'), ('cj5plus-big5', 'big5'), ('cj5plus-hkscs', 'hkscs')],
    'phonetic': [('phonetic-ov', 'small'), ('phonetic-ov-full', 'full'), ('phonetic-ov-big5', 'big5')],
    'phoneticcomplete': [('phoneticcomplete-mcb', 'small'), ('phoneticcomplete-mcb-full', 'full'),
                         ('phoneticcomplete-mcb-big5', 'big5')],
}
NAMES = {'cj': '倉頡輸入法', 'cj5': '倉頡五代輸入法', 'phonetic': '注音輸入法'}
# These lines come before data/NOTICE.txt in the folder of the files.
PACKAGE_NOTICE = '''THE DOWNLOAD FILES OF LIME

The present LIME packages supply these parts of the files:
- the frequency value (basescore) of each word that LIME already has
- the order of the candidates that these packages contain
- codes of the tables 倉頡 and 注音 that the projects below do not have,
  including 倉頡 codes that start with x
- some phrases of the table 注音, with their codes
The counts of McBopomofo give the value and the order of the other words.
No document states the origin of these LIME data. The probable origin of the
present 倉頡 tables is CNS11643.
'''
# These statements of data/NOTICE.txt are true for the common tables, but not for the packages.
COMMON_TABLES_ONLY = ('''- The candidates have a new order. It comes from the counts of McBopomofo.
''', '''- Codes for symbols and repeated codes that start with x are not included.
''')
# The notice of the files with the new order of the phrases has these statements in place of those above.
MODEL_TITLE = 'DIME 智慧選字詞庫, and our phrase counts (order of the phrases of 注音)'
MODEL_STATEMENTS = (
    ('- the order of the candidates that these packages contain\n', '- the order of the characters that these packages contain\n'),
    ('The counts of McBopomofo give the value and the order of the other words.\n', '''The counts of McBopomofo give the value and the order of the other characters.
The order of the phrases comes from two sources with the same share:
- our own counts of the phrases in public texts, with a small share of the
  language model of DIME. Section 4 has the sources and the licenses. The texts
  are news and answers of government agencies, MozTW, and Tatoeba. The word
  list of 國家教育研究院 split them.
- the counts of McBopomofo. Section 3 has the license.
A short list by hand changes the places of some phrases in this order.
The phrases of the present packages come first. The files do not contain the
counts or the scores. Phrases with the same value have the order of the present
packages. If they are new, the counts of McBopomofo give their order.
'''),
    ('3. McBopomofo (counts for the order of the candidates)', '3. McBopomofo (phrases, readings, and counts for the order of characters and\nphrases)'),
)
# The present package of a character set. The other sets use the package with the name of the table.
PRESENT_PACKAGES = {('cj', 'big5'): 'cjbig5', ('cj', 'hkscs'): 'cjhk', ('phonetic', 'big5'): 'phoneticbig5',
                    ('phoneticcomplete', 'big5'): 'phoneticcompletebig5'}
# These new readings are clearly right, so they keep their value: code, character. The other new readings get the value 0.
RIGHT_READINGS = {('dj;', '框')}
# These files are new choices, so they contain only the characters of their set. The other files replace a present
# package and keep all its pairs, also for characters outside the set.
STRICT_FILES = {('cj5', 'big5'), ('cj5', 'hkscs')}
# A present row is damaged if one of these private-use marks follows its character. They are tags of an old Apple encoding.
# The packages contain the clean symbol.
DAMAGED = re.compile('(.+)[\uf87a-\uf87f]')
CANGJIE_KEYBOARD, PHONETIC_KEYBOARD = ('倉頡輸入法鍵盤', 'cj'), ('注音輸入法鍵盤', 'phonetic')
# LIME uses these keys and labels for the standard 注音 keyboard. They are the settings of the present LIME package.
SHIFTED = '\'[]\\=<>?:"{}|~!@#$%^&*()_+'
PHONETIC_KEYS = ',-./0123456789;abcdefghijklmnopqrstuvwxyz'
PHONETIC_LABELS = 'ㄝㄦㄡㄥㄢㄅㄉˇˋㄓˊ˙ㄚㄞㄤㄇㄖㄏㄎㄍㄑㄕㄘㄛㄨㄜㄠㄩㄙㄟㄣㄆㄐㄋㄔㄧㄒㄊㄌㄗㄈ'
SHIFTED_LABELS = '、「」＼＝，。？：；『』│～！＠＃＄％︿＆＊（）－＋'
RELATED_COLUMNS = ('pword', 'cword', 'score', 'basescore')
IM_COLUMNS = ('code', 'title', 'desc', 'keyboard', 'disable', 'selkey', 'endkey', 'spacestyle')


def read_present(paths):
    """The present basescore of each word, and the rows (code, word) of each package in the present order.

    A word with more than one value stops the script."""
    values, packages = {}, {}
    with tempfile.TemporaryDirectory() as folder:
        for i, path in enumerate(paths):
            database = Path(path)
            if zipfile.is_zipfile(path):
                with zipfile.ZipFile(path) as archive:
                    name, = archive.namelist()
                    database = Path(folder, f'{i}.db')
                    database.write_bytes(archive.read(name))
            with closing(sqlite3.connect(f'{database.resolve().as_uri()}?mode=ro&immutable=1', uri=True)) as db:
                tables = [name for name, in db.execute("SELECT name FROM sqlite_master WHERE type='table'")
                          if name in ('custom', 'cj', 'cj5', 'phonetic')]
                found = False
                for table in tables:
                    rows = db.execute(f'SELECT code,word,basescore FROM {table} WHERE code IS NOT NULL AND word IS NOT NULL ORDER BY rowid')
                    for code, word, value in rows:
                        found = True
                        value = int(value or 0)
                        if code and word:
                            packages.setdefault(Path(path).name.split('.')[0], {})[code, DAMAGED.sub(r'\1', word)] = None
                        if values.setdefault(word, value) != value:
                            raise ValueError(f'{path}: {word!r} has the values {values[word]} and {value}')
            if not found:
                raise ValueError(f'{path} has no rows of cj, cj5, or phonetic')
    return values, {name: list(pairs) for name, pairs in packages.items()}


def value_function(present, phrase_values):
    """basescore for LIME: the present value, or a count on the present scale for a new word."""
    count = cangjie.counts()

    def value(word):
        if len(word) > 1 and not phrase_values:
            return present.get(word, 0)
        if present.get(word) or len(word) == 1 and word in present:
            return present[word]
        amount = count.get(word, 0)
        return min(HIGHEST, max(2, round(amount * LIME_SCALE))) if amount else cangjie.basescore(word, 0)
    return value


def punctuation(value):
    """The rows for the punctuation keys of cj. The first mark of each key is the most common one."""
    lines = (cangjie.DATA / 'cj_punctuation.tsv').read_text('utf-8-sig').splitlines()[1:]
    return [(code, None, word, None, 0, value(word)) for code, word, _ in (line.split('\t') for line in lines)]


def keep_present_codes(rows, pairs, value):
    """Add the present pairs of code and word. The first present word of each code stays the first one.

    A new word gets at most the value of the first present word. Rows with one code exchange their places only with each other."""
    places = {pair: i for i, pair in enumerate(pairs)}
    known = {(row[0], row[2]) for row in rows}
    rows = rows + [(code, None, word, None, 0, value(word)) for code, word in pairs if (code, word) not in known]
    highest = {}
    for code, word in pairs:
        highest[code] = max(highest.get(code, 0), value(word))
    rows = [row if (row[0], row[2]) in places or row[0] not in highest else (*row[:5], min(row[5], highest[row[0]])) for row in rows]
    groups = {}
    for i, row in enumerate(rows):
        if row[0] in highest:
            groups.setdefault(row[0], []).append(i)
    result = list(rows)
    for group in groups.values():
        order = sorted(group, key=lambda i: (-rows[i][5], places.get((rows[i][0], rows[i][2]), len(places)), i))
        for place, i in zip(group, order):
            result[place] = rows[i]
    return result


def wrong_pairs(pairs, found):
    """The present pairs of 注音 with a wrong code of a phrase. found: the contents of the dictionaries.

    Many present phrases have a code for each combination of the readings of their characters. A phrase without a reading
    in McBopomofo has no wrong code."""
    readings, right = phonetic.phrase_readings(), {}
    for _, word in pairs:
        if len(word) > 1 and word in readings and word not in right:
            right[word] = dictionaries.right_codes(word, readings[word], found)
    return {(code, word) for code, word in pairs if word in right and code not in right[word]}


def read_model(path):
    """The word scores and the pair scores of the language model, and its SHA-256 value. The model does not change."""
    with closing(sqlite3.connect(f'{path.resolve().as_uri()}?mode=ro&immutable=1', uri=True)) as db:
        scores = dict(db.execute("SELECT word,basescore FROM ngram WHERE context='' AND basescore IS NOT NULL"))
        pairs = {(context, word): score for context, word, score in db.execute(
            "SELECT context,word,basescore FROM ngram WHERE context<>'' AND context NOT LIKE '@%' AND basescore IS NOT NULL")}
    if not scores:
        raise ValueError(f'{path} has no words')
    return scores, pairs, hashlib.sha256(path.read_bytes()).hexdigest()


def path_scores(phrases, scores, pairs):
    """The score of the best path to each phrase: the phrase as one word, or its parts with the pair scores.

    The rules are those of src/selection.rs. The context "~" and a character is a pair of characters."""
    used = {}
    for (context, _), score in pairs.items():
        if not context.startswith('~'):
            used[context] = used.get(context, 0) + 10 ** score
    rest = {word: math.log10(max(1 - amount, 0.001)) for word, amount in used.items()}
    result = {}
    for phrase in phrases:
        paths = [[] for _ in range(len(phrase) + 1)]
        for end in range(1, len(phrase) + 1):
            for start in range(end):
                word = phrase[start:end]
                score = scores.get(word, UNKNOWN if len(word) == 1 else None)
                if score is None or start and not paths[start]:
                    continue
                if start:
                    before = paths[start]
                    links = [total + pairs[context, word] for total, last in before
                             for context in ((last, '~' + last) if len(last) == 1 else (last,)) if (context, word) in pairs]
                    score = max([score + max(total + rest.get(last, 0) for total, last in before), *links])
                paths[end].append((score, word))
        result[phrase] = max(score for score, _ in paths[-1])
    return result


def read_phrase_counts(path):
    """The number of words in each kind of text, and {phrase: counts in each kind of text}."""
    lines = [line for line in path.read_text('utf-8-sig').splitlines() if not line.startswith('#')]
    counts = {word: tuple(map(int, amounts)) for word, *amounts in (line.split('\t') for line in lines[1:])}
    return counts.pop('words'), counts


def phrase_values(phrases, scores, pairs, words, counts):
    """The value of each phrase for the order: one half from our texts and the model, one half from the counts of McBopomofo.

    Each kind of text has the same share, so the many news texts do not decide the order alone."""
    common = cangjie.counts()
    total, paths, none = sum(common.values()), path_scores(phrases, scores, pairs), (0,) * len(words)
    return {phrase: (sum(amount / number for amount, number in zip(counts.get(phrase, none), words)) / len(words)
                     + MODEL_SHARE * 10 ** paths[phrase] + common.get(phrase, 0) / total) / 2 for phrase in phrases}


def common_first(values):
    """The sort key of a phrase: the highest value first. A phrase without a value comes last."""
    return lambda word: -values.get(word, float('-inf'))


def read_corrections(path):
    """The corrections of the order by hand: {phrase: ('before' or 'after', other phrase)}. An empty line or a line with # is a comment."""
    corrections = {}
    for number, line in enumerate(path.read_text('utf-8-sig').splitlines(), 1):
        if not line.strip() or line.startswith('#'):
            continue
        match = re.fullmatch(r'(\S{2,})\t(before|after) (\S{2,})', line)
        if not match or match[1] == match[3] or match[1] in corrections:
            raise ValueError(f'{path.name}, line {number}: wrong or repeated correction: {line}')
        corrections[match[1]] = match[2], match[3]
    return corrections


def corrected(key, corrections):
    """The sort key with the corrections: a phrase gets the place directly before or after the other phrase.

    The other phrase counts with its place before all corrections. Several phrases at the same place have the order of the file."""
    if not corrections:
        return key
    places = {word: (key(other), -1 if side == 'before' else 1, number)
              for number, (word, (side, other)) in enumerate(corrections.items())}
    return lambda word: places.get(word) or (key(word), 0, 0)


def sort_phrases(rows, key):
    """Sort the phrases. The characters keep their places. Phrases with the same key keep their order."""
    phrases = iter(sorted((row for row in rows if len(row[2]) > 1), key=lambda row: key(row[2])))
    return [next(phrases) if len(row[2]) > 1 else row for row in rows]


def keep_present_readings(rows, pairs, value, wrong=frozenset(), key=None):
    """Add the present pairs of 注音. They come first. Then come the new rows, then the wrong pairs.

    The characters have the present order. key sorts the present phrases and the new phrases, each group for itself.
    A new reading of a character gets the value 0, so it comes after the present readings of the same code.
    A wrong pair always has the value 0, so it comes after all other candidates of the same code."""
    places = dict.fromkeys(pairs)
    present = [(code, phonetic.TONES.sub('', code), word, None, 0, value(word)) for code, word in places if (code, word) not in wrong]
    new = [row if len(row[2]) > 1 or (row[0], row[2]) in RIGHT_READINGS else (*row[:5], 0) for row in rows if (row[0], row[2]) not in places]
    last = [(code, code, word, None, 0, 0) for code, word in places if (code, word) in wrong]
    if key:
        present, new = sort_phrases(present, key), sort_phrases(new, key)
    return present + new + last


def first_words(rows):
    """The first candidate of each code: the highest value, then the first row."""
    first = {}
    for code, word, value in rows:
        if code not in first or value > first[code][1]:
            first[code] = word, value
    return {code: word for code, (word, _) in first.items()}


def check_present(rows, pairs, value):
    """The present pairs that are missing, and the codes with another first candidate."""
    before = first_words([(code, word, value(word)) for code, word in pairs])
    after = first_words([(row[0], row[2], row[5]) for row in rows])
    missing = sorted(set(pairs) - {(row[0], row[2]) for row in rows})
    return missing, sorted((code, word, after.get(code)) for code, word in before.items() if after.get(code) != word)


def check_readings(rows, pairs, value, phrase_values, wrong=frozenset(), key=None):
    """The same check for 注音, also for the search without tones. A clearly right new reading can be the first candidate.

    A wrong pair must be in the file, but another word can replace it as the first candidate.
    With phrase values, the order of the phrases is new, so the check of the first candidates contains only characters.
    key: the sort key of the phrases. A phrase can replace only a phrase that does not come before it in this order."""
    missing, _ = check_present(rows, pairs, value)
    pairs = [pair for pair in pairs if pair not in wrong]
    if phrase_values:
        rows, pairs = [row for row in rows if len(row[2]) == 1], [pair for pair in pairs if len(pair[1]) == 1]
    _, changed = check_present(rows, pairs, value)
    plain = [(row[1], *row[1:]) for row in rows]
    _, more = check_present(plain, [(phonetic.TONES.sub('', code), word) for code, word in pairs], value)
    def right(code, old, new):
        return (code, new) in RIGHT_READINGS or bool(key) and min(len(old), len(new or '')) > 1 and key(new) <= key(old)
    return missing, sorted({line for line in changed + more if not right(*line)})


def present_pairs(table, characters, packages):
    """The present pairs that the file keeps."""
    pairs = packages[PRESENT_PACKAGES.get((table, characters), table)]
    if table == 'phonetic':
        return [pair for pair in pairs if len(pair[1]) == 1]
    if (table, characters) not in STRICT_FILES:
        return pairs
    return [pair for pair in pairs if all(map(cangjie.SETS[characters], pair[1]))]


def table_rows(table, characters, present, packages, phrase_values=False, wrong=frozenset(), key=None):
    """packages: the present pairs of each package, in the present order. The file keeps these codes.

    wrong: the present pairs of phrases with a wrong code. key: the sort key of the phrases."""
    value = value_function(present, phrase_values)
    if table in cangjie.TABLES:
        rows, _ = cangjie.build(table, characters, value, symbols=True)
        rows = punctuation(value) + rows if table == 'cj' else rows
        return keep_present_codes(rows, present_pairs(table, characters, packages), value)
    # A phrase that LIME already has does not need the minimum count.
    rows = phonetic.build(table, cangjie.SETS[characters], value, present)
    return keep_present_readings(rows, present_pairs(table, characters, packages), value, wrong, key)


def im_rows(table, characters, amount, phrase_values=False, model=''):
    """The rows of the table im: title, desc, keyboard. model: the SHA-256 value of the model that has a share in the order."""
    code = 'phonetic' if table == 'phoneticcomplete' else table
    if table in cangjie.TABLES:
        rules = HKSCS_RULES if (table, characters) == ('cj', 'hkscs') else CANGJIE_RULES
        version, source = cangjie.metadata(table, amount, characters, rules)[0][2], cangjie.TABLES[table]['source']
        version += '-lime'
        rows = []
        keyboard = CANGJIE_KEYBOARD
    else:
        version, source = f'{phonetic.version(table, FREQUENCY_RULES if phrase_values else PHONETIC_RULES[table])}-{characters}{"-frequency" if phrase_values else ""}{"-model-" + model[:8] if model else ""}-lime', phonetic.SOURCE
        rows = [('selkey', '123456789', None), ('endkey', '3467' + SHIFTED, None), ('imkeys', PHONETIC_KEYS + SHIFTED, None),
                ('imkeynames', '|'.join(PHONETIC_LABELS + SHIFTED_LABELS), None)]
        keyboard = PHONETIC_KEYBOARD
    date = '-'.join(f'{part:02}' for part in DATE[:3])
    rows = [('source', source, None), ('version', version, None), ('name', NAMES[code], None), ('amount', str(amount), None),
            ('import', date, None), *rows, ('keyboard', *keyboard)]
    return [(code, *row, None, None, None, None) for row in rows]


def database(path, table, rows, im):
    """Write one SQLite file. Released Android copies the rows by position, so the order of the columns is fixed."""
    db = sqlite3.connect(path)
    db.execute('PRAGMA journal_mode=DELETE')
    db.execute('PRAGMA user_version=105')
    db.execute('CREATE TABLE im (_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, title text, desc text, keyboard text, '
               'disable boolean, selkey text, endkey text, spacestyle text)')
    db.executemany(f'INSERT INTO im({",".join(IM_COLUMNS)}) VALUES(?,?,?,?,?,?,?,?)', im)
    if table == 'related':
        db.execute('CREATE TABLE related (_id integer primary key autoincrement, pword, cword, '
                   'score integer default 0 not null, basescore integer default 0)')
        db.executemany(f'INSERT INTO related({",".join(RELATED_COLUMNS)}) VALUES(?,?,?,?)', rows)
        db.execute('CREATE INDEX related_idx_pword ON related (pword)')
    else:
        db.execute(f'CREATE TABLE {table} (_id INTEGER primary key autoincrement, code text, code3r text, word text, '
                   "related text, score integer, 'basescore' type integer)")
        db.executemany(f'INSERT INTO {table}({",".join(cangjie.COLUMNS)}) VALUES(?,?,?,?,?,?)', rows)
        db.execute(f'CREATE INDEX {table}_idx_code ON {table} (code)')
        if table == 'phonetic':
            db.execute('CREATE INDEX phonetic_idx_code3r ON phonetic (code3r)')
    db.commit()
    db.execute('VACUUM')
    db.close()


def rows_sha256(table, rows):
    """SHA-256 of the rows as TSV text in the order of _id. It does not depend on the version of SQLite."""
    return hashlib.sha256(cangjie.tsv(RELATED_COLUMNS if table == 'related' else cangjie.COLUMNS, rows)).hexdigest()


def pack(folder, name, table, rows, im):
    """Write <name>.limedb and return its line for the list of files."""
    with tempfile.TemporaryDirectory() as temporary:
        path = Path(temporary, f'{name}.db')
        database(path, table, rows, im)
        content = path.read_bytes()
    target = io.BytesIO()
    with zipfile.ZipFile(target, 'w', zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
        info = zipfile.ZipInfo(f'{name}.db', DATE)
        info.compress_type = zipfile.ZIP_DEFLATED
        info.create_system = 0
        archive.writestr(info, content)
    (folder / f'{name}.limedb').write_bytes(target.getvalue())
    return (f'{name}.limedb', table, len(rows), len({row[2] for row in rows}) if table != 'related' else len({row[0] for row in rows}),
            len(target.getvalue()), len(content), hashlib.sha256(content).hexdigest(), rows_sha256(table, rows))


def table_files(folder, table, present, packages, wrong=frozenset(), values=None, model='', corrections=None):
    """Write the files of one table. Return their lines for the list of files.

    values: the result of phrase_values(). model: the SHA-256 value of the model. corrections: the result of read_corrections()."""
    result = []
    for name, characters in FILES[table]:
        for phrase_values in (False, True) if table == 'phoneticcomplete' else (False,):
            sort = bool(values) and table == 'phoneticcomplete' and not phrase_values
            key = corrected(common_first(values), corrections) if sort else None
            rows = table_rows(table, characters, present, packages, phrase_values, wrong, key)
            if sort and corrections and characters != 'big5':    # Big5 has fewer phrases.
                unknown = {word for word, (_, other) in corrections.items() for word in (word, other)} - {row[2] for row in rows}
                if unknown:
                    raise ValueError(f'phrase_corrections.tsv has phrases that are not in {name}: {sorted(unknown)[:9]}')
            im = im_rows(table, characters, len(rows), phrase_values, model if sort else '')
            line = pack(folder, name + ('-frequency' if phrase_values else ''), im[0][0], rows, im)
            pairs, value = present_pairs(table, characters, packages), value_function(present, False)
            missing, changed = check_present(rows, pairs, value) if table in cangjie.TABLES else check_readings(
                rows, pairs, value, phrase_values, wrong, key)
            if missing or changed:
                raise ValueError(f'{name}: missing {missing[:9]}, another first candidate {changed[:9]}')
            result.append((*line, len(missing), len(changed), sqlite3.sqlite_version))
    return result


def notice():
    """The text of NOTICE.txt for the files."""
    text = (cangjie.DATA / 'NOTICE.txt').read_text('utf-8-sig')
    for statement in COMMON_TABLES_ONLY:
        if text.count(statement) != 1:
            raise ValueError(f'data/NOTICE.txt does not contain once: {statement}')
        text = text.replace(statement, '')
    return PACKAGE_NOTICE + '\n' + text


def model_notice(license_paths):
    """The notice of the files with the new order of the phrases: notice() with other statements, and the license of the model."""
    text = notice()
    for old, new in MODEL_STATEMENTS:
        if text.count(old) != 1:
            raise ValueError(f'the notice does not contain once: {old}')
        text = text.replace(old, new)
    line = '-' * 72
    texts = [path.read_text('utf-8-sig').strip('\n') for path in license_paths]
    return f'{text.rstrip()}\n\n{line}\n4. {MODEL_TITLE}\n\n' + f'\n\n{line}\n'.join(texts) + '\n'


def main():
    parser = argparse.ArgumentParser(description='Make the download files of LIME.')
    parser.add_argument('folder', type=Path)
    parser.add_argument('--present', type=Path, nargs='+', required=True)
    parser.add_argument('--dictionary', type=Path, nargs='+', required=True)
    parser.add_argument('--model', type=Path, required=True)
    parser.add_argument('--model-license', type=Path, nargs='+', required=True)
    args = parser.parse_args()
    args.folder.mkdir(parents=True, exist_ok=True)
    present, packages = read_present(args.present)
    scores, pairs, model = read_model(args.model)
    phrases = {word for word in {*phonetic.phrase_readings(), *(word for name in ('phoneticcomplete', 'phoneticcompletebig5')
                                                                for _, word in packages[name])} if len(word) > 1}
    values = phrase_values(sorted(phrases), scores, pairs, *read_phrase_counts(cangjie.DATA / 'phrase_counts.tsv'))
    corrections = read_corrections(cangjie.DATA / 'phrase_corrections.tsv')
    with ProcessPoolExecutor(len(FILES)) as pool:
        found = list(pool.map(dictionaries.read, args.dictionary))
        wrong = set().union(*(wrong_pairs(packages[name], found) for name in ('phoneticcomplete', 'phoneticcompletebig5')))
        print(f'{len(wrong)} present pairs have a wrong code of a phrase. They come after all other candidates.')
        tasks = [pool.submit(table_files, args.folder, table, present, packages, wrong, values, model, corrections) for table in FILES]
        files = [line for task in tasks for line in task.result()]
    (args.folder / 'NOTICE.txt').write_text(notice(), 'utf-8-sig', newline='\n')
    (args.folder / 'NOTICE-phoneticcomplete-mcb.txt').write_text(model_notice(args.model_license), 'utf-8-sig', newline='\n')
    # Another version of SQLite can write another database file for the same rows.
    columns = ('file', 'table', 'rows', 'words', 'bytes', 'database bytes', 'SHA-256 of the database', 'SHA-256 of the rows', 'missing present codes',
               'changed first candidates', 'SQLite')
    (args.folder / 'files.tsv').write_bytes(b'\xef\xbb\xbf' + cangjie.tsv(columns, files))
    for line in files:
        print(*line)


if __name__ == '__main__':
    main()
