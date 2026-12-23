# Purpose: make the download files (.limedb) of LIME from the tables cj, cj5, phonetic, phoneticcomplete, and related.
#   A .limedb file is a ZIP file with one SQLite file. Released LIME can import it on Android and iOS.
#   Each word that LIME already has keeps its present basescore. The script reads the present values from the LIME files.
# Use: python scripts/pack_lime_tables.py <output folder> --present <LIME file>... [--model <lime.db> --model-license <file>]
#   A LIME file is a table package (.zip, .limedb) or a SQLite file. Give all present packages.
#   cj and cj5 keep each code and each first candidate of the present packages. files.tsv has the two counts of this check.
#   --model also makes related.limedb. These rows have the license of the model, so the license file is necessary.
#   Do not commit the generated files or the present values.
# data/README.md explains the files, the sets, and the values.
import argparse
import hashlib
import io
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
import build_related_table as related

# The present values of LIME are lower than the counts of McBopomofo. This is the median of value / count.
LIME_SCALE = 0.467
# Increase this number after a change of the rows of cj or cj5 in the packages.
CANGJIE_RULES = 4
HIGHEST = 1_000_000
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
# The license of the model needs a statement of the changes.
CHANGES = '''The table related contains word pairs that lime-core made from the language model below.
Changes: the pairs were selected, the probabilities were converted to integers, and the format is another table.
The table has the same license as the model.

------------------------------------------------------------------------
'''
# These lines come before data/NOTICE.txt in the folder of the files.
PACKAGE_NOTICE = '''THE DOWNLOAD FILES OF LIME

The present LIME packages supply the frequency value (basescore) of each word
that LIME already has. The order of the candidates comes mainly from these
values. The counts of McBopomofo give the order of the other words.

The tables 倉頡 also contain all codes of the present LIME tables for their
characters, including codes that start with x. The kept codes that the projects
below do not have come from the present LIME tables. The probable origin of
these tables is CNS11643. No document states this origin.
'''
# The present package of a character set. The other sets use the package with the name of the table.
PRESENT_PACKAGES = {('cj', 'big5'): 'cjbig5', ('cj', 'hkscs'): 'cjhk'}
# These files are new choices, so they contain only the characters of their set. The other files replace a present
# package and keep all its pairs, also for characters outside the set.
STRICT_FILES = {('cj5', 'big5'), ('cj5', 'hkscs')}
# A present row is damaged if one of these private-use marks follows its character. They are tags of an old Apple encoding.
DAMAGED = re.compile('.+[\uf87a-\uf87f]')
CANGJIE_KEYBOARD, PHONETIC_KEYBOARD = ('倉頡輸入法鍵盤', 'cj'), ('注音輸入法鍵盤', 'phonetic')
# LIME uses these keys and labels for the standard 注音 keyboard. They are the settings of the present LIME package.
SHIFTED = '\'[]\\=<>?:"{}|~!@#$%^&*()_+'
PHONETIC_KEYS = ',-./0123456789;abcdefghijklmnopqrstuvwxyz'
PHONETIC_LABELS = 'ㄝㄦㄡㄥㄢㄅㄉˇˋㄓˊ˙ㄚㄞㄤㄇㄖㄏㄎㄍㄑㄕㄘㄛㄨㄜㄠㄩㄙㄟㄣㄆㄐㄋㄔㄧㄒㄊㄌㄗㄈ'
SHIFTED_LABELS = '、「」＼＝，。？：；『』│～！＠＃＄％︿＆＊（）－＋'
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
                        if code and word and not DAMAGED.fullmatch(word):
                            packages.setdefault(Path(path).name.split('.')[0], {})[code, word] = None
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


def present_pairs(table, characters, packages):
    """The present pairs that the file keeps."""
    pairs = packages[PRESENT_PACKAGES.get((table, characters), table)]
    if (table, characters) not in STRICT_FILES:
        return pairs
    return [pair for pair in pairs if all(map(cangjie.SETS[characters], pair[1]))]


def table_rows(table, characters, present, packages, phrase_values=False):
    """packages: the present pairs of each package, in the present order. cj and cj5 keep these codes."""
    value = value_function(present, phrase_values)
    if table in cangjie.TABLES:
        rows, _ = cangjie.build(table, characters, value, symbols=True)
        rows = punctuation(value) + rows if table == 'cj' else rows
        return keep_present_codes(rows, present_pairs(table, characters, packages), value)
    # A phrase that LIME already has stays if McBopomofo has a reading for it.
    return phonetic.build(table, cangjie.SETS[characters], value, present)


def im_rows(table, characters, amount, phrase_values=False):
    """The rows of the table im: title, desc, keyboard."""
    code = 'phonetic' if table == 'phoneticcomplete' else table
    if table in cangjie.TABLES:
        version, source = cangjie.metadata(table, amount, characters, CANGJIE_RULES)[0][2], cangjie.TABLES[table]['source']
        version += '-lime'
        rows = []
        keyboard = CANGJIE_KEYBOARD
    else:
        version, source = f'{phonetic.version(table)}-{characters}{"-frequency" if phrase_values else ""}', phonetic.SOURCE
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
        db.executemany('INSERT INTO related(pword,cword,score,basescore) VALUES(?,?,?,?)', rows)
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
            len(target.getvalue()), len(content), hashlib.sha256(content).hexdigest())


def table_files(folder, table, present, packages):
    """Write the files of one table. Return their lines for the list of files."""
    result = []
    for name, characters in FILES[table]:
        for phrase_values in (False, True) if table == 'phoneticcomplete' else (False,):
            rows = table_rows(table, characters, present, packages, phrase_values)
            im = im_rows(table, characters, len(rows), phrase_values)
            line = pack(folder, name + ('-frequency' if phrase_values else ''), im[0][0], rows, im)
            check = ('', '')
            if table in cangjie.TABLES:
                missing, changed = check_present(rows, present_pairs(table, characters, packages), value_function(present, False))
                if missing or changed:
                    raise ValueError(f'{name}: missing {missing[:9]}, another first candidate {changed[:9]}')
                check = (len(missing), len(changed))
            result.append((*line, *check))
    return result


def notice():
    """The text of NOTICE.txt for the files."""
    return PACKAGE_NOTICE + '\n' + (cangjie.DATA / 'NOTICE.txt').read_text('utf-8-sig')


def main():
    parser = argparse.ArgumentParser(description='Make the download files of LIME.')
    parser.add_argument('folder', type=Path)
    parser.add_argument('--present', type=Path, nargs='+', required=True)
    parser.add_argument('--model', type=Path)
    parser.add_argument('--model-license', type=Path)
    args = parser.parse_args()
    if bool(args.model) != bool(args.model_license):
        parser.error('--model and --model-license belong together')
    args.folder.mkdir(parents=True, exist_ok=True)
    present, packages = read_present(args.present)
    with ProcessPoolExecutor(len(FILES)) as pool:
        tasks = [pool.submit(table_files, args.folder, table, present, packages) for table in FILES]
        files = [line for task in tasks for line in task.result()]
    (args.folder / 'NOTICE.txt').write_text(notice(), 'utf-8-sig', newline='\n')
    if args.model:
        rows, sha256 = related.read_model(args.model)
        files.append(pack(args.folder, 'related', 'related', rows, []) + ('', ''))
        license_text = args.model_license.read_text('utf-8-sig')
        (args.folder / 'related-LICENSE.txt').write_text(CHANGES + license_text, 'utf-8-sig', newline='\n')
        print('model', sha256)
    columns = ('file', 'table', 'rows', 'words', 'bytes', 'database bytes', 'SHA-256 of the database', 'missing present codes',
               'changed first candidates')
    (args.folder / 'files.tsv').write_bytes(cangjie.tsv(columns, files))
    for line in files:
        print(*line)


if __name__ == '__main__':
    main()
