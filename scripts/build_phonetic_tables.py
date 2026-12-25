# Purpose: make the rows of the LIME tables phonetic (characters) and phoneticcomplete (characters and phrases).
#   The characters come from OpenVanilla (public domain) and McBopomofo (MIT). The phrases and all counts come from McBopomofo.
#   No row comes from the language model of DIME.
# Use: python scripts/build_phonetic_tables.py <output folder>
#   The folder gets phonetic.tsv and phoneticcomplete.tsv. An empty field is NULL.
# data/README.md explains the sources, the rules, and the scale of basescore.
import argparse
import functools
import hashlib
import re
import sys
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import build_cangjie_tables as common

# Increase this number after a change of the rules or the counts.
RULES = 1
CHARACTERS = ('openvanilla/bpmf-ext.cin', '5242c6e813cf42710c82378376aa59df14047db2f13fd446ffe2e64f636dae1f')
MORE_CHARACTERS = ('mcbopomofo/BPMFBase.txt', '0acea11158afb2d4bf6e81729b427c3807c377c9656f6438221ac510ccae29bd')
PHRASES = ('mcbopomofo/BPMFMappings.txt', '3343217d7ee9a679d59455d67408fd6a7eb60dbdb70e115f07591c7979fe43d4')
MCBOPOMOFO = '40785d152caab61977729654fcd8ce254ff3e8c2'
OPENVANILLA = '4a5ccb74df46db6872353456acd6dae8de73651b'
SOURCE = ('McBopomofo (MIT), https://github.com/openvanilla/McBopomofo; '
          'OpenVanilla bpmf-ext.cin (public domain), https://github.com/openvanilla/openvanilla')
TABLES = ('phonetic', 'phoneticcomplete')
# Keep a phrase with this count or more. A lower limit makes the table much larger than all present LIME tables.
MINIMUM_COUNT = 10  # FILTER C-06
LONGEST_PHRASE = 4  # FILTER C-06
TONES = re.compile('[3467]')


@functools.cache
def keys_and_characters():
    """The key of each 注音 symbol, and the pairs of code and character."""
    lines = common.read(*CHARACTERS).split('\n')
    names = lines[lines.index('%keyname  begin') + 1:lines.index('%keyname  end')]
    keys = {symbol: key for key, symbol in (line.split() for line in names)}
    pairs = set()
    for line in lines[lines.index('%chardef  begin') + 1:lines.index('%chardef end')]:
        code, word = line.split()
        pairs.add((code, word))
    for line in common.read(*MORE_CHARACTERS).splitlines():
        word, reading = line.split()[:2]
        pairs.add((''.join(keys[symbol] for symbol in reading), word))
    for code, word in pairs:
        if len(word) != 1 or not set(code) <= set(keys.values()):
            raise ValueError(f'unknown character row: {code!r} {word!r}')
    return keys, {(code, word) for code, word in pairs if not common.private(word)}  # FILTER C-07


@functools.cache
def phrase_readings():
    """The readings of each phrase in McBopomofo. A reading is the keys of each character, without tones."""
    keys, _ = keys_and_characters()
    result = {}
    for line in common.read(*PHRASES).splitlines():
        word, *readings = line.split()
        if len(readings) != len(word):
            raise ValueError(f'unknown phrase row: {line!r}')
        codes = tuple(TONES.sub('', ''.join(keys[symbol] for symbol in reading)) for reading in readings)
        result.setdefault(word, set()).add(codes)
    return result


def phrases(count, known=()):
    """The pairs of code and phrase. A code has no tone. One form has all keys, the other form has the first key of each reading.

    A phrase in known does not need the minimum count."""
    pairs = set()
    for word, readings in phrase_readings().items():
        if 2 <= len(word) <= LONGEST_PHRASE and (count.get(word, 0) >= MINIMUM_COUNT or word in known):
            for codes in readings:
                pairs.add((''.join(codes), word))
                pairs.add((''.join(code[0] for code in codes), word))
    return pairs


def build(table, keep=lambda word: True, value=None, known=()):
    """Return the rows: first the characters, then the phrases.

    keep(word) selects the characters. A phrase needs all its characters. value(word) gives basescore.
    A phrase in known does not need the minimum count."""
    count = common.counts()
    value = value or (lambda word: common.basescore(word, count.get(word, 0)))
    _, characters = keys_and_characters()

    def order(pair):
        code, word = pair
        return (code, -value(word), -count.get(word, 0), common.big5_level(word) if len(word) == 1 else 0,
                [(common.block(character), ord(character)) for character in word])

    characters = sorted((pair for pair in characters if keep(pair[1])), key=order)
    rows = [(code, TONES.sub('', code), word, None, 0, value(word)) for code, word in characters]
    if table == 'phoneticcomplete':
        found = sorted((pair for pair in phrases(count, known) if all(map(keep, pair[1]))), key=order)
        rows += [(code, code, word, None, 0, value(word)) for code, word in found]
    return rows


def version(table, rules=RULES):
    return f'lime-core-{table}-{rules}-{MCBOPOMOFO[:10]}'


def main():
    parser = argparse.ArgumentParser(description='Make the rows of the tables phonetic and phoneticcomplete.')
    parser.add_argument('folder', type=Path)
    args = parser.parse_args()
    args.folder.mkdir(parents=True, exist_ok=True)
    for table in TABLES:
        rows = build(table)
        content = common.tsv(common.COLUMNS, rows)
        (args.folder / f'{table}.tsv').write_bytes(content)
        print(table, hashlib.sha256(content).hexdigest(), f'rows: {len(rows)}, phrases: {sum(len(row[2]) > 1 for row in rows)}')


if __name__ == '__main__':
    main()
