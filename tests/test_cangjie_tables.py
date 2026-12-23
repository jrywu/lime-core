# Purpose: test the rows of the tables cj and cj5, their order, and the license texts.
# Use: python tests/test_cangjie_tables.py
import hashlib
import re
import sqlite3
import subprocess
import sys
import tempfile
import unittest
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(ROOT / 'scripts'))
import build_cangjie_tables as cangjie

# Change these values and RULES together. Both products must get the same rows.
OUTPUT = {
    'cj': 'f418cc0efa1de45b464d4a8f03e7c2eb15719a3da0fd21b301f0c6cb993f51e5',
    'cj5': 'b50f046014c4ba34ff616a2d07fdfe9db9b1ae04556e2b1ac0e035192122b6f9',
}
SMALL_OUTPUT = {
    'cj': '74cbce8f1096df60f368d9d4509c9ab9a9af6b093c4aeb774818994e4396e597',
    'cj5': 'e3d396221870f6eae2474dad7a4dc5467018943132d27bf343ec3d31be7fbd38',
}
CHARACTERS = {
    'Basic': 20992, 'Extension A': 6592, 'Extension B': 42720, 'Extension C': 4160, 'Extension D': 222,
    'Extension E': 5774, 'Extension F': 7473, 'Extension G': 4939, 'Extension H': 4192, 'Extension I': 622,
    'Extension J': 4298, 'Compatibility': 12, 'Symbols and other': 154,
}
LICENSES = {
    'cangjie3-plus/LICENSE': ('4a8820e0f68cc6fa95586fd211172cc20d6de23a5e44fb451ed67563444f8461',
                              'Copyright (c) 2025 朱邦復（發明）/倉頡之友·馬來西亞（修訂）/倉頡三代補完計劃（修訂）'),
    'cangjie5/LICENSE': ('cf2746abe0b37ba14fb0e735eb868d418e4d335b9040887f579da958f95ffa77',
                         'Copyright (c) 2025 朱邦復（發明）/倉頡之友·馬來西亞（修訂）/倉頡五代補完計劃（修訂）'),
    'mcbopomofo/LICENSE.txt': ('72ed32193b0c629def66df63791b2fb125946b593a3251380e6b949488f47b72',
                               'Copyright (c) 2011-2026 Mengjuei Hsieh et al.'),
}
# The same codes in both versions, and the characters with a different code.
CODES = ('日a 月b 金c 木d 水e 火f 土g 人o 大k 我hqi 的hapi 是amyo 不mf 在klg 有kb 國wirm 電mbwu 門an 風hnhli '
         '車jwj 將vmbdi 黃tmlc 難toog 今oin').split()
DIFFERENT = {'cj': '面mwyl 應igp 非lmyyy 作ohs 昨ahs 產yhhqm 產ykmhm'.split(),
             'cj5': '面mwsl 應iogp 非lmsy 作oos 昨aos 產ykmhm'.split()}
# The first characters of a code, in order. The characters of onl, ahhaf, and atc have no count.
ORDER = {
    'a': '日曰', 'su': '已己㔾𫧋', 'mnp': '死恐㤠', 'mrno': '歌砍㰤', 'yrbu': '亮毫䯩', 'no': '久欠飞', 'kn': '九夷𡗝',
    'yck': '交奕𫰁', 'oj': '什午仐𠓝', 'okr': '知佑', 'wd': '果困𤱃', 'ab': '明冐', 'r': '口', 'oin': '今𰀿',
    'tmlc': '黃', 'jmso': '家', 'onl': '伄氕㲴𠇁', 'ahhaf': '鶍𪃌', 'atc': '显晎𮲡', 'i': '戈丶',
}
# Codes with an additional code of cj. For equal values it comes after the codes of the source.
ORDER_CJ = {'hgi': '丟丢', 'cl': '丫鈡𠔈钟', 'cta': '錯错', 'ls': '冂㐄门'}


def text(path):
    return (ROOT / path).read_text('utf-8-sig')


class CangjieTables(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tables = {table: cangjie.build(table) for table in cangjie.TABLES}

    def test_counts(self):
        reports = {table: list(report.values()) for table, (_, report) in self.tables.items()}
        self.assertEqual(reports, {'cj': [116455, 0, 0, 497, 2, 166, 116122], 'cj5': [132441, 0, 0, 1496, 1, 18716, 14, 112242]})
        for table, (rows, _) in self.tables.items():
            found = Counter(cangjie.block_name(word) for word in {row[2] for row in rows})
            self.assertEqual(found, {**CHARACTERS, 'Extension D': 222 if table == 'cj' else 223})

    def test_values(self):
        for rows, _ in self.tables.values():
            self.assertEqual(len({(row[0], row[2]) for row in rows}), len(rows))
            for code, code3r, word, related, score, basescore in rows:
                self.assertRegex(code, r'\A[a-y][a-z]{0,4}\Z')
                self.assertEqual((len(word), word.isspace(), cangjie.private(word)), (1, False, False))
                self.assertEqual((code3r, related, score, type(basescore)), (None, None, 0, int))
                self.assertGreaterEqual(basescore, 0)

    def test_z_inside(self):
        for table, amount in (('cj', 25), ('cj5', 25)):
            rows = self.tables[table][0]
            words = [row[2] for row in rows if 'z' in row[0]]
            self.assertEqual(len(words), amount)
            self.assertEqual({row[2] for row in rows if 'z' not in row[0]} & set(words), set())

    def test_small_set(self):
        for table, amount in (('cj', 35219), ('cj5', 33244)):
            rows, _ = cangjie.build(table, 'small')
            self.assertEqual(len(rows), amount)
            self.assertEqual(hashlib.sha256(cangjie.tsv(cangjie.COLUMNS, rows)).hexdigest(), SMALL_OUTPUT[table])
            self.assertEqual(rows, [row for row in self.tables[table][0] if cangjie.SETS['small'](row[2])])
        self.assertEqual([cangjie.SETS['small'](word) for word in '我资㔾𠝹𠄏'], [True, True, True, True, False])
        self.assertEqual(cangjie.metadata('cj', 1, 'small')[0][2], 'lime-core-cj-small-3-41ff4f3dcd')

    def test_known_codes(self):
        for table, (rows, _) in self.tables.items():
            pairs = {row[2] + row[0] for row in rows}
            self.assertEqual([pair for pair in CODES + DIFFERENT[table] if pair not in pairs], [])
        pairs = {row[2] + row[0] for row in self.tables['cj5'][0]}
        self.assertTrue(pairs.isdisjoint({'面mwyl', '已xsu', '劇xyoln', '誤xyrrv'}))
        self.assertEqual([pair for pair in pairs if pair[1] == 'x'], ['〇xxxxx'])

    def test_order(self):
        self.assertEqual(len(ORDER), 20)
        for table, (rows, _) in self.tables.items():
            words = {}
            for row in rows:
                words.setdefault(row[0], []).append(row[2])
            for code, first in {**ORDER, **(ORDER_CJ if table == 'cj' else {})}.items():
                self.assertEqual(''.join(words[code][:len(first)]), first, (table, code))
            # LIME and DIME sort by these columns. The result must be the order of the rows.
            self.assertEqual(rows, sorted(rows, key=lambda row: (row[0], -row[4], -row[5])))

    def test_scale(self):
        score = {row[2]: row[5] for row in self.tables['cj'][0]}
        self.assertEqual([score[word] for word in '的我一戈冧㔾'], [615176, 137358, score['一'], 363, 0, 0])
        self.assertTrue(all((value == 1) <= (cangjie.big5_level(word) < 3) for word, value in score.items()))

    def test_old_codes(self):
        lines = text('data/old_cangjie_codes.tsv').splitlines()
        self.assertEqual((lines[0], len(lines)), ('table\tword\tcode\tsource', 181))
        self.assertIn('cj\t们\tols\tlibcangjie 1.4.0 data/table.txt, column 12', lines)
        self.assertIn('cj\t產\tyhhqm\tlibcangjie 1.4.0 data/table.txt, column 12', lines)
        self.assertTrue(all(re.fullmatch(r'cj5?\t.\t[a-wy][a-z]*\tlibcangjie 1\.4\.0 .+', line) for line in lines[1:]))

    def test_same_output(self):
        for table, (rows, _) in self.tables.items():
            self.assertEqual(hashlib.sha256(cangjie.tsv(cangjie.COLUMNS, rows)).hexdigest(), OUTPUT[table])
        with tempfile.TemporaryDirectory() as folder:
            results = []
            for name in ('first', 'second'):
                path = Path(folder, name)
                command = [sys.executable, '-B', ROOT / 'scripts/build_cangjie_tables.py', path, '--database', path / 'lime.db']
                path.mkdir()
                subprocess.run(command, check=True, stdout=subprocess.DEVNULL)
                results.append({file.name: file.read_bytes() for file in path.iterdir()})
            self.assertEqual(results[0], results[1])
            self.assertEqual(sorted(results[0]), ['cj.tsv', 'cj5.tsv', 'im.tsv', 'lime.db'])
            db = sqlite3.connect(Path(folder, 'first', 'lime.db'))
            for table, (rows, _) in self.tables.items():
                stored = db.execute(f'SELECT code,code3r,word,related,score,basescore FROM {table} ORDER BY _id').fetchall()
                self.assertEqual(stored, rows)
            names = db.execute("SELECT code,desc FROM im WHERE title='name' ORDER BY code").fetchall()
            self.assertEqual(names, [('cj', '倉頡三代'), ('cj5', '倉頡五代')])
            versions = db.execute("SELECT desc FROM im WHERE title='version' ORDER BY code").fetchall()
            self.assertEqual(versions, [('lime-core-cj-3-41ff4f3dcd',), ('lime-core-cj5-3-c9b64e7795',)])
            self.assertEqual(db.execute("SELECT count(*) FROM im WHERE title='source' AND desc LIKE '%(MIT)%'").fetchone(), (2,))
            db.close()

    def test_licenses(self):
        documents = [text(name) for name in ('THIRD_PARTY_NOTICES.md', 'data/NOTICE.txt')]
        for name, (sha256, copyright_line) in LICENSES.items():
            data = (ROOT / 'data' / name).read_bytes()
            self.assertEqual(hashlib.sha256(data).hexdigest(), sha256)
            license_text = data.decode('utf-8').strip('\n')
            self.assertIn(copyright_line, license_text)
            for document in documents:
                self.assertIn(license_text, document)
            self.assertIn(sha256, text('data/README.md'))
        for info in cangjie.TABLES.values():
            self.assertIn(info['sha256'], text('data/README.md'))
            self.assertIn(info['commit'], text('data/README.md'))


if __name__ == '__main__':
    unittest.main()
