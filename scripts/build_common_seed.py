# Purpose: make the common database of DIME and LIME, which the DIME installer supplies as lime.db.
#   The file has the language model of DIME, the English words, and the tables of LIME version 105.
# Use: python scripts/build_common_seed.py <output> --model <file> --keyboards <file> --cangjie <folder>
#      --words <file> --date <YYYY-MM-DD> --ngram-data <number> [--previous <file>] [--related <file>] [--cj5]
#   --model      A database of the model builder with user_version 3 and without learning
#   --keyboards  Database/lime.db of LIME. The script reads the rows of keyboard and compares the columns.
#                It never copies the old related rows.
#   --cangjie    The output folder of scripts/build_cangjie_tables.py (cj.tsv, cj5.tsv, im.tsv)
#   --related    The file related.tsv of scripts/build_related_table.py, made from the same model.
#                Its rows have the license of the model. Without this option, the table is empty.
#   --words      dictionary.db of LIME (table dictionary_data). The script accepts only the file with the SHA-256 below.
#                Its words go into dictionary with the score 0.
#   --cj5        Also fill cj5
#   --ngram-data The version of the supplied rows of ngram and related. A model with other rows needs a
#                larger number than the last release. The first number is 1.
#   --previous   The seed of the last release. The script then checks this number.
#   --date       The date in the im rows. The same input and the same SQLite versions give the same file.
# src/common/schema.sql contains the tables. The table dayi is always empty.
import argparse
import csv
import ctypes
import hashlib
import os
import sqlite3
import sys
from pathlib import Path

SCHEMA = Path(__file__).resolve().parent.parent / 'src' / 'common' / 'schema.sql'
VERSION = 105
COLUMNS = ['code', 'code3r', 'word', 'related', 'score', 'basescore']
# The only accepted list of English words. Another list needs a larger WORDS_DATA, so that a database in use takes it.
WORDS_SHA256 = 'b7d9c63578fc3f2f0a73abc4f0efeb0f0e39710a2584ac539957f5adaa0a7d15'
WORD_ROWS = 100_000
WORDS_DATA = 1
# LIME shows this keyboard for the table.
KEYBOARDS = {'cj': ('倉頡輸入法鍵盤', 'cj'), 'cj5': ('倉頡輸入法鍵盤', 'cj')}


def one(db, sql):
    return db.execute(sql).fetchone()[0]


def tsv(path, heading):
    """The rows of a TSV file. An empty field is NULL."""
    with open(path, encoding='utf-8-sig', newline='') as file:
        rows = csv.reader(file, delimiter='\t', quoting=csv.QUOTE_NONE)
        if next(rows, None) != heading:
            raise ValueError(f'{path}: the heading is not {heading}')
        for number, row in enumerate(rows, 2):
            if len(row) != len(heading):
                raise ValueError(f'{path}, line {number}: wrong number of fields')
            yield [value or None for value in row]


def columns(db, table):
    return {row[1] for row in db.execute(f'PRAGMA table_info([{table}])')}


def tables(db):
    """The tables of LIME. SQLite makes the others itself."""
    names = {name for name, in db.execute("SELECT name FROM sqlite_master WHERE type='table'")}
    return {name for name in names if not name.startswith(('sqlite_', 'emoji_fts'))}


def check_model(db, ngram_data):
    if one(db, 'PRAGMA user_version') != 3 or one(db, "SELECT value FROM metadata WHERE key='model'") != '3':
        raise ValueError('the model does not have the version 3')
    if tables(db) != {'ngram', 'metadata'}:
        raise ValueError('the model has other tables')
    if one(db, 'SELECT count(*) FROM ngram WHERE userscore<>0 OR customorder IS NOT NULL OR basescore IS NULL'):
        raise ValueError('the model has learned words')
    metadata = dict(db.execute("SELECT key,value FROM metadata WHERE key<>'model'"))
    if metadata.pop('ngram_data', str(ngram_data)) != str(ngram_data):
        raise ValueError('the model has another ngram_data')
    if metadata:
        raise ValueError('the model has other metadata')


def add_keyboards(db, path):
    source = sqlite3.connect(f'{path.resolve().as_uri()}?mode=ro', uri=True)
    try:
        for name in sorted(tables(source)):
            if columns(source, name) != columns(db, name):
                raise ValueError(f'the table {name} of LIME has other columns')
        names = sorted(columns(db, 'keyboard'))
        rows = source.execute(f'SELECT {",".join(names)} FROM keyboard ORDER BY _id').fetchall()
    finally:
        source.close()
    db.executemany(f'INSERT INTO keyboard({",".join(names)}) VALUES({",".join("?" * len(names))})', rows)


def add_table(db, table, folder, date):
    rows = [(code, short, word, related, int(score), int(base))
            for code, short, word, related, score, base in tsv(folder / f'{table}.tsv', COLUMNS)]
    # An added row of cj has the basescore -1: src/reader.rs.
    lowest = -1 if table == 'cj' else 0
    if any(not code or not word or score or not lowest <= base <= 1_000_000 for code, _, word, _, score, base in rows):
        raise ValueError(f'{table}: a row has a wrong value')
    db.executemany(f'INSERT INTO {table}({",".join(COLUMNS)}) VALUES(?,?,?,?,?,?)', rows)
    info = {title: value for code, title, value in tsv(folder / 'im.tsv', ['code', 'title', 'desc']) if code == table}
    if not {'name', 'source', 'version', 'amount'} <= info.keys() or int(info['amount']) != len(rows):
        raise ValueError(f'{table}: the im rows are not complete')
    info['import'] = date
    label, keyboard = KEYBOARDS[table]
    if not one(db, f"SELECT count(*) FROM keyboard WHERE code='{keyboard}'"):
        raise ValueError(f'the keyboard {keyboard} does not exist')
    db.executemany('INSERT INTO im(code,title,desc) VALUES(?,?,?)', [(table, *row) for row in info.items()])
    db.execute("INSERT INTO im(code,title,desc,keyboard) VALUES(?,'keyboard',?,?)", (table, label, keyboard))


def add_related(db, path):
    rows, seen = [], set()
    for first, second, score, base in tsv(path, ['pword', 'cword', 'score', 'basescore']):
        if not first or not second or (first, second) in seen or int(score) or not 0 <= int(base) <= 1_000_000:
            raise ValueError(f'related: wrong or repeated row {first!r}, {second!r}')
        seen.add((first, second))
        rows.append((first, second, int(base)))
    db.executemany('INSERT INTO related(pword,cword,score,basescore) VALUES(?,?,0,?)', rows)


def add_words(db, path):
    if hashlib.sha256(path.read_bytes()).hexdigest() != WORDS_SHA256:
        raise ValueError('the list of the English words is another file than expected')
    source = sqlite3.connect(f'{path.resolve().as_uri()}?mode=ro&immutable=1', uri=True)
    try:
        rows = source.execute('SELECT word,basescore FROM dictionary_data ORDER BY word').fetchall()
    finally:
        source.close()
    if len(rows) != WORD_ROWS or any(not word or not isinstance(base, int) or base < 0 for word, base in rows):
        raise ValueError('the list of the English words is not complete')
    db.executemany('INSERT INTO dictionary(word,basescore,score) VALUES(?,?,0)', rows)
    db.execute("INSERT INTO metadata VALUES('words_data',?)", (str(WORDS_DATA),))


def add_search_table(path, sql):
    """Create the FTS4 table. Many builds of Python have no FTS4, but Windows and most Linux systems have it."""
    db = sqlite3.connect(path)
    try:
        db.execute(sql)
        return
    except sqlite3.OperationalError as error:
        if 'no such module' not in str(error) or sys.platform != 'win32':
            raise
    finally:
        db.close()
    library = ctypes.WinDLL('winsqlite3.dll')
    handle = ctypes.c_void_p()
    try:
        code = library.sqlite3_open(str(path).encode(), ctypes.byref(handle))
        code = code or library.sqlite3_exec(handle, sql.encode(), None, None, None)
    finally:
        library.sqlite3_close(handle)
    if code:
        raise ValueError(f'winsqlite3.dll cannot create the search table, error {code}')


def check_number(db, previous, number):
    """Other model rows need a larger number. Equal rows need the same number."""
    db.execute('ATTACH DATABASE ? AS previous', (f'{previous.resolve().as_uri()}?mode=ro',))
    old = one(db, "SELECT coalesce(max(CAST(value AS INTEGER)),0) FROM previous.metadata WHERE key='ngram_data'")
    names = {row[0] for row in db.execute("SELECT name FROM previous.sqlite_master WHERE type='table'")}
    changed = False
    for table, columns in (('ngram', 'context,word,basescore'), ('related', '_id,pword,cword,basescore')):
        a, b = (f'SELECT {columns} FROM {schema}.{table}' for schema in ('main', 'previous'))
        changed = changed or table not in names or any(
            one(db, f'SELECT EXISTS({x} EXCEPT {y})') for x, y in ((a, b), (b, a)))
    db.execute('DETACH DATABASE previous')
    if number <= old if changed else number != old:
        raise ValueError(f'the number of the last release is {old}, and the rows are {"different" if changed else "equal"}')


def build(output, model, keyboards, cangjie, date, ngram_data, related=None, cj5=False, previous=None, *, words):
    if ngram_data < 1:
        raise ValueError('the version of the model rows is not above 0')
    new = output.with_name(output.name + '.tmp')
    new.unlink(missing_ok=True)
    source = sqlite3.connect(f'{model.resolve().as_uri()}?mode=ro', uri=True)
    db = sqlite3.connect('file::memory:', uri=True)
    try:
        check_model(source, ngram_data)
        source.backup(db)
        db.isolation_level = None
        db.execute('BEGIN')
        statements = [s for s in SCHEMA.read_text('utf-8-sig').split(';') if 'EXISTS' in s]
        # Insert the rows before SQLite makes the indexes.
        late = [s for s in statements if ' INDEX ' in s]
        search, = [s for s in statements if ' VIRTUAL ' in s]
        for sql in [s for s in statements if s not in late and s != search]:
            db.execute(sql)
        add_keyboards(db, keyboards)
        for table in ['cj', 'cj5'] if cj5 else ['cj']:
            add_table(db, table, cangjie, date)
        if related:
            add_related(db, related)
        add_words(db, words)
        for sql in late:
            db.execute(sql)
        db.execute("INSERT INTO metadata VALUES('ngram_schema','3')")
        db.execute("INSERT OR REPLACE INTO metadata VALUES('ngram_data',?)", (str(ngram_data),))
        # The merge identifies the pairs of the user with this number.
        db.execute("INSERT INTO metadata SELECT 'related_rows',count(*) FROM related")
        db.execute(f'PRAGMA user_version={VERSION}')
        db.execute('COMMIT')
        if previous:
            check_number(db, previous, ngram_data)
        if one(db, 'PRAGMA integrity_check') != 'ok' or one(db, 'SELECT count(*) FROM dayi'):
            raise ValueError('the check of the new database failed')
        db.execute('VACUUM INTO ?', (str(new),))
        add_search_table(new, search)
        report = {name: count for name in sorted(tables(db)) if (count := one(db, f'SELECT count(*) FROM [{name}]'))}
        db.close()
        os.replace(new, output)
        return report
    finally:
        source.close()
        db.close()
        new.unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description='Make the common database of DIME and LIME.')
    parser.add_argument('output', type=Path)
    for name in ('model', 'keyboards', 'cangjie'):
        parser.add_argument(f'--{name}', type=Path, required=True)
    parser.add_argument('--related', type=Path)
    parser.add_argument('--words', type=Path, required=True)
    parser.add_argument('--cj5', action='store_true')
    parser.add_argument('--date', required=True)
    parser.add_argument('--ngram-data', type=int, required=True)
    parser.add_argument('--previous', type=Path)
    args = parser.parse_args()
    sys.stdout.reconfigure(encoding='utf-8')
    report = build(args.output, args.model, args.keyboards, args.cangjie, args.date, args.ngram_data,
                   args.related, args.cj5, args.previous, words=args.words)
    print(f'{args.output.name}: {args.output.stat().st_size:,} bytes, SQLite {sqlite3.sqlite_version}')
    print(', '.join(f'{name}: {count:,}' for name, count in report.items()))


if __name__ == '__main__':
    main()
