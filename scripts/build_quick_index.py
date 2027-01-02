# Purpose: add the index of 快拼 (the first key of each character) to a copy of the supplied lime.db.
#   DIME has no 快拼, and it ignores the two tables. scripts/build_common_seed.py does not accept a model with the index, so
#   this script is the last step.
# Use: python scripts/build_quick_index.py [--without-related] <model> <table> <output>
#   --without-related  Leave the table `related` empty. LIME 7 and DIME take the next words from `ngram`. The files for
#                      LIME 6 keep these rows.
#   <model>   The supplied lime.db of scripts/build_common_seed.py, or a language model with only the tables ngram and
#             metadata. The script does not change it.
#   <table>   A database with the table `phonetic` of LIME. The script reads the first keys of the characters from it.
#   <output>  The new file. It has all tables of the model and the index.
# The index has two tables, and the metadata row `quick` with the version of their form:
#   quick(code, words)       For each short code, its phrases with 2 to 8 characters. The best phrase is first. A space
#                            divides two phrases.
#   quick_keys(word, keys)   For each character, the first keys of its codes.
# docs/DESIGN_LD_QP.md, section 6, has the reasons and the measurements.
import argparse
import os
import sqlite3
import sys
from itertools import islice, product
from pathlib import Path

VERSION = 1
LONGEST = 8  # FILTER Q-01
# A phrase with many characters that have several readings has at most this number of codes.
CODES = 64  # FILTER Q-01
# The deduction for a code that no reading of the model has, for example ㄉㄑ for 大氣 from the reading ㄉㄞˋ of 大.
OTHER_READING = 0.5
# The rows with these first characters in `context` have no pair of two words. '@' has the keys of a phrase.
SPECIAL = '@~^$*+-'


def first_keys(rows):
    """The first keys of each character, from rows with a code and a word."""
    keys = {}
    for code, word in rows:
        if code and word and len(word) == 1:
            keys.setdefault(word, set()).add(code[0])
    return {word: ''.join(sorted(found)) for word, found in keys.items()}


def joined(phrase, scores, following):
    """The best score of the phrase as two or more words, or None. The model must have each word after the word before it."""
    # For each end, the last word of the ways that end there, and the best score with it
    ways = [{} for _ in range(len(phrase) + 1)]
    for end in range(1, len(phrase) + 1):
        for start in range(end):
            word = phrase[start:end]
            if start == 0:
                found = [scores[word]] if end < len(phrase) and word in scores else []
            else:
                found = [score + following[before][word] for before, score in ways[start].items() if word in following.get(before, ())]
            if found:
                ways[end][word] = max(found + ([ways[end][word]] if word in ways[end] else []))
    return max(ways[-1].values(), default=None)


def index(rows, keys):
    """The phrases of each code, the best phrase first. `rows` has the context, the word, and the score of the model.

    The score of a phrase is the better one of two: the phrase as one word, or as joined words. The texts of the model divide
    some usual phrases nearly always. 不是 alone is rare there, because the texts have 不 and 是."""
    scores, readings, following = {}, {}, {}
    for context, word, score in rows:
        if context == '':
            scores[word] = score
        elif context[0] not in SPECIAL:
            following.setdefault(context, {})[word] = score
        elif context[0] == '@' and 2 <= len(word) <= LONGEST:
            parts = context[1:].split(' ')
            if len(parts) == len(word) and all(parts):
                readings.setdefault(word, set()).add(''.join(part[0] for part in parts))
    found = {}
    for word, score in scores.items():
        if not 2 <= len(word) <= LONGEST or ' ' in word:
            continue
        other = joined(word, scores, following)
        score = score if other is None else max(score, other)
        known = readings.get(word, set())
        codes = set(known)
        if all(character in keys for character in word):
            codes.update(map(''.join, islice(product(*(keys[character] for character in word)), CODES)))
        # Phrases with equal scores: the one with the more frequent characters is first.
        characters = sum(scores.get(character, -10) for character in word)
        for code in codes:
            value = score - (OTHER_READING if known and code not in known else 0)
            found.setdefault(code, []).append((-value, -characters, word))
    return {code: [word for _, _, word in sorted(words)] for code, words in sorted(found.items())}


def add(db, keys):
    """Add the index to an open model."""
    codes = index(db.execute('SELECT context,word,basescore FROM ngram WHERE basescore IS NOT NULL'), keys)
    db.execute('CREATE TABLE quick(code TEXT PRIMARY KEY, words TEXT NOT NULL) WITHOUT ROWID')
    db.execute('CREATE TABLE quick_keys(word TEXT PRIMARY KEY, keys TEXT NOT NULL) WITHOUT ROWID')
    db.executemany('INSERT INTO quick VALUES(?,?)', [(code, ' '.join(words)) for code, words in codes.items()])
    db.executemany('INSERT INTO quick_keys VALUES(?,?)', sorted(keys.items()))
    db.execute("INSERT INTO metadata VALUES('quick',?)", (str(VERSION),))
    return codes


def build(model, table, output, without_related=False):
    source = sqlite3.connect(f'{table.resolve().as_uri()}?mode=ro', uri=True)
    try:
        keys = first_keys(source.execute('SELECT code,word FROM phonetic'))
    finally:
        source.close()
    if not keys:
        raise ValueError('the table phonetic has no characters')
    new = output.with_name(output.name + '.tmp')
    new.unlink(missing_ok=True)
    db = sqlite3.connect(f'{model.resolve().as_uri()}?mode=ro', uri=True, isolation_level=None)
    try:
        tables = {name for name, in db.execute("SELECT name FROM sqlite_master WHERE type='table'")}
        number, = db.execute('PRAGMA user_version').fetchone()
        if not {'ngram', 'metadata'} <= tables or (number not in (105, 106) or 'quick' in tables) and tables != {'ngram', 'metadata'}:
            raise ValueError('the model has other tables')
        if db.execute('SELECT 1 FROM ngram WHERE userscore<>0 OR customorder IS NOT NULL LIMIT 1').fetchone():
            raise ValueError('the file has learning of a user')
        db.execute('VACUUM INTO ?', (str(new),))
        db.close()
        db = sqlite3.connect(new, isolation_level=None)
        db.execute('BEGIN')
        codes = add(db, keys)
        if without_related:
            db.execute('DELETE FROM related')
            db.execute("INSERT OR REPLACE INTO metadata VALUES('related_rows','0')")
        db.execute('COMMIT')
        if without_related:
            db.execute('VACUUM')
        if db.execute('PRAGMA integrity_check').fetchone() != ('ok',):
            raise ValueError('the new file has an error')
        db.close()
        os.replace(new, output)
    finally:
        db.close()
        new.unlink(missing_ok=True)
    return codes, keys


def main():
    parser = argparse.ArgumentParser(description='Add the index of 快拼 to a copy of the language model.')
    for name in ('model', 'table', 'output'):
        parser.add_argument(name, type=Path)
    parser.add_argument('--without-related', action='store_true', help='leave the table related empty')
    args = parser.parse_args()
    sys.stdout.reconfigure(encoding='utf-8')
    if args.output.resolve() in (args.model.resolve(), args.table.resolve()):
        parser.error('the output is an input file')
    codes, keys = build(args.model, args.table, args.output, args.without_related)
    print(f'{args.output.name}: {len(codes):,} codes, {sum(map(len, codes.values())):,} pairs, {len(keys):,} characters, '
          f'{args.model.stat().st_size:,} -> {args.output.stat().st_size:,} bytes')


if __name__ == '__main__':
    main()
