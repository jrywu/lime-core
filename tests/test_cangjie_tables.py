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
    'cj': '93b371e37f52636c30b8cf89cd5e3fedb62e30c47548e11181164eb6fc4d7dd3',
    'cj5': '3530b0e7349279e921967fa0e3dbbe111ec7e9939ab52c35e9ad0edceea22aae',
}
# The rows of cj5 before the repeated x codes. They are the complete table of version 6.
PLAIN_CJ5 = '65453224b5851748e2bc532c88ec8913b27be56f473165db6573432e7603cd47'
SMALL_OUTPUT = {
    'cj': '0a68057f9c917ca78a21769b0acd0042baec81d7f6c937b9039e08fd4ec12edb',
    'cj5': '5a3449410a525761e0279eb15dd7f37f540e4fccebfd1997b67d8800047f0d7f',
}
CHARACTERS = {
    'Basic': 20992, 'Extension A': 6592, 'Extension B': 42720, 'Extension C': 4160,
    'Extension E': 5774, 'Extension F': 7473, 'Extension G': 4939, 'Extension H': 4192, 'Extension I': 622,
    'Extension J': 4298,
}
OTHER_CHARACTERS = {
    'cj': {'Extension D': 222, 'Compatibility': 12, 'Symbols and other': 548},
    'cj5': {'Extension D': 223, 'Compatibility': 472, 'Compatibility supplement': 542, 'Symbols and other': 603},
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
        self.assertEqual(reports, {'cj': [116455, 0, 166, 1822, 118443], 'cj5': [132441, 0, 18716, 14, 0, 132455]})
        for table, (rows, _) in self.tables.items():
            found = Counter(cangjie.block_name(word) for word in {row[2] for row in rows})
            self.assertEqual(found, {**CHARACTERS, **OTHER_CHARACTERS[table]})

    def test_values(self):
        for table, (rows, _) in self.tables.items():
            self.assertEqual(len({(row[0], row[2]) for row in rows}), len(rows))
            for code, code3r, word, related, score, basescore in rows:
                self.assertRegex(code, r'\A[a-z]{1,5}\Z')
                self.assertEqual((len(word), word.isspace(), cangjie.private(word)), (1, word == '\u3000', False))
                self.assertEqual((code3r, related, score, type(basescore)), (None, None, 0, int))
                self.assertGreaterEqual(basescore, cangjie.ADDED if table == 'cj5' and code[0] == 'x' else 0)

    def test_codes_with_z(self):
        # Each code with a z of the source is in the table one time.
        for table, first, inside in (('cj', 497, 27), ('cj5', 1496, 28)):
            pairs = [(row[0], row[2]) for row in self.tables[table][0] if 'z' in row[0]]
            self.assertEqual(sorted(pairs), sorted(pair for pair in cangjie.source_pairs(table) if 'z' in pair[0]))
            self.assertEqual((sum(code[0] == 'z' for code, _ in pairs), sum(code[0] != 'z' for code, _ in pairs)), (first, inside))
            self.assertLessEqual({('viyuz', '𢇖'), ('zxaa', '\u3000')}, set(pairs))

    def test_small_set(self):
        for table, amount in (('cj', 36329), ('cj5', 37179)):
            rows, _ = cangjie.build(table, 'small')
            self.assertEqual(len(rows), amount)
            self.assertEqual(hashlib.sha256(cangjie.tsv(cangjie.COLUMNS, rows)).hexdigest(), SMALL_OUTPUT[table])
            self.assertEqual(rows, [row for row in self.tables[table][0] if cangjie.SETS['small'](row[2])])
        self.assertEqual([cangjie.SETS['small'](word) for word in '我资㔾𠝹𠄏'], [True, True, True, True, False])
        self.assertEqual(cangjie.metadata('cj', 1, 'small')[0][2], 'lime-core-cj-small-6-41ff4f3dcd')

    def test_known_codes(self):
        for table, (rows, _) in self.tables.items():
            pairs = {row[2] + row[0] for row in rows}
            self.assertEqual([pair for pair in CODES + DIFFERENT[table] if pair not in pairs], [])
        pairs = {row[2] + row[0] for row in self.tables['cj5'][0]}
        self.assertNotIn('面mwyl', pairs)
        self.assertLessEqual({'已xsu', '劇xyoln', '〇xxxxx'}, pairs)

    def test_repeated_x_codes(self):
        # The repeated x codes are the last rows, and the other rows have the same order as without them.
        rows, report = self.tables['cj5']
        amount = report['x codes at the end']
        self.assertEqual({row[5] for row in rows[-amount:]}, {cangjie.ADDED})
        self.assertEqual([row for row in rows[:-amount] if row[0][0] == 'x' or row[5] < 0], [('xxxxx', None, '〇', None, 0, 9)])
        self.assertEqual(hashlib.sha256(cangjie.tsv(cangjie.COLUMNS, rows[:-amount])).hexdigest(), PLAIN_CJ5)
        plain = {row[2] for row in rows[:-amount]}
        self.assertLessEqual({row[2] for row in rows[-amount:]}, plain)
        self.assertEqual(cangjie.metadata('cj5', 1)[0][2], 'lime-core-cj5-7-c9b64e7795')

    def test_order(self):
        self.assertEqual(len(ORDER), 20)
        for table, (rows, _) in self.tables.items():
            words = {}
            for row in rows:
                words.setdefault(row[0], []).append((row[2], row[5]))
            words = {code: sorted(found, key=lambda pair: -pair[1]) for code, found in words.items()}
            words = {code: [word for word, _ in found] for code, found in words.items()}
            for code, first in {**ORDER, **(ORDER_CJ if table == 'cj' else {})}.items():
                self.assertEqual(''.join(words[code][:len(first)]), first, (table, code))
            # The other forms of codes and the repeated x codes are the last part. Each part has the order of the candidates.
            report = self.tables[table][1]
            main = len(rows) - report['other forms of codes'] - report.get('x codes at the end', 0)
            for part in (rows[:main], rows[main:]):
                self.assertEqual(part, sorted(part, key=lambda row: (row[0], -row[4], -row[5])))

    def test_other_forms(self):
        rows, report = self.tables['cj']
        main = len(rows) - report['other forms of codes']
        standard, other = ({(row[0], row[2]) for row in part} for part in (rows[:main], rows[main:]))
        derived = '今omn 令omni 倉omar 食omav 貪omnc 虫li 蛋noli 瓜hio 孤ndhio 禺wib 萬twib 廴ne 建nelq 延nehym 鸟hsm 乌hsm 鸣rhsm 鸵hmjp'.split()
        self.assertEqual([pair for pair in derived if (pair[1:], pair[0]) not in other], [])
        # The radical 飠 keeps its code. There is no public rule for the last three codes, and 幾 vio is an error.
        for pair in '𩚕omoin 育pib 華tmtq 沒epe 幾vio'.split():
            self.assertNotIn((pair[1:], pair[0]), standard | other)
        self.assertTrue({word for _, word in other} <= {word for _, word in standard})
        self.assertEqual(cangjie.other_forms({('oin', '今'), ('nnk', '廴'), ('dd', '林'), ('xoin', '今')}), {('omn', '今'), ('ne', '廴')})
        # A derived code comes first only if its character is clearly more frequent.
        first, value = {}, {}
        for code, _, word, _, _, basescore in rows:
            value[code, word] = basescore
            if code not in first or basescore > value[code, first[code]]:
                first[code] = word
        self.assertEqual([first[code] for code in ('omn', 'omni', 'nelq', 'oomi', 'vmomr', 'domi', 'mgomn', 'qomr')], list('今令建伶给桧瑜捨'))
        self.assertEqual((value['omn', '今'], value['mgomn', '琴'], value['vmomr', '牄']), (value['oin', '今'], 0, 0))
        # 㽂 has this code in the source, so it comes first for equal values.
        equal = [row[2] for row in cangjie.build('cj', 'small', lambda word: 0)[0] if row[0] == 'ommvn']
        self.assertEqual(equal, ['㽂', '瓴'])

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
            self.assertEqual(versions, [('lime-core-cj-6-41ff4f3dcd',), ('lime-core-cj5-7-c9b64e7795',)])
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
        name, sha256 = cangjie.COMPONENTS
        self.assertEqual(hashlib.sha256((ROOT / 'data' / name).read_bytes()).hexdigest(), sha256)
        for document in (text('data/README.md'), text('data/NOTICE.txt')):
            self.assertIn(sha256, document)
            self.assertIn('waive any copyright claims', document)
            self.assertIn('https://zh.wikibooks.org/wiki/倉頡輸入法/版本差異', document)
        for info in cangjie.TABLES.values():
            self.assertIn(info['sha256'], text('data/README.md'))
            self.assertIn(info['commit'], text('data/README.md'))


if __name__ == '__main__':
    unittest.main()
