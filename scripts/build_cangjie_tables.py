# Purpose: make the rows of the LIME tables cj (version 3) and cj5 (version 5) from the files in data/.
#   DIME and LIME use these rows. The same input gives the same output, byte for byte.
# Use: python scripts/build_cangjie_tables.py <output folder> [--set small|big5|hkscs] [--database <file>]
#   The folder gets cj.tsv, cj5.tsv, and im.tsv. An empty field is NULL.
#   --set small keeps the first Unicode plane and the characters of HKSCS. big5 and hkscs keep the characters of these
#   standards. The default is the full set.
#   --database also writes the rows into a SQLite file. It creates missing tables and refuses filled ones.
# data/README.md explains the sources, the rules, and the scale of basescore.
import argparse
import functools
import hashlib
import re
import sqlite3
import sys
from pathlib import Path

DATA = Path(__file__).resolve().parent.parent / 'data'
# Increase this number after a change of the rules, the counts, or the additional codes.
RULES = 5
COUNTS = ('mcbopomofo/phrase.occ', '00984578d38b756fa85a7129c545d88dbe5c7ab4f3ae6b1d86cc6722ae2c83cc')
OLD_CODES = 'old_cangjie_codes.tsv'
COMPONENTS = ('babelstone/IDS.TXT', 'cc2a0a97e6a51ed6ebe59870ef2af66e83f3c3c27387d79b4441bb2d791d78b1')
# Other forms of the codes of cj: the components, the letters in the source, and the other letters.
# data/README.md gives the page for each rule.
OTHER_FORMS = [
    ('今令倉食', re.compile('oi'), 'om'),
    ('虫', re.compile('lmi'), 'li'),
    ('鸟乌', re.compile('p[yv]s?m'), 'hsm'),
    ('鸟乌', re.compile('pm'), 'hm'),
    ('廴', re.compile('^nnk$|nk'), 'ne'),
    ('瓜', re.compile('hvi?o'), 'hio'),
    ('禺', re.compile('wlbi?'), 'wib'),
]
# A character with a derived code comes before the characters with this standard code only if its value is at least
# FREQUENT and at least TIMES the highest value of these characters.
FREQUENT, TIMES = 100, 10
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


def in_standard(name):
    def test(word):
        try:
            word.encode(name)
        except UnicodeEncodeError:
            return False
        return True
    return test


# The codecs of Python supply the lists of Big5 and HKSCS-2004. The codec of HKSCS also contains Big5.
in_big5, in_hkscs = in_standard('big5'), in_standard('big5hkscs')
SETS = {  # FILTER C-05
    'full': lambda word: True,
    'small': lambda word: ord(word) < 0x10000 or in_hkscs(word),
    'big5': in_big5,
    'hkscs': in_hkscs,
}


@functools.cache
def big5_level(word):
    """1: common Big5 characters. 2: less common Big5 characters. 3: all other characters."""
    try:
        code = int.from_bytes(word.encode('big5'), 'big')
    except UnicodeEncodeError:
        return 3
    return 3 if code < 0xA440 else 1 if code <= 0xC67E else 2


@functools.cache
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


@functools.cache
def components():
    """The parts of each character, from all its descriptions. A part can have its own description."""
    parts = {}
    for line in read(*COMPONENTS).lstrip('\ufeff').splitlines():
        if line[:2] == 'U+':
            _, word, *descriptions = line.split('\t')
            # A description has the form ^⿰氵某$(GT). The letters are regions.
            text = ''.join(d[1:].split('$')[0] for d in descriptions if d[0] == '^')
            parts[word] = {part for part in re.sub(r'\{\d+\}', '', text) if not '\u2ff0' <= part <= '\u2fff'}
    result = {}

    def collect(word):
        if word not in result:
            result[word] = {word}
            result[word] = {word}.union(*(collect(part) for part in parts.get(word, ()) if part != word))
        return result[word]

    for word in parts:
        collect(word)
    return result


def other_forms(pairs):
    """The codes that follow from the rules in OTHER_FORMS. A code can need two rules."""
    result = set()
    for code, word in pairs:
        parts = components().get(word, {word})
        rules = [rule for rule in OTHER_FORMS if parts & set(rule[0])]
        forms = {code} if rules and code[0] not in 'xz' and 'z' not in code else set()
        for _, letters, other in rules:
            for form in list(forms):
                for match in letters.finditer(form):
                    # The first letters OI can be the radical 飠. This radical keeps its code.
                    if letters.pattern == 'oi' and match.start() == 0 and '飠' in parts:
                        continue
                    forms.add(form[:match.start()] + other + form[match.end():])
        result.update((form, word) for form in forms)
    return result - set(pairs)


def build(table, characters='full', value=None, symbols=False, more=frozenset()):
    """Return the sorted rows and a report with the number of rows for each rule.

    value(word) gives basescore for another scale. Then a derived code has the same value as the other codes.
    symbols=True keeps the symbols that have a code with z first.
    more: characters outside the set that also keep their codes, without the codes that start with z."""
    source = list(source_pairs(table))
    pairs = set(source)
    report = {'source rows': len(source), 'duplicate rows': len(source) - len(pairs)}

    def remove(name, unwanted):
        before = len(pairs)
        pairs.difference_update([pair for pair in pairs if unwanted(*pair)])
        report[name] = before - len(pairs)

    remove('private-use characters', lambda code, word: private(word))  # FILTER C-07
    remove('codes that start with z', lambda code, word: code[0] == 'z' and not (symbols and block(word) == len(BLOCKS)))  # FILTER C-01
    # A few rare characters have only a code with a z inside. Keep such a code only for them.
    without_z = {word for code, word in pairs if 'z' not in code}
    remove('second codes with a z inside', lambda code, word: 'z' in code[1:] and code[0] != 'z' and word in without_z)  # FILTER C-02
    if table == 'cj5':
        # An x code repeats a plain code for a character that shares it with another character.
        # It has at most five letters, so it can contain only the start of the plain code.
        plain = {}
        for code, word in pairs:
            if code[0] != 'x':
                plain.setdefault(word, []).append(code)
        remove('x codes', lambda code, word: code[0] == 'x'  # FILTER C-03
               and any(c.startswith(code.lstrip('x')) for c in plain.get(word, [])))
    before = len(pairs)
    old = set(old_codes(table)) - pairs
    pairs.update(old)
    report['additional codes'] = len(pairs) - before
    derived = other_forms(set(source) & pairs) - pairs if table == 'cj' else set()
    pairs.update(derived)
    report['other forms of codes'] = len(derived)
    count = counts()
    values = {(code, word): value(word) if value else basescore(word, count.get(word, 0)) for code, word in pairs}
    if not value:
        standard = {}
        for code, word in pairs - derived:
            standard.setdefault(code, []).append(values[code, word])
        for pair in derived:
            others = standard.get(pair[0])
            if others and values[pair] < max(FREQUENT, TIMES * max(others)):
                values[pair] = min(values[pair], *others)
    if characters != 'full':
        remove(f'characters outside the set {characters}', lambda code, word: not SETS[characters](word) and (word not in more or code[0] == 'z'))
    report['rows'] = len(pairs)

    def order(pair):
        code, word = pair
        # For equal values and the same Big5 level, an additional code comes after the codes of the source.
        # A derived code is in the last part of the table, so it comes after all other codes of its character.
        return pair in derived, code, -values[pair], big5_level(word), pair in old, block(word), ord(word)

    rows = [(code, None, word, None, 0, values[code, word]) for code, word in sorted(pairs, key=order)]
    return rows, report


def metadata(table, amount, characters='full', rules=RULES):
    """The rows for the LIME table im: code, title, desc."""
    info = TABLES[table]
    values = {
        'version': f'lime-core-{table}{"" if characters == "full" else "-" + characters}-{rules}-{info["commit"][:10]}',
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
    parser.add_argument('--set', choices=tuple(SETS), default='full')
    parser.add_argument('--database', type=Path)
    args = parser.parse_args()
    sys.stdout.reconfigure(encoding='utf-8')
    args.folder.mkdir(parents=True, exist_ok=True)
    tables = {}
    for table in TABLES:
        rows, report = build(table, args.set)
        tables[table] = rows, metadata(table, len(rows), args.set)
        content = tsv(COLUMNS, rows)
        (args.folder / f'{table}.tsv').write_bytes(content)
        print(table, hashlib.sha256(content).hexdigest(), ', '.join(f'{k}: {v}' for k, v in report.items()))
    im = [row for _, rows in tables.values() for row in rows]
    (args.folder / 'im.tsv').write_bytes(tsv(('code', 'title', 'desc'), im))
    if args.database:
        store(args.database, tables)


if __name__ == '__main__':
    main()
