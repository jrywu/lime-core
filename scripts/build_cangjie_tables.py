# Purpose: make the rows of the LIME tables cj (version 3) and cj5 (version 5) from the files in data/.
#   DIME and LIME use these rows. The same input gives the same output, byte for byte.
# Use: python scripts/build_cangjie_tables.py <output folder> [--set small] [--database <file>]
#   The folder gets cj.tsv, cj5.tsv, and im.tsv. An empty field is NULL.
#   --set small keeps the first Unicode plane and the characters of HKSCS. The default is the full set.
#   --database also writes the rows into a SQLite file. It creates missing tables and refuses filled ones.
# data/README.md explains the sources, the rules, and the scale of basescore.
import argparse
import hashlib
import re
import sqlite3
import sys
from pathlib import Path

DATA = Path(__file__).resolve().parent.parent / 'data'
# Increase this number after a change of the rules, the counts, or the additional codes.
RULES = 3
COUNTS = ('mcbopomofo/phrase.occ', '00984578d38b756fa85a7129c545d88dbe5c7ab4f3ae6b1d86cc6722ae2c83cc')
OLD_CODES = 'old_cangjie_codes.tsv'
TABLES = {
    'cj': {
        'file': 'cangjie3-plus/cj3.txt',
        'sha256': '1cd45efb3e434d625abbaa1f5017e14ebe932e5f93681c90312d265e04cc5147',
        'commit': '41ff4f3dcd44d286052ee2c7fde569af54be0182',
        'source': 'Cangjie3-Plus (MIT), https://github.com/Arthurmcarthur/Cangjie3-Plus',
        'name': '倉頡三代',
    },
    'cj5': {
        'file': 'cangjie5/Cangjie5_TC.txt',
        'sha256': 'ff0d00ebc91a569fdca04e93cd1239778f143a37a9a4d5d63ed523c88f372fbb',
        'commit': 'c9b64e77951cba48bdfa5de8eaedd1a908666b9b',
        'source': 'Cangjie5 (MIT), https://github.com/Jackchows/Cangjie5',
        'name': '倉頡五代',
    },
}
COLUMNS = ('code', 'code3r', 'word', 'related', 'score', 'basescore')
# The Unicode blocks in the order of the candidates. Compatibility characters are copies, so they are last.
BLOCKS = [
    ('Basic', 0x4E00, 0x9FFF), ('Extension A', 0x3400, 0x4DBF), ('Extension B', 0x20000, 0x2A6DF),
    ('Extension C', 0x2A700, 0x2B73F), ('Extension D', 0x2B740, 0x2B81F), ('Extension E', 0x2B820, 0x2CEAF),
    ('Extension F', 0x2CEB0, 0x2EBEF), ('Extension G', 0x30000, 0x3134F), ('Extension H', 0x31350, 0x323AF),
    ('Extension I', 0x2EBF0, 0x2EE5F), ('Extension J', 0x323B0, 0x3347F), ('Compatibility', 0xF900, 0xFAFF),
    ('Compatibility supplement', 0x2F800, 0x2FA1F),
]
OTHER = 'Symbols and other'


def read(name, sha256):
    data = (DATA / name).read_bytes()
    if hashlib.sha256(data).hexdigest() != sha256:
        raise ValueError(f'{name} is not the file with the stated SHA-256 value')
    return data.decode('utf-8').replace('\r\n', '\n')


def block(word):
    return next((i for i, (_, first, last) in enumerate(BLOCKS) if first <= ord(word) <= last), len(BLOCKS))


def block_name(word):
    i = block(word)
    return BLOCKS[i][0] if i < len(BLOCKS) else OTHER


def private(word):
    return 0xE000 <= ord(word) <= 0xF8FF or ord(word) >= 0xF0000


def in_small_set(word):
    """The first Unicode plane and the characters of HKSCS-2004. The codec of Python supplies this list."""
    if ord(word) < 0x10000:
        return True
    try:
        word.encode('big5hkscs')
    except UnicodeEncodeError:
        return False
    return True


def big5_level(word):
    """1: common Big5 characters. 2: less common Big5 characters. 3: all other characters."""
    try:
        code = int.from_bytes(word.encode('big5'), 'big')
    except UnicodeEncodeError:
        return 3
    return 3 if code < 0xA440 else 1 if code <= 0xC67E else 2


def counts():
    """The counts of characters and phrases in phrase.occ."""
    result = {}
    for line in read(*COUNTS).splitlines():
        fields = line.split()
        if len(fields) == 2 and fields[1].isdigit():
            result[fields[0]] = max(int(fields[1]), result.get(fields[0], 0))
    return result


def basescore(word, count):
    """0: no count and not in Big5. 1: no count. Otherwise the count plus 1."""
    if count:
        return count + 1
    return 1 if len(word) > 1 or big5_level(word) < 3 else 0


def source_pairs(table):
    """The pairs of code and character in the order of the source file."""
    text = read(TABLES[table]['file'], TABLES[table]['sha256'])
    if table == 'cj':
        lines = [line for line in text.split('[DATA]\n', 1)[1].split('\n') if line]
        pattern = re.compile(r'(?P<code>[a-z]{1,5}) +(?P<word>.)')
    else:
        heading = '漢字\t倉頡碼\t標註\n'
        lines = [line for line in text.split(heading, 1)[1].split('\n') if line.strip('-')]
        pattern = re.compile(r'(?P<word>.)\t(?P<code>[a-z]{1,5})(\t.*)?')
    for line in lines:
        match = pattern.fullmatch(line)
        if not match:
            raise ValueError(f'unknown line in {TABLES[table]["file"]}: {line!r}')
        yield match['code'], match['word']


def old_codes(table):
    """The additional codes with their source: table, word, code, source."""
    lines = (DATA / OLD_CODES).read_text('utf-8-sig').splitlines()
    for line in lines[1:]:
        name, word, code, _ = line.split('\t')
        if name == table:
            yield code, word


def build(table, small=False):
    """Return the sorted rows and a report with the number of rows for each rule."""
    source = list(source_pairs(table))
    pairs = set(source)
    report = {'source rows': len(source), 'duplicate rows': len(source) - len(pairs)}

    def remove(name, unwanted):
        before = len(pairs)
        pairs.difference_update([pair for pair in pairs if unwanted(*pair)])
        report[name] = before - len(pairs)

    remove('private-use characters', lambda code, word: private(word))
    remove('codes that start with z', lambda code, word: code[0] == 'z')
    # A few rare characters have only a code with a z inside. Keep such a code only for them.
    without_z = {word for code, word in pairs if 'z' not in code}
    remove('second codes with a z inside', lambda code, word: 'z' in code and word in without_z)
    if table == 'cj5':
        # An x code repeats a plain code for a character that shares it with another character.
        # It has at most five letters, so it can contain only the start of the plain code.
        plain = {}
        for code, word in pairs:
            if code[0] != 'x':
                plain.setdefault(word, []).append(code)
        remove('x codes', lambda code, word: code[0] == 'x'
               and any(c.startswith(code.lstrip('x')) for c in plain.get(word, [])))
    before = len(pairs)
    old = set(old_codes(table)) - pairs
    pairs.update(old)
    report['additional codes'] = len(pairs) - before
    if small:
        remove('characters outside the small set', lambda code, word: not in_small_set(word))
    report['rows'] = len(pairs)
    count = counts()

    def order(pair):
        code, word = pair
        # For equal values and the same Big5 level, an additional code comes after the codes of the source.
        return code, -basescore(word, count.get(word, 0)), big5_level(word), pair in old, block(word), ord(word)

    rows = [(code, None, word, None, 0, basescore(word, count.get(word, 0))) for code, word in sorted(pairs, key=order)]
    return rows, report


def metadata(table, amount, small=False):
    """The rows for the LIME table im: code, title, desc."""
    info = TABLES[table]
    values = {
        'version': f'lime-core-{table}{"-small" if small else ""}-{RULES}-{info["commit"][:10]}',
        'source': info['source'],
        'name': info['name'],
        'amount': str(amount),
    }
    return [(table, title, value) for title, value in values.items()]


def tsv(columns, rows):
    lines = ['\t'.join(columns)]
    lines += ['\t'.join('' if value is None else str(value) for value in row) for row in rows]
    return ('\n'.join(lines) + '\n').encode('utf-8')


def store(path, tables):
    """Write the tables into a SQLite file with the schema of the LIME version 105."""
    with sqlite3.connect(path) as db:
        db.execute('CREATE TABLE IF NOT EXISTS im (_id INTEGER primary key autoincrement, code text, title text, '
                   'desc text, keyboard text, disable text, selkey text, endkey text, spacestyle text)')
        for table, (rows, im) in tables.items():
            db.execute(f'CREATE TABLE IF NOT EXISTS {table} (_id INTEGER primary key autoincrement,  code text, '
                       "code3r text, word text, related text, score integer, 'basescore' type integer)")
            if db.execute(f'SELECT count(*) FROM {table}').fetchone()[0]:
                raise ValueError(f'the table {table} is not empty')
            db.executemany(f'INSERT INTO {table}({",".join(COLUMNS)}) VALUES(?,?,?,?,?,?)', rows)
            db.execute(f'CREATE INDEX IF NOT EXISTS {table}_idx_code ON {table} (code)')
            db.execute('DELETE FROM im WHERE code=?', (table,))
            db.executemany('INSERT INTO im(code,title,desc) VALUES(?,?,?)', im)
    db.close()


def main():
    parser = argparse.ArgumentParser(description='Make the rows of the tables cj and cj5.')
    parser.add_argument('folder', type=Path)
    parser.add_argument('--set', choices=('full', 'small'), default='full')
    parser.add_argument('--database', type=Path)
    args = parser.parse_args()
    sys.stdout.reconfigure(encoding='utf-8')
    args.folder.mkdir(parents=True, exist_ok=True)
    tables = {}
    small = args.set == 'small'
    for table in TABLES:
        rows, report = build(table, small)
        tables[table] = rows, metadata(table, len(rows), small)
        content = tsv(COLUMNS, rows)
        (args.folder / f'{table}.tsv').write_bytes(content)
        print(table, hashlib.sha256(content).hexdigest(), ', '.join(f'{k}: {v}' for k, v in report.items()))
    im = [row for _, rows in tables.values() for row in rows]
    (args.folder / 'im.tsv').write_bytes(tsv(('code', 'title', 'desc'), im))
    if args.database:
        store(args.database, tables)


if __name__ == '__main__':
    main()
