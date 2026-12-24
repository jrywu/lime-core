# Purpose: make a small artificial language model for tests, for example the tests of LIME on GitHub.
#   All words, counts, and pairs are in this file, and the counts are invented. No row comes from the model of DIME.
#   The model is too small for real input.
# Use: python scripts/build_artificial_model.py [<output>] [--ngram-data <number>] [--quick]
#   <output>      The default is txt/artificial_model.sqlite. The script replaces this file.
#   --quick       Add the index of 快拼. The default output is then txt/artificial_model_quick.sqlite.
#   --ngram-data  The version of the rows in `metadata`. The default is 1.
# The file has the form of the supplied model: the tables ngram and metadata, and user_version 3.
# scripts/build_common_seed.py accepts it as --model, but not with the index. Run the script again with and without --quick after
# a change in this file.
import argparse
import os
import sqlite3
import sys
from collections import Counter
from math import log10
from pathlib import Path

import build_quick_index as quick

OUTPUT = Path(__file__).resolve().parent.parent / 'txt' / 'artificial_model.sqlite'
QUICK_OUTPUT = OUTPUT.with_name('artificial_model_quick.sqlite')

# A word, the keys of its characters on the standard phonetic keyboard, and an invented count
WORDS = [
    ('天', 'wu0', 40), ('添', 'wu0', 5), ('氣', 'fu4', 30), ('器', 'fu4', 20), ('汽', 'fu4', 4), ('今', 'rup', 10),
    ('金', 'rup', 12), ('明', 'au/6', 15), ('名', 'au/6', 14), ('很', 'cp3', 60), ('好', 'cl3', 70), ('我', 'ji3', 90),
    ('們', 'ap7', 9), ('你', 'su3', 80), ('去', 'fm4', 50), ('趣', 'fm4', 6), ('公', 'ej/', 11), ('工', 'ej/', 13),
    ('園', 'm06', 7), ('員', 'm06', 8), ('散', 'n04', 3), ('步', '1j4', 6), ('部', '1j4', 16), ('不', '1j4', 95),
    ('喝', 'ck', 12), ('茶', 't86', 10), ('是', 'g4', 100), ('事', 'g4', 25), ('的', '2k7', 200), ('雨', 'm3', 9),
    ('下', 'vu84', 28),
    ('今天', 'rup wu0', 45), ('明天', 'au/6 wu0', 35), ('天氣', 'wu0 fu4', 25), ('你好', 'su3 cl3', 22),
    ('我們', 'ji3 ap7', 55), ('公園', 'ej/ m06', 12), ('公員', 'ej/ m06', 1), ('散步', 'n04 1j4', 8),
    ('下雨', 'vu84 m3', 11), ('喜歡', 'vu3 cj0', 18), ('朋友', 'q/6 u.3', 17), ('好朋友', 'cl3 q/6 u.3', 3),
]
# The word before, the word, and an invented count
PAIRS = [
    ('今天', '天氣', 12), ('今天', '下雨', 5), ('明天', '天氣', 7), ('明天', '我們', 6), ('天氣', '很', 14), ('很', '好', 30),
    ('我們', '去', 20), ('我們', '喜歡', 8), ('去', '公園', 9), ('公園', '散步', 6), ('我', '是', 25), ('我', '喜歡', 7),
    ('你', '的', 22), ('你', '是', 11), ('的', '朋友', 13), ('是', '我', 4), ('不', '是', 28), ('不', '喜歡', 4),
    ('喜歡', '喝', 5), ('喝', '茶', 8),
]


def rows():
    """Each row of ngram: context, word, and score. A score is the logarithm of a share."""
    count = {word: number for word, _, number in WORDS}
    total = sum(count.values())
    result = {('', word): log10(number / total) for word, number in count.items()}
    for word, keys, number in WORDS:
        assert len(word) == len(keys.split())
        result['@' + keys, word] = log10(number / total)
    before = Counter()
    for first, _, number in PAIRS:
        before[first] += number
    for first, second, number in PAIRS:
        assert second in count
        # A part of the share stays for all other words.
        result[first, second] = log10(number / (before[first] + count[first]))
    # The next character after a character
    near, start = Counter(), Counter()
    for word, _, number in WORDS:
        near.update({(a, b): number for a, b in zip(word, word[1:])})
    for first, second, number in PAIRS:
        near[first[-1], second[0]] += number
    for (first, _), number in near.items():
        start[first] += number
    for (first, second), number in near.items():
        result['~' + first, second] = log10(number / (start[first] + count.get(first, 1)))
    return [(context, word, round(score, 6)) for (context, word), score in sorted(result.items())]


def character_codes():
    """The keys of each character, also of the characters that are only in phrases"""
    return [(code, character) for word, keys, _ in WORDS for character, code in zip(word, keys.split())]


def build(output, ngram_data=1, with_index=False):
    if ngram_data < 1:
        raise ValueError('the version of the model rows is not above 0')
    new = output.with_name(output.name + '.tmp')
    new.unlink(missing_ok=True)
    db = sqlite3.connect(':memory:', isolation_level=None)
    try:
        db.execute('CREATE TABLE ngram(context TEXT NOT NULL, word TEXT NOT NULL, basescore REAL, '
                   'userscore INTEGER NOT NULL DEFAULT 0, customorder INTEGER, PRIMARY KEY(context,word)) WITHOUT ROWID')
        db.execute('CREATE TABLE metadata(key TEXT PRIMARY KEY, value TEXT)')
        db.executemany('INSERT INTO ngram(context,word,basescore) VALUES(?,?,?)', rows())
        db.executemany('INSERT INTO metadata VALUES(?,?)', [('model', '3'), ('ngram_data', str(ngram_data))])
        if with_index:
            quick.add(db, quick.first_keys(character_codes()))
        db.execute('PRAGMA user_version=3')
        db.execute('VACUUM INTO ?', (str(new),))
        os.replace(new, output)
    finally:
        db.close()
        new.unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description='Make a small artificial model for tests.')
    parser.add_argument('output', type=Path, nargs='?')
    parser.add_argument('--quick', action='store_true')
    parser.add_argument('--ngram-data', type=int, default=1)
    args = parser.parse_args()
    sys.stdout.reconfigure(encoding='utf-8')
    output = args.output or (QUICK_OUTPUT if args.quick else OUTPUT)
    build(output, args.ngram_data, args.quick)
    print(f'{output.name}: {len(rows())} rows, {output.stat().st_size:,} bytes')


if __name__ == '__main__':
    main()
