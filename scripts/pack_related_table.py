# Purpose: make the file of the LIME table related: all present rows of LIME, and then new rows from the language model of DIME.
#   No present row is missing, and each present row keeps its basescore. The present rows and the model are only read.
# Use: python scripts/pack_related_table.py <output folder> --model <model lime.db> --present <present lime.db> --model-license <file>
#   Run it again with the same options after a change of the model. The folder gets:
#   related.limedb: the present rows and the new rows. related-model-only.limedb: only rows from the model.
#   related-LICENSE.txt: the origin of both parts and the license of the model.
#   related_files.tsv: rows, sizes, and SHA-256 values. Copy it to scripts/lime_related_files.tsv after a change.
#   related-comparison.md: the present, the new, and the combined list. It contains LIME rows, so do not commit it.
#   Do not commit the .limedb files.
# data/README.md explains the rules.
import argparse
import hashlib
import sqlite3
import sys
import tempfile
from collections import Counter
from contextlib import closing
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import build_cangjie_tables as cangjie
import build_related_table as related
import pack_lime_tables as pack

COLUMNS = ('file', 'rows', 'words', 'bytes', 'database bytes', 'SHA-256 of the database', 'SHA-256 of the rows',
           'missing present rows', 'SQLite', 'SHA-256 of the model')
CHARACTERS, FIRST = 30, 5
# The statement for a file with only rows from the model.
FROM_MODEL = '''Changes to the model: the pairs were selected, the probabilities were converted to
integers or to places in a list, and the format is another table.
'''
LICENSE = '''THE TABLE related OF LIME

related.limedb has two parts.

1. The first {present:,} rows come from the present database of LIME, without a change.
No document states their source or their license. The license below does not cover
them.
2. The other {new:,} rows come from the language model below. They have the license of the
model.

related-model-only.limedb contains only rows from the model. They have the license of
the model.

{changes}
------------------------------------------------------------------------
{model}'''


def read_present(path):
    """The present rows in their order: pword, cword, score, basescore. The learned scores must be 0, so the file is the supplied one."""
    with closing(sqlite3.connect(f'{path.resolve().as_uri()}?mode=ro&immutable=1', uri=True)) as db:
        rows = db.execute('SELECT pword,cword,score,basescore FROM related ORDER BY _id').fetchall()
    if not rows or any(row[2] for row in rows):
        raise ValueError(f'{path} is not a supplied database: it has no rows or learned scores')
    return rows


def combine(present, new):
    """The present rows, and then the new rows. LIME sorts by score and basescore, and then uses the order of the rows.

    A new row of a present word gets the value 0, so it comes after the present rows of this word. Each present value is 1 or more.
    The rows of a new word count down to 1, as the present rows do. LIME compares these values between words.
    For another order, change the value of a new row here. The present rows must keep their values."""
    if min(row[3] for row in present) < 1:
        raise ValueError('a present row has a value below 1, so a new row with the value 0 can come before it')
    known, words = {row[:2] for row in present}, {row[0] for row in present}
    added = [row for row in new if row[:2] not in known]
    left = Counter(row[0] for row in added)
    result = list(present)
    for first, second, *_ in added:
        result.append((first, second, 0, 0 if first in words else left[first]))
        left[first] -= 1
    return result


def suggestions(rows, word, limit=FIRST):
    """The first suggestions of LIME after a word."""
    found = [row for row in rows if row[0] == word and row[1] is not None]
    return [row[1] for row in sorted(found, key=lambda row: (-row[2], -row[3]))[:limit]]


def common_characters():
    count = cangjie.counts()
    return sorted((word for word in count if len(word) == 1), key=lambda word: (-count[word], word))[:CHARACTERS]


def comparison(lists, sizes):
    """The text of related-comparison.md. lists: name and rows. sizes: name of the list, bytes, and bytes of the database."""
    text = ['# Comparison of the table related', '', '| List | Rows | Words before a suggestion | Rows of single characters |', '|---|---:|---:|---:|']
    for name, rows in lists.items():
        text.append(f'| {name} | {len(rows):,} | {len({row[0] for row in rows}):,} | {sum(len(row[0]) == 1 for row in rows):,} |')
    pairs = [{row[:2] for row in rows} for rows in lists.values()]
    text += ['', f'Pairs in the present list and in the new list: {len(pairs[0] & pairs[1]):,}', '',
             '| List | Bytes of the file | Bytes of the database |', '|---|---:|---:|', *(f'| {name} | {packed:,} | {size:,} |' for name, packed, size in sizes), '',
             f'## The first {FIRST} suggestions of {CHARACTERS} common characters', '', '|  | ' + ' | '.join(lists) + ' |', '|---|' + '---|' * len(lists)]
    text += [f'| {word} | ' + ' | '.join(' '.join(suggestions(rows, word)) for rows in lists.values()) + ' |' for word in common_characters()]
    return '\n'.join(text) + '\n'


def write(folder, model, present_path, license_path):
    """Write all files. Return the lines of related_files.tsv."""
    present = read_present(present_path)
    new, sha256 = related.read_model(model)
    combined = combine(present, new)
    missing = Counter(present) - Counter(combined)
    if missing:
        raise ValueError(f'{len(missing)} present rows are missing or have another value')
    lines = []
    for name, rows in (('related', combined), ('related-model-only', new)):
        file, _, *numbers = pack.pack(folder, name, 'related', rows, [])
        absent = len({row[:2] for row in present} - {row[:2] for row in rows})
        lines.append((file, *numbers, absent, sqlite3.sqlite_version, sha256))
    text = LICENSE.format(present=len(present), new=len(combined) - len(present), changes=FROM_MODEL, model=license_path.read_text('utf-8-sig'))
    (folder / 'related-LICENSE.txt').write_text(text, 'utf-8-sig', newline='\n')
    (folder / 'related_files.tsv').write_bytes(b'\xef\xbb\xbf' + cangjie.tsv(COLUMNS, lines))
    with tempfile.TemporaryDirectory() as temporary:
        before = pack.pack(Path(temporary), 'related', 'related', present, [])
    lists = {'Present': present, 'New': new, 'Combined': combined}
    sizes = [('Present', *before[4:6]), ('New', *lines[1][3:5]), ('Combined', *lines[0][3:5])]
    (folder / 'related-comparison.md').write_text(comparison(lists, sizes), 'utf-8-sig', newline='\n')
    return lines


def main():
    parser = argparse.ArgumentParser(description='Make the file of the LIME table related.')
    parser.add_argument('folder', type=Path)
    parser.add_argument('--model', type=Path, required=True)
    parser.add_argument('--present', type=Path, required=True)
    parser.add_argument('--model-license', type=Path, required=True)
    args = parser.parse_args()
    args.folder.mkdir(parents=True, exist_ok=True)
    for line in write(args.folder, args.model, args.present, args.model_license):
        print(*line)
    print('license', hashlib.sha256((args.folder / 'related-LICENSE.txt').read_bytes()).hexdigest())


if __name__ == '__main__':
    main()
