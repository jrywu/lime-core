# Purpose: make the file of the LIME table related from the language model of DIME. All rows come from the model. The model is only read.
# Use: python scripts/pack_related_table.py <output folder> --model <model lime.db> --model-license <file> [<file with the authors>]
#   Run it again with the same options after a change of the model. The folder gets:
#   related.limedb: the rows. related-LICENSE.txt: the license of the model and the changes.
#   related_files.tsv: rows, sizes, and SHA-256 values. Copy it to scripts/lime_related_files.tsv after a change.
#   related-comparison.md: the first suggestions of common characters, for a check after a change of the model.
#   Do not commit the generated rows: the .limedb file and related-comparison.md.
# data/README.md explains the rules.
import argparse
import hashlib
import sqlite3
import sys
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import build_cangjie_tables as cangjie
import build_related_table as related
import pack_lime_tables as pack

COLUMNS = ('file', 'rows', 'words', 'bytes', 'database bytes', 'SHA-256 of the database', 'SHA-256 of the rows',
           'SQLite', 'SHA-256 of the model')
CHARACTERS, FIRST = 30, 5
LINE = '-' * 72
LICENSE = f'''THE TABLE related OF LIME

All rows of related.limedb come from the language model below. They have the license of
the model.

Changes to the model: the pairs were selected, the probabilities were converted to
integers, some numbers were made lower, and the format is another table.

{LINE}
'''


def suggestions(rows, word, limit=FIRST):
    """The first suggestions of LIME after a word."""
    return [row[1] for row in sorted((row for row in rows if row[0] == word), key=lambda row: (-row[2], -row[3]))[:limit]]


def common_characters():
    count = cangjie.counts()
    return sorted((word for word in count if len(word) == 1), key=lambda word: (-count[word], word))[:CHARACTERS]


def comparison(rows):
    """The text of related-comparison.md."""
    text = [f'# The first {FIRST} suggestions of {CHARACTERS} common characters', '', '| Character | Suggestions |', '|---|---|']
    text += [f'| {word} | {" ".join(suggestions(rows, word))} |' for word in common_characters()]
    return '\n'.join(text) + '\n'


def write(folder, model, license_paths):
    """Write all files. Return the line of related_files.tsv."""
    rows, sha256 = related.read_model(model)
    file, _, *numbers = pack.pack(folder, 'related', 'related', rows, [])
    line = (file, *numbers, sqlite3.sqlite_version, sha256)
    texts = [path.read_text('utf-8-sig') for path in license_paths]
    (folder / 'related-LICENSE.txt').write_text(LICENSE + f'\n{LINE}\n'.join(texts), 'utf-8-sig', newline='\n')
    (folder / 'related_files.tsv').write_bytes(b'\xef\xbb\xbf' + cangjie.tsv(COLUMNS, [line]))
    (folder / 'related-comparison.md').write_text(comparison(rows), 'utf-8-sig', newline='\n')
    return line


def main():
    parser = argparse.ArgumentParser(description='Make the file of the LIME table related.')
    parser.add_argument('folder', type=Path)
    parser.add_argument('--model', type=Path, required=True)
    parser.add_argument('--model-license', type=Path, nargs='+', required=True)
    args = parser.parse_args()
    args.folder.mkdir(parents=True, exist_ok=True)
    print(*write(args.folder, args.model, args.model_license))
    print('license', hashlib.sha256((args.folder / 'related-LICENSE.txt').read_bytes()).hexdigest())


if __name__ == '__main__':
    main()
