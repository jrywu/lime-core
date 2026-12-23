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

ROOT = Path(__file__).resolve().parent.parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(ROOT / 'scripts'))
import build_cangjie_tables as cangjie
import build_phonetic_tables as phonetic
import build_related_table as related
import compare_lime_packages as compare
import pack_lime_tables as pack

# Change these values and RULES together.
OUTPUT = {'phonetic': (87451, '56dbe9f503d0cee863e1f1cb8f01f79b8b10deffc7118d9b26af48128f62e0bb'), 'phoneticcomplete': (178681, 'f93660fff64553e1df782b3ec299c1cfe9878446c2ba42b82a14752a9eae2aa7')}
PRESENT = {'我': 123003, '个': 22000, '仲': 390, '你': 31000, '妳': 900, '好': 40000, '資': 0, '你好': 0, '更深一層': 0}
MODEL = [('', '電影', -3), ('', '電腦', -3.5), ('', '電', -4), ('', '看', -3), ('', '看電影', -5), ('看', '電影', -1),
         ('看', '書', -0.5), ('~電', '話', -0.8), ('@su3 cl3', '你好', -1)]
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
                self.assertFalse(any(map(cangjie.private, word)) or word.isspace())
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
        cls.packages = dict.fromkeys(('cjbig5', 'cj5'), packages['present'])
        pack.FILES = {'cj': [('cj-test', 'big5')], 'cj5': [('cj5-test', 'big5')], 'phoneticcomplete': [('phonetic-test', 'big5')]}
        cls.lines = [line for table in pack.FILES for line in pack.table_files(cls.folder, table, cls.present, cls.packages)]
        rows, _ = related.read_model(model_file(cls.folder))
        cls.lines.append(pack.pack(cls.folder, 'related', 'related', rows, []))
        cls.databases = {}
        for name, *_ in cls.lines:
            with zipfile.ZipFile(cls.folder / name) as archive:
                cls.databases[name] = cls.folder / archive.namelist()[0]
                cls.databases[name].write_bytes(archive.read(archive.namelist()[0]))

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
                                                            'phonetic-test-frequency.limedb', 'related.limedb'])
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
                self.assertTrue(code and word and score == 0 and type(value) is int and 0 <= value <= pack.HIGHEST, (name, code, word))
                self.assertTrue(table == 'phonetic' or len(code) <= 5)
                if word in PRESENT and (len(word) == 1 or 'frequency' not in name):
                    self.assertEqual(value, PRESENT[word], (name, word))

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
        self.assertEqual(self.packages['cj5'], [('x', word) for word in PRESENT])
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
        # The x codes of cj5 stay.
        five = pack.table_rows('cj5', 'small', {'已': 7}, {'cj5': [('xsu', '已')]})
        self.assertIn(('xsu', '已', 7), [(row[0], row[2], row[5]) for row in five])
        # No present pair is missing, and no first candidate changes.
        self.assertEqual(pack.check_present(rows, pairs, value), ([], []))
        self.assertEqual(pack.check_present(plain, pairs, value), (
            [('oin', '㽂'), ('oin', '重'), ('z', '重')], [('oin', '重', '今'), ('z', '重', None)]))
        self.assertEqual({line[-2:] for line in self.lines if line[1] in ('cj', 'cj5')}, {(0, 0)})
        self.assertTrue(pack.im_rows('cj', 'small', 1)[1][2].endswith('-small-4-41ff4f3dcd-lime'))
        self.assertIn('probable origin of\nthese tables is CNS11643', pack.notice())
        self.assertTrue(pack.notice().startswith('THE DOWNLOAD FILES OF LIME') and pack.notice().endswith(text('data/NOTICE.txt')))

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
                if table == 'phonetic':
                    self.assertEqual([compare.search(db, table, code)[0] for code in ('su3', 'sucl', 'su3cl3')], ['你', '你好', '你好'])
                db.execute('ROLLBACK')
                db.close()

    def test_same_files(self):
        folder = self.folder / 'second'
        folder.mkdir()
        self.assertEqual(pack.table_files(folder, 'cj5', self.present, self.packages), [self.lines[1]])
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
