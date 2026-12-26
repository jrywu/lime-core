# Purpose: test the rows of phonetic, phoneticcomplete, and related, and the download files of LIME.
#   The present LIME values and the language model in this test are small invented examples.
# Use: python tests/test_lime_packages.py
import hashlib
import sqlite3
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(ROOT / 'scripts'))
import build_cangjie_tables as cangjie
import build_phonetic_tables as phonetic
import build_related_table as related
import compare_lime_packages as compare
import lime_values
import pack_lime_tables as pack
import pack_related_table as pack_related
import read_moe_dictionaries as dictionaries

# Change these values and RULES together.
OUTPUT = {'phonetic': (99028, '4f4467dfce064b46d04c3577e9ff560322aa7cd596be994703425b0438d29b1f'), 'phoneticcomplete': (190258, '7e10619e5e3560dae59f742019b678b0d8132ee93c249b8c5e653321cb94955a')}
PRESENT = {'我': 123003, '个': 22000, '仲': 390, '你': 31000, '妳': 900, '好': 40000, '資': 0, '你好': 0, '更深一層': 0}
MODEL = [('', '電影', -3), ('', '電腦', -3.5), ('', '電', -4), ('', '看', -3), ('', '看電影', -5), ('看', '電影', -1),
         ('看', '書', -0.5), ('~電', '話', -0.8), ('@su3 cl3', '你好', -1)]
SCORES = {'的': -1, '我': -1.5, '你': -2, '你好': -3, '好': -2.5, '今天': -2.5, '重': -3.5, '銀行': -3, '行人': -4, '行': -4}
READINGS = {'你好': {('su3', 'cl3')}, '銀行': {('up6', 'c;6')}, '行人': {('vu/6', 'bp6')}}
# A small table with the form of the table of DIME. \ue000 is a private-use character.
PHONETIC = [('su3', '妳'), ('su3', '你'), ('cl3', '好'), ('cl3', '\ue000'), ('ji3', '我'), ('c;6', '行'), ('vu/6', '行'), ('up6', '銀'), ('bp6', '人'), ('2k7', '的')]
RELEASED_FILES, PHRASE_FILES = dict(pack.FILES), list(pack.PHRASE_FILES)
# The tables of a released LIME database.
RELEASED = '''
CREATE TABLE cj (_id INTEGER primary key autoincrement,  code text, code3r text, word text, related text, score integer, 'basescore' type integer);
CREATE TABLE phonetic (_id INTEGER primary key autoincrement, code text, code3r text, word text, related text, score integer, 'basescore' type integer);
CREATE TABLE related (_id integer primary key autoincrement, pword, cword, score integer default 0 not null, basescore integer default 0);
CREATE TABLE im (_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, title text, desc text, keyboard TEXT, disable boolean, selkey TEXT, endkey TEXT, spacestyle TEXT);
INSERT INTO cj(code,word,score,basescore) VALUES('old','舊',5,1);
INSERT INTO im(code,title,desc) VALUES('cj','source','old'),('phonetic','source','old'),('dayi','source','keep');
'''
COPY = ('INSERT INTO {0} (code, word, score, basescore, code3r, related) SELECT code, word, COALESCE(score, 0), COALESCE(basescore, 0), '
        'code3r, related FROM sourceDB.{0} WHERE code IS NOT NULL AND word IS NOT NULL')
IM = 'code, title, desc, keyboard, disable, selkey, endkey, spacestyle'


def text(path):
    return (ROOT / path).read_text('utf-8-sig')


def model_file(folder):
    path = Path(folder, 'model.db')
    db = sqlite3.connect(path)
    db.execute('CREATE TABLE ngram(context TEXT, word TEXT, basescore REAL, PRIMARY KEY(context,word))')
    db.executemany('INSERT INTO ngram VALUES(?,?,?)', MODEL)
    db.commit()
    db.close()
    return path


class Rows(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tables = {table: phonetic.build(table) for table in phonetic.TABLES}

    def test_same_output(self):
        for table, rows in self.tables.items():
            self.assertEqual((len(rows), hashlib.sha256(cangjie.tsv(cangjie.COLUMNS, rows)).hexdigest()), OUTPUT[table])

    def test_values(self):
        for table, rows in self.tables.items():
            self.assertEqual(len({(row[0], row[2]) for row in rows}), len(rows))
            for code, code3r, word, unused, score, basescore in rows:
                self.assertRegex(code, r'\A[0-9a-z,./;-]+\Z')
                self.assertEqual(code3r, phonetic.TONES.sub('', code))
                self.assertFalse(word.isspace() or len(word) > 1 and any(map(cangjie.private, word)))
                self.assertEqual((unused, score, type(basescore)), (None, 0, int))
                self.assertTrue(len(word) == 1 or basescore > 0 and code == code3r and table == 'phoneticcomplete')
        self.assertEqual(self.tables['phoneticcomplete'][:len(self.tables['phonetic'])], self.tables['phonetic'])

    def test_known_codes(self):
        pairs = {(row[0], row[2]) for row in self.tables['phoneticcomplete']}
        known = ['su3 你', 'cl3 好', 'ji3 我', '5j4 著', '1 ㄅ', '3 ˇ', '2u4 啲', 'sucl 你好', 'sc 你好', 'jo4 為', 'ejiru8 國家', 'er 國家']
        self.assertEqual([pair for pair in known if tuple(pair.split()) not in pairs], [])
        self.assertNotIn(('su3cl3', '你好'), pairs)

    def test_related(self):
        with tempfile.TemporaryDirectory() as folder:
            path = model_file(folder)
            rows, sha256 = related.read_model(path)
            self.assertEqual(sha256, hashlib.sha256(path.read_bytes()).hexdigest())
        self.assertEqual(len({row[:2] for row in rows}), len(rows))
        self.assertTrue(all(first and second and score == 0 and type(value) is int and value > 0 for first, second, score, value in rows))
        values = {row[:2]: row[3] for row in rows}
        self.assertEqual((values['電', '影'], values['電', '腦']), (100000, round(10 ** 4.5)))
        # Two words that follow each other: 0.1 x 10^-3 x 10^-0.5 x 10^8.
        self.assertEqual(values['看', '書'], round(0.1 * 10 ** (-3 - 0.5) * 10 ** 8))
        self.assertIn(('電', '話'), values)
        self.assertEqual([row[1] for row in rows if row[0] == '看'], ['書', '電影'])
        self.assertFalse(any('@' in first or '~' in first for first, _ in values))

    def test_related_rules(self):
        db = sqlite3.connect(':memory:')
        db.execute('CREATE TABLE ngram(context TEXT, word TEXT, basescore REAL)')
        db.executemany('INSERT INTO ngram VALUES(?,?,?)', [
            ('', '今天', -3), ('', '公開賽', -5), ('', '產業', -6), ('今天', '在', -1), ('今天', '上午', -1), ('', '謝謝', -4)])
        values = {row[:2]: row[3] for row in related.build(db)}
        # After a word: 0.3 x 10^-3 x 10^-1 x 10^8, and the length to the power 0.5.
        self.assertEqual((values['今天', '在'], values['今天', '上午']), (3000, round(3000 * 2 ** 0.5)))
        # A common phrase has its row without a place in the limits. A phrase that is not in the model has no row.
        with mock.patch.multiple(related, CHARACTER_ROWS=0, WORD_ROWS=0):
            values = {row[:2]: row[3] for row in related.build(db)}
        self.assertEqual(values.keys(), {('今', '天'), ('公', '開賽'), ('產', '業'), ('謝', '謝')})
        self.assertEqual((values['今', '天'], values['公', '開賽']), (100000, 1000))
        db.close()

    def test_other_texts(self):
        rows = [('個', '國', 0, 100), ('個', '人', 0, 80), ('個', '與', 0, 60), ('個', '性', 0, 20), ('個人', '與', 0, 50)]
        # The order stays, so 個國 stops above 個人. 個與 gets a quarter, but it stays above 個性.
        expected = [('個', '國', 0, 81), ('個', '人', 0, 80), ('個', '與', 0, 21), ('個', '性', 0, 20), ('個人', '與', 0, 50)]
        self.assertEqual(related.lower_other_texts(rows, {'個人', '個性'}), expected)
        # After the first FIXED suggestions, the order can change.
        with mock.patch.object(related, 'FIXED', 1):
            self.assertEqual([row[1:4:2] for row in related.lower_other_texts(rows, {'個人', '個性'})][:4], [('國', 81), ('人', 80), ('性', 20), ('與', 15)])


class Related(unittest.TestCase):
    def test_files(self):
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            license_file = folder / 'license.txt'
            license_file.write_text('invented license\n', 'utf-8')
            authors = folder / 'authors.txt'
            authors.write_text('invented authors', 'utf-8')
            model = model_file(folder)
            before = model.read_bytes()
            line = pack_related.write(folder, model, [license_file, authors])
            again = folder / 'again'
            again.mkdir()
            self.assertEqual(pack_related.write(again, model, [license_file, authors]), line)
            self.assertEqual(model.read_bytes(), before)
            self.assertEqual((again / 'related.limedb').read_bytes(), (folder / 'related.limedb').read_bytes())
            self.assertEqual([path.name for path in folder.glob('*.limedb')], ['related.limedb'])
            with zipfile.ZipFile(folder / 'related.limedb') as archive:
                (folder / 'related.db').write_bytes(archive.read('related.db'))
            db = sqlite3.connect(folder / 'related.db')
            # The file has the rows of the model and no other rows.
            rows = db.execute('SELECT pword,cword,score,basescore FROM related ORDER BY _id').fetchall()
            self.assertEqual(rows, [tuple(row) for row in related.read_model(model)[0]])
            self.assertTrue(all(first and second and score == 0 and value > 0 for first, second, score, value in rows))
            # The queries of LIME for Android and iOS give the best row of the model first, for a character and for a word.
            one = 'SELECT cword FROM related WHERE pword=? AND cword IS NOT NULL ORDER BY score DESC, basescore DESC LIMIT 15'
            two = ('SELECT cword, length(pword) AS len FROM related WHERE pword=? OR pword=? AND cword IS NOT NULL '
                   'ORDER BY len DESC, score DESC, basescore DESC LIMIT 15')
            for word in {row[0] for row in rows}:
                expected = [row[1] for row in rows if row[0] == word][:15]
                self.assertEqual([row[0] for row in db.execute(one, (word,))], expected)
                self.assertEqual([row[0] for row in db.execute(two, ('無' + word, word))], expected)
            db.close()
            license_text = (folder / 'related-LICENSE.txt').read_text('utf-8-sig')
            self.assertIn('invented license\n', license_text)
            self.assertTrue(license_text.endswith('invented authors'))
            lines = (folder / 'related-comparison.md').read_text('utf-8-sig').splitlines()
            self.assertEqual(len(lines), 4 + pack_related.CHARACTERS)

    def test_file_list(self):
        lines = [line.split('\t') for line in text('scripts/lime_related_files.tsv').splitlines()]
        self.assertEqual(lines[0], list(pack_related.COLUMNS))
        self.assertEqual([line[0] for line in lines[1:]], ['related.limedb'])


class Packages(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.temporary = tempfile.TemporaryDirectory()
        cls.folder = Path(cls.temporary.name)
        source = cls.folder / 'present.db'
        db = sqlite3.connect(source)
        db.execute('CREATE TABLE cj (_id INTEGER primary key, code, word, basescore)')
        db.executemany('INSERT INTO cj(code,word,basescore) VALUES(?,?,?)', [('x', word, value) for word, value in PRESENT.items()])
        db.execute("INSERT INTO cj(code,word) VALUES('a',NULL)")
        db.commit()
        db.close()
        with zipfile.ZipFile(cls.folder / 'present.zip', 'w') as archive:
            archive.write(source, 'cj.db')
        cls.present, packages = pack.read_present([source, cls.folder / 'present.zip'])
        cls.characters = [pair for pair in packages['present'] if len(pair[1]) == 1]
        cls.packages = {**dict.fromkeys(('cjbig5', 'cj5', 'cj'), cls.characters), 'phonetic': [('su3', '你'), ('zz', '你')], 'phoneticcompletebig5': [('ji3', '我'), ('sc', '你好'), ('sz', '你好'), ('ub', '你好')]}
        cls.wrong = {('sz', '你好'), ('ub', '你好')}
        cls.amounts = lime_values.character_amounts(SCORES)
        cls.common = {(row[0], row[2]): row[5] for row in pack.dime_cangjie_rows(pack.natural_value(cls.amounts, cls.present))}
        files = {'cj': [('cj-test', 'big5')], 'cj5': [('cj5-test', 'big5')], 'phonetic': [('bpmf-test', 'full')]}
        for name, value in (('FILES', files), ('PHRASE_FILES', [('phonetic-test', 'big5')])):
            patch = mock.patch.object(pack, name, value)
            patch.start()
            cls.addClassCleanup(patch.stop)
        cls.lines = [*cls.release('cj'), *cls.release('cj5'), *pack.phrase_files(cls.folder, cls.present, cls.packages, cls.wrong), *cls.release('phonetic')]
        rows, _ = related.read_model(model_file(cls.folder))
        cls.lines.append(pack.pack(cls.folder, 'related', 'related', rows, []))
        cls.databases = {}
        for name, *_ in cls.lines:
            with zipfile.ZipFile(cls.folder / name) as archive:
                cls.databases[name] = cls.folder / archive.namelist()[0]
                cls.databases[name].write_bytes(archive.read(archive.namelist()[0]))

    @classmethod
    def release(cls, table, folder=None):
        return pack.release_files(folder or cls.folder, table, cls.present, cls.packages, cls.amounts, 'abcdef0123', PHONETIC, READINGS, SCORES, cls.common)

    @classmethod
    def tearDownClass(cls):
        cls.temporary.cleanup()

    def rows(self, name, sql):
        db = sqlite3.connect(self.databases[name])
        try:
            return db.execute(sql).fetchall()
        finally:
            db.close()

    def test_present_values(self):
        self.assertEqual(self.present, PRESENT)
        other = self.folder / 'other.db'
        db = sqlite3.connect(other)
        db.execute('CREATE TABLE custom (code, word, basescore)')
        db.execute("INSERT INTO custom VALUES('a','我',1)")
        db.commit()
        db.close()
        with self.assertRaises(ValueError):
            pack.read_present([self.folder / 'present.db', other])

    def test_one_file(self):
        self.assertEqual([line[0] for line in self.lines], ['cj-test.limedb', 'cj5-test.limedb', 'phonetic-test.limedb',
                                                            'phonetic-test-frequency.limedb', 'bpmf-test.limedb', 'related.limedb'])
        for name, table, *_ in self.lines:
            with zipfile.ZipFile(self.folder / name) as archive:
                self.assertEqual(archive.namelist(), [name.replace('.limedb', '.db')])
            # Bytes 18 and 19 are 1 in a file without WAL.
            self.assertEqual(self.databases[name].read_bytes()[18:20], b'\1\1')
            tables = {row[0] for row in self.rows(name, "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite%'")}
            self.assertEqual(tables, {'im', table})
            indexes = {row[0] for row in self.rows(name, "SELECT name FROM sqlite_master WHERE type='index'")}
            self.assertIn('related_idx_pword' if table == 'related' else f'{table}_idx_code', indexes)

    def test_rows(self):
        for name, table, amount, *_ in self.lines[:-1]:
            columns = [row[1] for row in self.rows(name, f'PRAGMA table_info({table})')]
            self.assertEqual(columns, ['_id', 'code', 'code3r', 'word', 'related', 'score', 'basescore'])
            rows = self.rows(name, f'SELECT code,word,score,basescore FROM {table} ORDER BY _id')
            self.assertEqual((len(rows), len({row[:2] for row in rows})), (amount, amount))
            for code, word, score, value in rows:
                self.assertTrue(code and word and score == 0 and type(value) is int and (-1 if table == 'cj5' and code[0] == 'x' else 0) <= value <= pack.HIGHEST, (name, code, word))
                self.assertTrue(table == 'phonetic' or len(code) <= 5)
                if not name.startswith('phonetic-test'):
                    continue
                if (code, word) in self.wrong:
                    self.assertEqual(value, 0)
                elif word in PRESENT and (len(word) == 1 or 'frequency' not in name):
                    # A reading that is not in the present package has the value 0.
                    new = table == 'phonetic' and len(word) == 1 and (code, word) not in self.packages['phoneticcompletebig5']
                    self.assertEqual(value, 0 if new else PRESENT[word], (name, word))

    def test_new_values(self):
        value = pack.value_function(PRESENT, False)
        with_phrases = pack.value_function(PRESENT, True)
        count = cangjie.counts()
        self.assertEqual(value('他'), round(count['他'] * pack.LIME_SCALE))
        self.assertEqual([value(word) for word in '資点㔾'], [0, 2, 0])
        self.assertEqual((value('你好'), value('我們')), (0, 0))
        self.assertEqual(with_phrases('我們'), round(count['我們'] * pack.LIME_SCALE))
        self.assertGreaterEqual(with_phrases('更深一層'), 1)

    def test_keep_present_codes(self):
        self.assertEqual(self.packages['cj5'], [('x', word) for word in PRESENT if len(word) == 1])
        # A private-use mark after a symbol is damage. A full-width space and a single private-use character are not.
        self.assertEqual([bool(pack.DAMAGED.fullmatch(word)) for word in ('，\uf87d', '╞\uf87f', '，', '\u3000', '\uf7ed')], [True, True, False, False, False])
        # 重 has the code hjwg in the source. The present first word of oin is an invented one.
        present = {'今': 9000, '㽂': 0, '重': 50}
        pairs = [('oin', '㽂'), ('z', '重'), ('oin', '重')]
        value = pack.value_function(present, False)
        rows = pack.table_rows('cj', 'small', present, {'cj': pairs})
        plain = pack.table_rows('cj', 'small', present, {'cj': []})
        self.assertEqual(len(rows), len(plain) + 3)
        found = [(row[2], row[5]) for row in rows if row[0] == 'oin']
        self.assertEqual(found[:3], [('重', 50), ('今', 50), ('㽂', 0)])
        self.assertIn(('omn', '今', 9000), [(row[0], row[2], row[5]) for row in rows])
        self.assertEqual([row for row in rows if row[0] not in ('oin', 'z')], [row for row in plain if row[0] not in ('oin', 'z')])
        self.assertTrue(all(row[5] <= value(row[2]) for row in rows))
        # A file that replaces a present package keeps all its pairs. A new choice gets only the characters of its set.
        for table, characters, name, kept in (('cj', 'big5', 'cjbig5', True), ('cj', 'hkscs', 'cjhk', True), ('cj5', 'big5', 'cj5', False)):
            found = pack.table_rows(table, characters, {**present, '𠄏': 0}, {name: [*pairs, ('nnz', '𠄏')]})
            self.assertEqual([(code, word) in {(row[0], row[2]) for row in found} for code, word in (('oin', '重'), ('nnz', '𠄏'))], [True, kept])
        # The present x codes of cj5 keep their place and their value. The other x codes come last.
        five = pack.table_rows('cj5', 'small', {'已': 7}, {'cj5': [('xsu', '已')]})
        found = [(row[0], row[2], row[5]) for row in five]
        self.assertEqual([row for row in found if row[:2] == ('xsu', '已')], [('xsu', '已', 7)])
        last = found[found.index(('xsu', '已', 7)) + 1:]
        self.assertIn(('xyoln', '劇', cangjie.ADDED), last)
        self.assertEqual({(code[0], number) for code, _, number in last}, {('x', cangjie.ADDED)})
        self.assertNotIn(cangjie.ADDED, {number for _, _, number in found[:-len(last)]})
        # No present pair is missing, and no first candidate changes.
        self.assertEqual(pack.check_present(rows, pairs, value), ([], []))
        self.assertEqual(pack.check_present(plain, pairs, value), (
            [('oin', '㽂'), ('oin', '重'), ('z', '重')], [('oin', '重', '今'), ('z', '重', None)]))
        self.assertEqual({line[8:] for line in self.lines[1:4]}, {(0, 0, sqlite3.sqlite_version)})
        # cj has the order of DIME. phonetic does not keep the present pair (zz, 你), and 妳 stays the first of su3.
        self.assertEqual((self.lines[0][8], self.lines[4][8:10]), (0, (1, 2)))
        self.assertTrue(pack.im_rows('cj', 'small', 1)[1][2].endswith('-small-8-41ff4f3dcd-lime'))
        self.assertTrue(pack.im_rows('cj', 'hkscs', 1)[1][2].endswith('-hkscs-10-41ff4f3dcd-lime'))
        self.assertTrue(pack.im_rows('cj5', 'small', 1, model='abcdef0123')[1][2].endswith('-model-abcdef01-lime'))

    def test_notice(self):
        notice = pack.notice()
        self.assertTrue(notice.startswith('THE DOWNLOAD FILES OF LIME'))
        self.assertIn('probable origin of the\npresent 倉頡 tables is CNS11643', notice)
        # The packages have the order of LIME, so one statement about the common tables is not there.
        for statement in pack.COMMON_TABLES_ONLY:
            self.assertIn(statement, text('data/NOTICE.txt'))
            self.assertNotIn(statement, notice)
        self.assertNotIn('\n\n\n', notice)
        self.assertIn('41 codes come from libcangjie', notice)
        self.assertIn('phone.cin of opendesktop.org.tw', notice)

    def test_model_notice(self):
        license_file, authors = self.folder / 'model-license.txt', self.folder / 'authors.txt'
        license_file.write_text('invented license\n', 'utf-8-sig')
        authors.write_text('invented authors\n', 'utf-8-sig')
        notice = pack.model_notice([license_file, authors])
        self.assertIn('The order of the phrases comes from two sources with the same share:', notice)
        self.assertIn('A short list by hand changes the places of some phrases', notice)
        self.assertNotIn('the order of the other words', notice)
        self.assertIn('The phrases and more readings of the table 注音 come from McBopomofo.', notice)
        self.assertIn(f'4. {pack.MODEL_TITLE}\n\ninvented license\n', notice)
        self.assertTrue(notice.endswith('invented authors\n'))
        self.assertEqual(notice.count('\ufeff'), 0)

    def test_model_order(self):
        # The new order of the phrases changes only the file without phrase values. The model stays the same.
        folder = self.folder / 'model'
        folder.mkdir()
        path = model_file(folder)
        before = path.read_bytes()
        scores, pairs, sha256 = pack.read_model(path)
        self.assertEqual((scores['電影'], pairs['~電', '話'], len(pairs), sha256), (-3, -0.8, 3, hashlib.sha256(before).hexdigest()))
        self.assertEqual(path.read_bytes(), before)
        lines = pack.phrase_files(folder, self.present, self.packages, self.wrong, {'你好': 0.5, '更深一層': 0.4, '電影': 0.3}, sha256)
        self.assertNotEqual(lines[0][6:8], self.lines[2][6:8])
        self.assertEqual(lines[1], self.lines[3])
        self.assertTrue(pack.im_rows('phoneticcomplete', 'big5', 1, False, sha256)[1][2].endswith(f'-big5-model-{sha256[:8]}-lime'))

    def test_phrase_values(self):
        # 看電影 as one word has -5. The word 看 and its pair with 電影 have -3 and -1. 電話 has a pair of characters.
        folder = self.folder / 'values'
        folder.mkdir()
        scores, pairs, _ = pack.read_model(model_file(folder))
        paths = pack.path_scores(['看電影', '電影', '電話', '電看', '龘龘'], scores, pairs)
        self.assertEqual({word: round(score, 6) for word, score in paths.items()},
                         {'看電影': -4, '電影': -3, '電話': -4.8, '電看': -7, '龘龘': -20})
        # Each kind of text has the share 1/3, and our part has the same share as the counts of McBopomofo.
        common = cangjie.counts()
        values = pack.phrase_values(['電影', '電話'], scores, pairs, (1000, 100, 10), {'電影': (3, 0, 1)})
        total = sum(common.values())
        self.assertAlmostEqual(values['電影'], (0.103 / 3 + 0.1 * 10 ** -3 + common['電影'] / total) / 2)
        self.assertAlmostEqual(values['電話'], (0.1 * 10 ** -4.8 + common['電話'] / total) / 2)

    def test_phrase_counts(self):
        # The file has only phrases of McBopomofo, each one time and with a count.
        words, counts = pack.read_phrase_counts(pack.cangjie.DATA / 'phrase_counts.tsv')
        self.assertEqual((len(words), {len(amounts) for amounts in counts.values()}), (3, {3}))
        self.assertLessEqual(set(counts), set(phonetic.phrase_readings()))
        self.assertTrue(all(len(word) > 1 and any(amounts) for word, amounts in counts.items()))
        self.assertEqual(len(counts), sum(not line.startswith('#') for line in text('data/phrase_counts.tsv').splitlines()) - 2)
        self.assertIn('Tatoeba', text('data/phrase_counts_NOTICE.txt'))

    def test_damaged_symbols(self):
        # The package has the clean symbol of a damaged row, and it is the first candidate.
        path = self.folder / 'damaged.db'
        db = sqlite3.connect(path)
        db.execute('CREATE TABLE cj (code, word, basescore)')
        db.executemany('INSERT INTO cj VALUES(?,?,0)', [('xm', '═\uf87f'), ('oin', '，\uf87d'), ('xo', '\uf7e5')])
        db.commit()
        db.close()
        present, packages = pack.read_present([path])
        self.assertEqual(packages['damaged'], [('xm', '═'), ('oin', '，'), ('xo', '\uf7e5')])
        rows = pack.table_rows('cj', 'hkscs', present, {'cjhk': packages['damaged']})
        first = pack.first_words([(row[0], row[2], row[5]) for row in rows])
        self.assertEqual((first['xm'], first['oin'], first['xo']), ('═', '，', '\uf7e5'))
        self.assertFalse(any(pack.DAMAGED.fullmatch(row[2]) for row in rows))

    def test_present_readings(self):
        value = pack.value_function({'言': 5, '開': 9, '開口': 0, '某某詞': 0}, False)
        pairs = [('u06', '言'), ('ddd', '某某詞'), ('dd', '開口'), ('dj;', '匡')]
        new = [('u06', 'u0', '開', None, 0, 9), ('d9', 'd9', '開', None, 0, 9), ('dj;', 'dj;', '框', None, 0, 202),
               ('u06', 'u0', '言', None, 0, 5), ('dd', 'dd', '看看', None, 0, 0)]
        rows = pack.keep_present_readings(new, pairs, value)
        # The present rows come first. A new reading has the value 0, but 框 is right for ㄎㄨㄤ.
        self.assertEqual([(row[0], row[2]) for row in rows[:4]], pairs)
        self.assertEqual([(row[1], row[2], row[5]) for row in rows], [
            ('u0', '言', 5), ('ddd', '某某詞', 0), ('dd', '開口', 0), ('dj;', '匡', value('匡')), ('u0', '開', 0), ('d9', '開', 0),
            ('dj;', '框', 202), ('dd', '看看', 0)])
        self.assertEqual(pack.check_readings(rows, pairs, value, False), ([], []))
        # The present phrases have the order of the model, then the new ones. The characters and phrases without a score keep their order.
        key = pack.common_first({'天氣': -3.5, '微球': -7.5, '我們': -2, '看看': -4})
        pairs2 = [('wf', '某某詞'), ('wf', '微球'), ('u06', '言'), ('wf', '某詞'), ('wf', '天氣')]
        new2 = [('wf', 'wf', '看看', None, 0, 0), ('d9', 'd9', '開', None, 0, 9), ('wf', 'wf', '我們', None, 0, 0)]
        value2 = pack.value_function({**{word: 0 for _, word in pairs2}, '言': 5}, False)
        rows2 = pack.keep_present_readings(new2, pairs2, value2, {('wf', '某詞')}, key)
        self.assertEqual([row[2] for row in rows2], ['天氣', '微球', '言', '某某詞', '我們', '開', '看看', '某詞'])
        self.assertEqual({row[5] for row in rows2 if len(row[2]) > 1}, {0})
        self.assertEqual(pack.check_readings(rows2, pairs2, value2, False, {('wf', '某詞')}, key), ([], []))
        # A correction by hand moves one phrase inside its group. No correction gives the same key.
        self.assertIs(pack.corrected(key, {}), key)
        fixed = pack.corrected(key, {'某某詞': ('before', '天氣'), '看看': ('before', '我們'), '微球': ('after', '看看')})
        rows2 = pack.keep_present_readings(new2, pairs2, value2, {('wf', '某詞')}, fixed)
        self.assertEqual([row[2] for row in rows2], ['某某詞', '天氣', '言', '微球', '看看', '開', '我們', '某詞'])
        self.assertEqual(pack.check_readings(rows2, pairs2, value2, False, {('wf', '某詞')}, fixed), ([], []))
        # The files with phrase values have no key and keep the order.
        rows2 = pack.keep_present_readings(new2, pairs2, value2)
        self.assertEqual([row[2] for row in rows2], ['某某詞', '微球', '言', '某詞', '天氣', '看看', '開', '我們'])
        # A phrase with a lower score is not a right first candidate.
        self.assertEqual(pack.check_readings(rows2, [('wf', '天氣'), ('wf', '某某詞')], value2, False, key=key), ([], [('wf', '天氣', '某某詞')]))
        # Without the rule, 開 is the first candidate of u06 and u0.
        plain = [*new, *rows[1:4]]
        self.assertLess({('u0', '言', '開'), ('u06', '言', '開')}, set(pack.check_readings(plain, pairs, value, False)[1]))
        # The file with characters gets no phrases.
        self.assertEqual(pack.present_pairs('phonetic', 'small', {'phonetic': pairs}), [pairs[0], pairs[3]])
        # A wrong pair stays, after all other candidates of its code, also when the other phrases have a value.
        wrong = {('dd', '開口')}
        rows = pack.keep_present_readings(new, pairs, lambda word: 7, wrong)
        self.assertEqual(rows[-1], ('dd', 'dd', '開口', None, 0, 0))
        self.assertEqual([row[2] for row in rows if row[0] == 'dd'], ['看看', '開口'])
        rows = pack.keep_present_readings(new, pairs, value, wrong)
        self.assertEqual(pack.check_readings(rows, pairs, value, False, wrong), ([], []))
        self.assertEqual(pack.check_readings(rows[:-1], pairs, value, False, wrong), ([('dd', '開口')], []))

    def test_phrase_corrections(self):
        # The list of the repository. Each phrase is a phrase of the table.
        corrections = pack.read_corrections(pack.cangjie.DATA / 'phrase_corrections.tsv')
        self.assertEqual((len(corrections), corrections['關係'], corrections['藥物']), (25, ('before', '國小'), ('after', '意外')))
        self.assertLessEqual({*corrections, *(other for _, other in corrections.values())}, set(phonetic.phrase_readings()))
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / 'corrections.tsv'
            path.write_text('# comment\n\n關係\tbefore 國小\n公路\tafter 管理\n', 'utf-8-sig')
            self.assertEqual(pack.read_corrections(path), {'關係': ('before', '國小'), '公路': ('after', '管理')})
            for line in ('關係', '關係\t國小', '關係\tbefore 關係', '關\tbefore 國小', '關係\tbefore 國小\n關係\tafter 高雄'):
                path.write_text(line + '\n', 'utf-8-sig')
                with self.assertRaises(ValueError):
                    pack.read_corrections(path)

    def test_no_missing_pairs(self):
        # Each file has all present pairs. A wrong pair is after each other candidate, or it is the only one.
        for name in ('phonetic-test.limedb', 'phonetic-test-frequency.limedb'):
            rows = self.rows(name, 'SELECT code,word FROM phonetic ORDER BY _id')
            self.assertEqual(set(self.packages['phoneticcompletebig5']) - set(rows), set())
            self.assertEqual(set(rows[-2:]), self.wrong)
            db = sqlite3.connect(self.databases[name])
            for code in ('sz', 'ub'):
                exact = [word for found, word in rows if found == code]
                self.assertGreater(len(exact), 1)
                self.assertEqual(compare.search(db, 'phonetic', code, 200)[len(exact) - 1], '你好')
            db.close()

    def test_right_codes(self):
        # Invented contents of a dictionary: another reading of a phrase, and another reading of a character.
        found = [({'銀行': {('up', 'vu/')}}, {('車', 'tk'): {'rm'}, ('車', 'rm'): {'tk'}})]
        pairs = [('upc;', '銀行'), ('upvu/', '銀行'), ('uv', '銀行'), ('ucj', '銀行'), ('cjirm', '火車'), ('cr', '火車'), ('cjit', '火車'), ('zz', '沒有這個詞'), ('zz', '車')]
        self.assertEqual(pack.wrong_pairs(pairs, found), {pairs[3], pairs[6]})
        # The common reading ㄕㄨㄛ of 說服 is not in the dictionaries.
        self.assertIn('gjizj', dictionaries.right_codes('說服', {('gjo', 'zj')}, []))

    def test_dictionary_file(self):
        # A small invented file with the format of the dictionaries.
        titles = ['字詞名', '多音排序', '注音一式', '變體類型 1:變 2:又音', '變體注音', '釋義']
        lines = [titles, ['車', '1', 'ㄔㄜ', '', '', '甲'], ['車', '2', 'ㄐㄩ', '又音 ', '', '(一)之又音。'], ['車', '3', 'ㄅㄚ', '', '', '乙'],
                 ['火車', '0', 'ㄏㄨㄛˇ\u3000ㄔㄜ', '', 'ㄏㄨㄛˇ ㄐㄩ', '丙'], ['花兒', '0', 'ㄏㄨㄚㄦ', '', '', '丁']]
        texts = sorted({text for line in lines for text in line})
        space = 'xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"'
        rows = ''.join('<row>' + ''.join(f'<c r="{column}{i}" t="s"><v>{texts.index(text)}</v></c>' for column, text in zip('ABCDEF', line)) + '</row>'
                       for i, line in enumerate(lines, 1))
        with zipfile.ZipFile(self.folder / 'book.xlsx', 'w') as book:
            book.writestr('xl/sharedStrings.xml', f'<sst {space}>' + ''.join(f'<si><t>{text}</t></si>' for text in texts) + '</sst>')
            book.writestr('xl/worksheets/sheet1.xml', f'<worksheet {space}><sheetData>{rows}</sheetData></worksheet>')
        with zipfile.ZipFile(self.folder / 'dictionary.zip', 'w') as archive:
            archive.write(self.folder / 'book.xlsx', 'dict_test.xlsx')
            archive.writestr('columns.xlsx', b'')
        self.assertEqual(dictionaries.read(self.folder / 'dictionary.zip'), (
            {'火車': {('cji', 'tk'), ('cji', 'rm')}, '花兒': set()}, {('車', 'tk'): {'rm'}, ('車', 'rm'): {'tk'}}))

    def test_file_list(self):
        lines = [line.split('\t') for line in text('scripts/lime_package_files.tsv').splitlines()]
        self.assertEqual(lines[0][7:], ['SHA-256 of the rows', 'missing present codes', 'changed first candidates', 'SQLite'])
        # The files of phoneticcomplete are not for the present release, so they have their own list.
        phrases = [line.split('\t') for line in text('scripts/lime_phrase_files.tsv').splitlines()]
        self.assertEqual(phrases[0], lines[0])
        self.assertEqual([line[:2] for line in lines[1:]], [[f'{name}.limedb', table] for table, files in RELEASED_FILES.items() for name, _ in files])
        self.assertEqual([line[0] for line in phrases[1:]], [f'{name}{end}.limedb' for name, _ in PHRASE_FILES for end in ('', '-frequency')])
        # The lists have only names, counts, hashes, and the version of SQLite. Only phonetic, the table of DIME, does not have all present pairs.
        for line in lines[1:] + phrases[1:]:
            self.assertRegex('\t'.join(line), r'\A[a-z0-9-]+\.limedb\t[a-z0-9]+(\t\d+){4}(\t[0-9a-f]{64}){2}\t\d+\t\d+\t[\d.]+\Z')
            self.assertTrue(line[8] == '0' or line[0] == 'phonetic.limedb')
            self.assertTrue(line[9] == '0' or line[1] == 'cj' or line[0] == 'phonetic.limedb')
        self.assertEqual(int(lines[-1][2]), 97925)

    def test_release_values(self):
        value = pack.natural_value(self.amounts)
        self.assertEqual((value('的'), value('你'), value('妳'), value('資'), value('㽂')),
                         (310665, 20 + round(310645 * (10 ** -2 + 10 ** -3) / 0.1), 0, 0, 0))
        self.assertEqual(pack.natural_value(self.amounts, PRESENT)('妳'), 2 + 9)
        # Each file has the values of the common table, and no value of a character without an amount in the model.
        for name in ('cj-test.limedb', 'cj5-test.limedb'):
            rows = self.rows(name, f"SELECT code,word,basescore FROM {'cj5' if '5' in name else 'cj'}")
            if name == 'cj-test.limedb':
                self.assertEqual([row for row in rows if row[2] != self.common.get(row[:2], row[2])], [])
            else:
                self.assertEqual([row for row in rows if 0 < row[2] <= lime_values.LOWEST and row[1] not in self.amounts], [])
        # The values never contradict the order of the rows, and each table has the same pairs as before.
        for i in (0, 1, 4):
            name, table = self.lines[i][:2]
            for code, group in pack.by_code(self.rows(name, f'SELECT code,code3r,word,related,score,basescore FROM {table} ORDER BY _id')).items():
                rows = self.rows(name, f"SELECT word FROM {table} WHERE code='{code.replace(chr(39), chr(39) * 2)}' ORDER BY _id")
                self.assertEqual([row[2] for row in group], [word for word, in rows])
        # cj has the order of DIME, and a pair that only LIME has comes last.
        order = pack.dime_cangjie_order()
        rows = pack.release_rows('cj', 'small', {'今': 9000, '㽂': 0}, {'cj': [('oin', '㽂'), ('oin', '重')]}, self.amounts, common=self.common)
        found = [row[2] for row in rows if row[0] == 'oin']
        self.assertEqual(found, sorted(found, key=lambda word: order['oin'].get(word, 99)))
        more = [word for word in found if word not in order['oin']]
        self.assertIn('重', more)
        self.assertEqual(found[-len(more):], more)
        # The lists of the symbols keep the order of the LIME file.
        rows = pack.release_rows('cj', 'full', {'，': 9}, {'cj': [('zxan', '，'), ('zxan', '﹐')]}, self.amounts, common={**self.common, ('zxan', '，'): 0})
        self.assertEqual([row[2] for row in rows if row[0] == 'zxan'], ['，', '﹐'])
        self.assertEqual(list(order['zxan']), ['﹐'])
        # The rows for DIME have the order of the values, and DIME shows the same order as before.
        before, after = pack.by_code(cangjie.build('cj')[0]), pack.dime_cangjie_rows(value)
        shown = pack.by_code(after)
        self.assertEqual({code: [row[2] for row in group] for code, group in shown.items()}, {code: [row[2] for row in group] for code, group in before.items()})
        places = {}
        for row in after:
            places.setdefault(row[0], []).append(row)
        self.assertEqual(places, shown)

    def test_common_cangjie(self):
        rows = [('a', None, word, None, 0, 0) for word in '甲乙丙丁']
        found = pack.common_values(rows, {('a', '甲'): 9, ('a', '丙'): -1}, {'乙': 50, '丁': 0}.get)
        self.assertEqual([row[5] for row in found], [9, 9, -1, -1])
        with self.assertRaises(ValueError):
            pack.common_values(rows, {('a', '甲'): 9, ('a', '丙'): 10}, {'乙': 50, '丁': 0}.get)
        path = self.folder / 'common.tsv'
        path.write_text(''.join(f'{code}\t{word}\t{number}\n' for (code, word), number in {**self.common, ('zxan', '﹐'): -1}.items()) + 'abpq\t晕\t-1\n', 'utf-8')
        self.assertEqual(pack.read_common_cangjie(path, self.amounts, self.present), {**self.common, ('zxan', '﹐'): -1, ('abpq', '晕'): -1})
        with self.assertRaises(ValueError):
            pack.read_common_cangjie(path, {**self.amounts, '日': 1.0}, self.present)

    def test_phonetic_release(self):
        rows = self.rows('bpmf-test.limedb', 'SELECT code,code3r,word,basescore FROM phonetic ORDER BY _id')
        self.assertEqual([(row[0], row[2]) for row in rows], PHONETIC)
        self.assertTrue(all(row[1] == phonetic.TONES.sub('', row[0]) for row in rows))
        values = {(code, word): value for code, _, word, value in rows}
        # 妳 comes first in the table, so 妳 and 你 get a common value. A private-use character as the last one has the value 0.
        self.assertEqual(values['su3', '妳'], values['su3', '你'])
        self.assertEqual((values['2k7', '的'], values['cl3', '\ue000']), (310665, 0))
        # The readings of the phrases divide 行: 銀行 is ten times more common than 行人.
        self.assertGreater(values['c;6', '行'], 5 * values['vu/6', '行'])
        path = self.folder / 'bpmf.cin'
        content = '%chardef begin\n"su3" "你"\n%chardef end\n'.encode('utf-16')
        path.write_bytes(content)
        self.assertEqual(pack.read_dime_phonetic(path, hashlib.sha256(content).hexdigest()), [('su3', '你')])
        with self.assertRaises(ValueError):
            pack.read_dime_phonetic(path)

    @mock.patch.object(pack, 'dime_cangjie_order', dict)
    def test_release_check(self):
        rows = [('a', None, '甲', None, 0, 5), ('a', None, '乙', None, 0, 5)]
        value = {'甲': 1, '乙': 9, '丙': 0}.get
        self.assertEqual(pack.check_release('cj', rows, [('a', '甲')], value), (0, 0))
        self.assertEqual(pack.check_release('phonetic', rows, [('a', '乙'), ('b', '丙')], value), (1, 2))
        self.assertEqual(pack.check_release('cj5', [('xa', None, '甲', None, 0, -1)], [], value), (0, 0))
        for table, wrong, pairs in (('cj', [*rows, ('a', None, '丙', None, 0, 6)], []), ('cj', [*rows, rows[0]], []), ('cj', rows, [('b', '丙')]),
                                    ('cj5', rows, [('a', '乙')]), ('phonetic', [('xa', None, '甲', None, 0, -1)], []), ('cj5', [('a', None, '甲', None, 0, -1)], []), ('cj', [('a', None, '甲', None, 0, 310666)], []), ('cj', [('a', None, '甲', None, 0, 1.0)], [])):
            with self.assertRaises(ValueError):
                pack.check_release(table, wrong, pairs, value)

    def test_all_dime_codes(self):
        # Each character of a cj file has all its codes of DIME, also a character outside the set that only a present package has.
        pairs = [('abpq', '晕'), ('zz', '𠄏'), ('oin', '重')]
        packages = dict.fromkeys(('cj', 'cjbig5', 'cjhk'), pairs)
        dime = {(row[0], row[2]) for row in cangjie.build('cj')[0]}
        for name, characters in RELEASED_FILES['cj']:
            rows = pack.release_rows('cj', characters, {'重': 50}, packages, self.amounts, common=self.common)
            found, words = {(row[0], row[2]) for row in rows}, {row[2] for row in rows}
            self.assertEqual({pair for pair in dime - found if pair[1] in words}, set(), name)
            self.assertLessEqual({*pairs, ('abkq', '晕'), ('yyyak', '〖'), ('yyyal', '〗')}, found, name)
            for code, places in pack.dime_cangjie_order().items():
                if code in ('abkq', 'yyyak', 'oin'):
                    group = [row[2] for row in rows if row[0] == code]
                    self.assertEqual(group, sorted(group, key=lambda word: places.get(word, len(places))))
            self.assertEqual(pack.missing_dime_codes(rows), [])
            less = [row for row in rows if (row[0], row[2]) != ('abkq', '晕')]
            self.assertEqual(pack.missing_dime_codes(less), [('abkq', '晕')])
            with self.assertRaises(ValueError):
                pack.check_release('cj', less, [], {}.get)

    def test_value_rules(self):
        self.assertEqual([lime_values.whole_number(0, 1, present) for present in (0, 1, 2, 123003)], [0, 2, 3, 18])
        self.assertEqual(lime_values.in_order([9, 5, 5, 0]), [9, 5, 5, 0])
        self.assertEqual(lime_values.in_order([0, 99, 7]), [9, 9, 7])
        self.assertEqual(lime_values.with_private([None, 50, None, 20, None]), [50, 50, 20, 20, 0])
        self.assertEqual(lime_values.with_private([None, None]), [0, 0])
        # An extra pair stays below the highest normal character. The present first character gets the first place.
        rows = [('甲', 90, True, False), ('乙', 40, True, True), ('丙', 3, False, True)]
        self.assertEqual(lime_values.with_first(rows, '乙'), [('乙', 40), ('甲', 39), ('丙', 3)])
        self.assertEqual(lime_values.with_first(rows, '丙'), [('丙', 41), ('乙', 40), ('甲', 39)])
        # A common word has one reading for the word alone. The other reading keeps a small part.
        amounts = lime_values.reading_amounts({'的': -1}, {}, [('2k7', '的'), ('2u4', '的')])
        self.assertAlmostEqual(amounts['2k7', '的'], 0.1)
        self.assertAlmostEqual(amounts['2u4', '的'], 0.1 / 1000)
        with self.assertRaises(ValueError):
            lime_values.reading_amounts({'的': -1}, {}, [('2u4', '的')])
        self.assertEqual(lime_values.model_readings([('@su3 cl3', '你好'), ('@su3', '你好')]), {'你好': {('su3', 'cl3')}})

    def test_release_notice(self):
        path = self.folder / 'release-license.txt'
        path.write_text('invented license\nlime.db 由 DIME 製作\n散布 lime.db 時\n智慧選字程式改寫自 A\nMcBopomofo 注音對照表\nDIMESettings.exe B\n', 'utf-8-sig')
        notice = pack.release_notice([path])
        self.assertTrue(notice.startswith('THE DOWNLOAD FILES OF LIME'))
        for part in ('CC BY 4.0', '「DIME 智慧選字詞庫」', 'OpenVanilla', 'McBopomofo', 'Cangjie3-Plus', 'Cangjie5', 'libcangjie', 'invented license', '注音對照表',
                     '\nDIME 的語言模型由 DIME 製作\n散布 DIME 的語言模型時\n'):
            self.assertIn(part, notice)
        for part in ('DIMESettings', '程式改寫自', 'BY-SA', 'lime.db', '\ufeff'):
            self.assertNotIn(part, notice)

    def test_rows_sha256(self):
        for name, table, *line in self.lines:
            columns = pack.RELATED_COLUMNS if table == 'related' else cangjie.COLUMNS
            rows = self.rows(name, f'SELECT {",".join(columns)} FROM {table} ORDER BY _id')
            self.assertEqual(hashlib.sha256(cangjie.tsv(columns, rows)).hexdigest(), line[5])

    def test_punctuation(self):
        rows = self.rows('cj-test.limedb', 'SELECT code,word FROM cj ORDER BY _id')
        for pair in ((',', '、'), (',', '，'), ('.', '。'), ('?', '？'), ('[', '〖')):
            self.assertIn(pair, rows)
        self.assertEqual(rows[0][0], '!')
        self.assertFalse(any(code.isdigit() for code, _ in rows))
        self.assertTrue(all(code.isalpha() for code, in self.rows('cj5-test.limedb', 'SELECT code FROM cj5')))

    def test_known_phrase(self):
        # LIME has this phrase, so its low count does not remove it.
        self.assertLess(cangjie.counts().get('更深一層', 0), phonetic.MINIMUM_COUNT)
        self.assertEqual(len(self.rows('phonetic-test.limedb', "SELECT 1 FROM phonetic WHERE word='更深一層'")), 2)

    def test_im_rows(self):
        for name, table, amount, *_ in self.lines[:-1]:
            rows = {row[1]: row for row in self.rows(name, f'SELECT {IM} FROM im')}
            self.assertEqual({row[0] for row in rows.values()}, {table})
            self.assertEqual(rows['amount'][2], str(amount))
            self.assertTrue(rows['version'][2].startswith('lime-core-') and 'https://' in rows['source'][2])
            self.assertEqual(rows['keyboard'][2:4], pack.PHONETIC_KEYBOARD if table == 'phonetic' else pack.CANGJIE_KEYBOARD)
            if table == 'phonetic':
                self.assertEqual(len(rows['imkeys'][2]), len(rows['imkeynames'][2].split('|')))
                keys, labels = rows['imkeys'][2], rows['imkeynames'][2].split('|')
                symbols, _ = phonetic.keys_and_characters()
                self.assertEqual({label: key for key, label in zip(keys, labels) if label in symbols}, symbols)

    def test_import(self):
        """The import statements of LIME 6.1.38 for Android and of LIME for iOS."""
        for name, table, amount, *_ in self.lines:
            if table == 'cj5':
                continue
            for system in ('Android', 'iOS'):
                db = sqlite3.connect(':memory:', isolation_level=None)
                db.executescript(RELEASED)
                db.execute('ATTACH DATABASE ? AS sourceDB', (str(self.databases[name]),))
                db.execute('BEGIN')
                db.execute(f'DELETE FROM {table}')
                if table == 'related':
                    if system == 'Android':
                        db.execute('INSERT INTO related SELECT * FROM sourceDB.related')
                    else:
                        db.execute('INSERT INTO related (pword, cword, basescore, score) '
                                   'SELECT pword, cword, COALESCE(basescore, 0), COALESCE(score, 0) FROM sourceDB.related')
                    self.assertEqual(db.execute('SELECT max(score), max(basescore) FROM related').fetchone(), (0, 100000))
                else:
                    db.execute(COPY.format(table))
                    if system == 'Android':
                        db.execute('UPDATE sourceDB.im SET code=?', (table,))
                        db.execute('DELETE FROM im WHERE code IN (SELECT code FROM sourceDB.im)')
                        db.execute(f'INSERT INTO im ({IM}) SELECT {IM} FROM sourceDB.im')
                    else:
                        db.execute('DELETE FROM im WHERE code=?', (table,))
                        db.execute(f'INSERT INTO im ({IM}) SELECT ?{IM[4:]} FROM sourceDB.im', (table,))
                    self.assertEqual(db.execute("SELECT count(*) FROM im WHERE code=? AND title='source'", (table,)).fetchone(), (1,))
                    self.assertEqual(db.execute("SELECT desc FROM im WHERE code='dayi'").fetchone(), ('keep',))
                    # The order of the rows is the order for equal values.
                    pairs = db.execute(f'SELECT code,word FROM {table} ORDER BY _id').fetchall()
                    self.assertEqual(pairs, self.rows(name, f'SELECT code,word FROM {table} ORDER BY _id'))
                self.assertEqual(db.execute(f'SELECT count(*) FROM {table}').fetchone(), (amount,))
                if name.startswith('phonetic-test'):
                    self.assertEqual([compare.search(db, table, code)[0] for code in ('su3', 'sucl', 'su3cl3')], ['你', '你好', '你好'])
                db.execute('ROLLBACK')
                db.close()

    def test_same_files(self):
        folder = self.folder / 'second'
        folder.mkdir()
        self.assertEqual(self.release('cj5', folder), [self.lines[1]])
        self.assertEqual((folder / 'cj5-test.limedb').read_bytes(), (self.folder / 'cj5-test.limedb').read_bytes())

    def test_documents(self):
        for name, sha256 in (phonetic.CHARACTERS, phonetic.MORE_CHARACTERS, phonetic.PHRASES):
            self.assertEqual(hashlib.sha256((ROOT / 'data' / name).read_bytes()).hexdigest(), sha256)
            self.assertIn(sha256, text('data/README.md'))
        self.assertIn('License：Public Domain', cangjie.read(*phonetic.CHARACTERS)[:400])
        for document in ('data/NOTICE.txt', 'THIRD_PARTY_NOTICES.md', 'data/README.md'):
            self.assertIn(phonetic.OPENVANILLA, text(document))
        self.assertIn('CC BY-SA 4.0', text('data/README.md'))
        # The rows from the model must not be in the repository.
        self.assertEqual([path.name for path in ROOT.glob('data/**/*related*')], [])


if __name__ == '__main__':
    unittest.main()
