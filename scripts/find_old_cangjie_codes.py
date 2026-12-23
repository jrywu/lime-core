# Purpose: find the codes of the old LIME tables that the new tables cj and cj5 do not have.
#   It writes data/old_cangjie_codes.tsv with lost codes that libcangjie (public domain) also has.
#   The character must be common, or it must have a frequency (a basescore above 0) in the old LIME table.
#   It writes data/cj_punctuation.tsv with the short codes of the punctuation marks from libcangjie. Only the LIME packages use it.
#   It prints all lost codes of the common characters, and the number of all lost codes. The old LIME tables have no stated source, so no other code is copied from them.
# Use: python -I scripts/find_old_cangjie_codes.py <cj.db> <cj5.db> <libcangjie table.txt> <Properties.zip> <MapingTables.zip>
#   cj.db and cj5.db: from the LIME table packages. The two ZIP files: from CNS11643. They give the 10,576 common characters.
import sqlite3
import string
import sys
import zipfile
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import build_cangjie_tables as cangjie

COMMON = {'常用國字標準字體表(《CNS 11643》96年公布)', '次常用字國字標準字體表(《CNS 11643》96年公布)'}


def common_characters(properties, mapping):
    def lines(path, part):
        with zipfile.ZipFile(path) as archive:
            for name in archive.namelist():
                if part in name and name.endswith('.txt'):
                    yield from (line.split('\t') for line in archive.read(name).decode('utf-8-sig').splitlines())

    unicode = {fields[0]: chr(int(fields[1], 16)) for fields in lines(mapping, 'Unicode') if len(fields) > 1}
    return {unicode[f[0]] for f in lines(properties, 'CNS_source') if len(f) > 1 and f[1] in COMMON and f[0] in unicode}


def main():
    sys.stdout.reconfigure(encoding='utf-8')
    old_files, library, (properties, mapping) = sys.argv[1:3], sys.argv[3], sys.argv[4:6]
    common = common_characters(properties, mapping)
    count = cangjie.counts()
    print('common characters', len(common))
    known = {'cj': set(), 'cj5': set()}
    marks = []
    for line in Path(library).read_text('utf-8').splitlines():
        fields = line.split(' ')
        if len(fields) == 15:
            for table, codes in zip(known, fields[11:13]):
                known[table].update((code, fields[0]) for code in codes.split(','))
            if fields[13] in string.punctuation:
                marks.append((fields[13], -int(fields[14]), fields[0]))
    lines = ['code\tword\tsource'] + [f'{code}\t{word}\tlibcangjie 1.4.0 data/table.txt, column 14' for code, _, word in sorted(marks)]
    (cangjie.DATA / 'cj_punctuation.tsv').write_bytes(('\ufeff' + '\n'.join(lines) + '\n').encode('utf-8'))
    result = ['table\tword\tcode\tsource']
    cangjie.old_codes = lambda table: ()  # Compare with the source tables only.
    for table, path in zip(known, old_files):
        db = sqlite3.connect(f'{Path(path).resolve().as_uri()}?mode=ro', uri=True)
        old = set(db.execute(f'SELECT code,word FROM {table} WHERE code IS NOT NULL AND length(word)=1'))
        new = {(row[0], row[2]) for row in cangjie.build(table)[0]}
        value = dict(db.execute(f'SELECT word,max(basescore) FROM {table} WHERE code IS NOT NULL AND length(word)=1 GROUP BY word'))
        lost = sorted(((c, w) for c, w in old - new if w in common), key=lambda p: (-count.get(p[1], 0), p[1], p[0]))
        frequent = sorted(((c, w) for c, w in old - new if w not in common and value[w] > 0),
                          key=lambda p: (-value[p[1]], p[1], p[0]))
        added = [(c, w) for c, w in lost + frequent if (c, w) in known[table] and c[0] not in 'xz']
        column = 12 if table == 'cj' else 13
        result += [f'{table}\t{w}\t{c}\tlibcangjie 1.4.0 data/table.txt, column {column}' for c, w in added]
        left = [pair for pair in lost if pair not in added]
        complete = old - new - set(added)
        kept, found = {w for _, w in old & (new | set(added))}, {w for _, w in new}
        nothing = {w for _, w in old if w in found} - kept
        print(f'\n{table}: {len(complete)} lost codes of all characters after the addition, '
              f'{sum(value[w] > 0 for _, w in complete)} of characters with a frequency')
        print(f'{len(nothing)} characters have only new codes, {sum(value[w] > 0 for w in nothing)} with a frequency')
        print(f'{table}: {len(lost)} lost codes of {len({w for _, w in lost})} common characters')
        print(f'{len(added)} added, {sum(w in common for _, w in added)} of common characters')
        for title, part in (('added', added), ('lost, x or z code', [p for p in left if p[0][0] in 'xz']),
                            ('lost, other', [p for p in left if p[0][0] not in 'xz'])):
            print(f'{title} ({len(part)}):', ' '.join(f'{w} {c}' for c, w in part))
        words = {w for _, w in lost} - {w for c, w in old & (new | set(added))}
        print(f'no old code remains ({len(words)}):', ' '.join(sorted(words)))
    (cangjie.DATA / cangjie.OLD_CODES).write_bytes(('\ufeff' + '\n'.join(result) + '\n').encode('utf-8'))


if __name__ == '__main__':
    main()
