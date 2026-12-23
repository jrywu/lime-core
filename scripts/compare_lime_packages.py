# Purpose: compare the new LIME packages with the present ones: values, lost codes, and the results of the search.
#   The search is the query of getMappingByCode() in LIME 6.1.38 for Android, with learning on and no learned word.
# Use: python scripts/compare_lime_packages.py <folder of the new packages> <folder of the present packages> [<report file>]
#   The present folder must contain cj.zip, cj5.zip, phonetic.zip, phoneticcomplete.zip, cjhk.zip, and the big5 files.
import random
import re
import sqlite3
import sys
import tempfile
import zipfile
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import build_cangjie_tables as cangjie
import build_phonetic_tables as phonetic

PAIRS = [('cj3plus', 'cj'), ('cj3plus', 'cjhk'), ('cj3plus-full', 'cj'), ('cj3plus-big5', 'cjbig5'), ('cj3plus-hkscs', 'cjhk'), ('cj5plus', 'cj5'), ('cj5plus-full', 'cj5'),
         ('phonetic-ov', 'phonetic'), ('phonetic-ov-full', 'phonetic'), ('phonetic-ov-big5', 'phoneticbig5'),
         ('phoneticcomplete-mcb', 'phoneticcomplete'), ('phoneticcomplete-mcb-frequency', 'phoneticcomplete'),
         ('phoneticcomplete-mcb-full', 'phoneticcomplete'), ('phoneticcomplete-mcb-big5', 'phoneticcompletebig5')]
SAMPLE = 1500
KEYS = ('5j', '56j4', 'su3cl3', 'sucl', 'sc', '1u4', 'ji3', 'a83')


def search(db, table, code, limit=15):
    """The words that released LIME shows for a code, without repeated words."""
    column, typed = 'code', code
    if table == 'phonetic':
        if re.search(r'.[3467 ]', code):
            if re.search(r'.[3467 ].', code) or len(code) > 4:
                code = re.sub('[3467 ]', '', code)
        else:
            column = 'code3r'
        code = code.strip()
    if not code:
        raise ValueError(typed)
    size = len(code)
    prefixes = [code[:i] for i in range(1, min(size, 6) if size > 5 else size)]
    where = ' or '.join([f'{column}=?'] * len(prefixes) + [f'({column}>=? and {column}<?)'])
    rows = db.execute(
        f'SELECT word, {column}=? AS exactmatch FROM {table} WHERE word IS NOT NULL AND ({where}) '
        f'ORDER BY exactmatch DESC, length({column})>=? DESC, (exactmatch=1 AND (score>0 OR basescore>0) AND length(word)=1) DESC, '
        f'score DESC, basescore DESC, (length({column})<=?)*length({column}) DESC, _id LIMIT ?',
        (code, *prefixes, code, code[:-1] + chr(ord(code[-1]) + 1), size, min(size, 5), limit)).fetchall()
    return list(dict.fromkeys(word for word, _ in rows))


def table_of(db):
    return next(name for name, in db.execute("SELECT name FROM sqlite_master WHERE type='table'") if name in ('cj', 'cj5', 'phonetic'))


def common_phrases(amount=200):
    """The most common phrases of two or more characters, with their first reading in McBopomofo."""
    keys, _ = phonetic.keys_and_characters()
    count, readings = cangjie.counts(), {}
    for line in cangjie.read(*phonetic.PHRASES).splitlines():
        word, *found = line.split()
        if len(word) in (2, 3, 4):
            readings.setdefault(word, [''.join(keys[symbol] for symbol in reading) for reading in found])
    words = sorted(readings, key=lambda word: (-count.get(word, 0), word))[:amount]
    return {word: readings[word] for word in words}


def compare(job):
    new_path, old_path = job
    with tempfile.TemporaryDirectory() as folder:
        databases = []
        for i, path in enumerate((new_path, old_path)):
            with zipfile.ZipFile(path) as archive:
                name, = archive.namelist()
                Path(folder, f'{i}.db').write_bytes(archive.read(name))
            databases.append(sqlite3.connect(Path(folder, f'{i}.db')))
        try:
            return report(new_path.stem, old_path.stem, *databases)
        finally:
            for db in databases:
                db.close()


def report(name, old_name, new, old):
    table = table_of(new)
    if table_of(old) != table:
        raise ValueError(f'{name} and {old_name} have different tables')
    lines = [f'## {name} compared with {old_name}']
    query = f'SELECT code,word,basescore FROM {table} WHERE code IS NOT NULL AND word IS NOT NULL ORDER BY _id'
    new_rows, old_rows = new.execute(query).fetchall(), old.execute(query).fetchall()
    new_values, old_values = ({word: value or 0 for _, word, value in rows} for rows in (new_rows, old_rows))
    # A new reading of a present character can have another value, so the comparison uses the pairs of code and word.
    pairs = {(code, word): value or 0 for code, word, value in new_rows}
    changed = {word for code, word, value in old_rows if pairs.get((code, word), value or 0) != (value or 0)}
    lines.append(f'rows {len(new_rows)} (present {len(old_rows)}), words {len(new_values)} (present {len(old_values)})')
    lines.append(f'present characters with another value: {sum(len(word) == 1 for word in changed)}, phrases: {sum(len(word) > 1 for word in changed)}')
    lost_words = [word for word in old_values if word not in new_values]
    single = [word for word in lost_words if len(word) == 1]
    lines.append(f'missing characters {len(single)}, with a frequency {sum(old_values[word] > 0 for word in single)}: {" ".join(single[:120])}')
    lines.append(f'missing phrases {len(lost_words) - len(single)}')
    lost = {(code, word) for code, word, _ in old_rows if len(word) == 1} - {(code, word) for code, word, _ in new_rows}
    top = sorted(lost, key=lambda pair: (-old_values[pair[1]], pair))[:60]
    lines.append(f'lost codes of characters {len(lost)}, with a frequency {sum(old_values[word] > 0 for _, word in lost)}: '
                 + ' '.join(word + code for code, word in top))
    codes = sorted({code for code, word, _ in old_rows if code.isascii() and code.strip('3467')})
    random.seed(1)
    sample = random.sample(codes, min(SAMPLE, len(codes)))
    first = five = 0
    examples = []
    for code in sample:
        before, after = search(old, table, code), search(new, table, code)
        if before[:1] != after[:1]:
            first += 1
            examples.append(f'{code}:{"".join(before[:1])}→{"".join(after[:1])}')
        five += before[:5] != after[:5]
    lines.append(f'of {len(sample)} present codes: another first candidate {first}, other first five {five}: {" ".join(examples[:30])}')
    if table == 'phonetic':
        for keys in KEYS:
            lines.append(f'{keys}: {" ".join(search(old, table, keys)[:8])} → {" ".join(search(new, table, keys)[:8])}')
        for title, make in (('all keys with tones', ''.join), ('all keys without tones', lambda codes: re.sub('[3467]', '', ''.join(codes))),
                            ('first keys', lambda codes: ''.join(code[0] for code in codes))):
            places = {'present': [], 'new': []}
            for word, readings in common_phrases().items():
                for key, db in (('present', old), ('new', new)):
                    found = search(db, table, make(readings))
                    places[key].append(found.index(word) + 1 if word in found else 0)
            lines.append(f'200 common phrases, {title}: ' + ', '.join(
                f'{key} first {sum(p == 1 for p in found)}, first five {sum(1 <= p <= 5 for p in found)}, first list {sum(p > 0 for p in found)}'
                for key, found in places.items()))
    return '\n'.join(lines)


def main():
    sys.stdout.reconfigure(encoding='utf-8')
    new, old = Path(sys.argv[1]), Path(sys.argv[2])
    with ProcessPoolExecutor(6) as pool:
        text = '\n\n'.join(pool.map(compare, [(new / f'{a}.limedb', old / f'{b}.zip') for a, b in PAIRS])) + '\n'
    if len(sys.argv) > 3:
        Path(sys.argv[3]).write_text(text, 'utf-8')
    print(text)


if __name__ == '__main__':
    main()
