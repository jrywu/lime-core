# Purpose: test scripts/build_common_seed.py with generated data.
# Use: python tests/test_common_seed.py
import hashlib
import sqlite3
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(ROOT / 'scripts'))
import build_common_seed as seed

NGRAM = '''CREATE TABLE ngram(context TEXT NOT NULL, word TEXT NOT NULL, basescore REAL,
    userscore INTEGER NOT NULL DEFAULT 0, customorder INTEGER, PRIMARY KEY(context,word)) WITHOUT ROWID'''


class Seed(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory(prefix='lime-seed-')
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        self.run_sql('model.db', NGRAM, 'CREATE TABLE metadata(key TEXT PRIMARY KEY, value TEXT)',
                     "INSERT INTO metadata VALUES('model','3')", "INSERT INTO ngram VALUES('','天氣',-2,0,NULL)",
                     'PRAGMA user_version=3')
        # A LIME file has old related rows. They must not go into the seed.
        self.run_sql('lime.db', *[s for s in seed.SCHEMA.read_text('utf-8-sig').split(';') if ' VIRTUAL ' not in s],
                     'PRAGMA user_version=105',
                     "INSERT INTO keyboard(_id,code,name) VALUES(8,'dayisym','大易'),(10,'cj','倉頡')",
                     "INSERT INTO related(pword,cword,basescore) VALUES('舊','列',1)",
                     "INSERT INTO dayi(code,word) VALUES('a','日')")
        self.write('cj.tsv', 'code\tcode3r\tword\trelated\tscore\tbasescore', 'a\t\t日\t\t0\t900', 'ab\t\t明\t\t0\t7',
                   'ab\t\t𠀀\t\t0\t0')
        self.write('cj5.tsv', 'code\tcode3r\tword\trelated\tscore\tbasescore', 'a\t\t日\t\t0\t900')
        self.write('im.tsv', 'code\ttitle\tdesc', *[f'{table}\t{title}\t{value}' for table, amount in (('cj', 3), ('cj5', 1))
                   for title, value in (('version', f'{table}-1'), ('source', 's'), ('name', 'n'), ('amount', amount))])
        self.write('related.tsv', 'pword\tcword\tscore\tbasescore', '你\t好\t0\t90', '我\t們\t0\t80')
        self.words(("he", 20), ("hello", 10), ("he's", 0))

    def words(self, *rows, count=None):
        """A list of English words, and the script accepts exactly this file."""
        (self.folder / 'words.db').unlink(missing_ok=True)
        self.run_sql('words.db', 'CREATE TABLE dictionary_data(word TEXT PRIMARY KEY, basescore INTEGER NOT NULL, version TEXT NOT NULL)')
        db = sqlite3.connect(self.folder / 'words.db')
        with db:
            db.executemany("INSERT INTO dictionary_data VALUES(?,?,'1.0')", rows)
        db.close()
        digest = hashlib.sha256((self.folder / 'words.db').read_bytes()).hexdigest()
        for name, value in (('WORDS_SHA256', digest), ('WORD_ROWS', len(rows) if count is None else count)):
            patch = mock.patch.object(seed, name, value)
            patch.start()
            self.addCleanup(patch.stop)

    def run_sql(self, name, *statements):
        with sqlite3.connect(self.folder / name) as db:
            for sql in statements:
                db.execute(sql)
        db.close()

    def write(self, name, *lines):
        (self.folder / name).write_bytes(('\n'.join(lines) + '\n').encode())

    def build(self, name='out.db', number=1, **options):
        path = self.folder / name
        seed.build(path, self.folder / 'model.db', self.folder / 'lime.db', self.folder, '2026-12-23', number,
                   words=self.folder / 'words.db', **options)
        return path

    def rows(self, path, sql):
        db = sqlite3.connect(path)
        self.addCleanup(db.close)
        return db.execute(sql).fetchall()

    def test_content(self):
        path = self.build(related=self.folder / 'related.tsv')
        rows = lambda sql: self.rows(path, sql)
        self.assertEqual(rows('PRAGMA user_version'), [(105,)])
        self.assertEqual(rows('SELECT key,value FROM metadata ORDER BY key'), [('model', '3'), ('ngram_data', '1'), ('ngram_schema', '3'), ('related_rows', '2'), ('words_data', '1')])
        self.assertEqual(rows('SELECT * FROM ngram'), [('', '天氣', -2.0, 0, None)])
        self.assertEqual(rows('SELECT code,code3r,word,related,score,basescore FROM cj ORDER BY _id'),
                         [('a', None, '日', None, 0, 900), ('ab', None, '明', None, 0, 7), ('ab', None, '𠀀', None, 0, 0)])
        self.assertEqual(rows('SELECT pword,cword,score,basescore FROM related'), [('你', '好', 0, 90), ('我', '們', 0, 80)])
        self.assertEqual(rows('SELECT _id,code FROM keyboard ORDER BY _id'), [(8, 'dayisym'), (10, 'cj')])
        self.assertEqual(rows("SELECT title,desc,keyboard FROM im WHERE code='cj' ORDER BY title"),
                         [('amount', '3', None), ('import', '2026-12-23', None), ('keyboard', '倉頡輸入法鍵盤', 'cj'),
                          ('name', 'n', None), ('source', 's', None), ('version', 'cj-1', None)])
        for table in ('dayi', 'cj5', 'emoji_data', 'emoji_user'):
            self.assertEqual(rows(f'SELECT count(*) FROM {table}'), [(0,)])
        self.assertEqual(rows('SELECT word,basescore,score FROM dictionary ORDER BY word'),
                         [('he', 20, 0), ("he's", 0, 0), ('hello', 10, 0)])
        self.assertEqual(rows("SELECT count(*) FROM sqlite_master WHERE name IN ('cj5_idx_code','emoji_fts')"), [(2,)])

    def test_options_and_same_output(self):
        first = self.build('one.db').read_bytes()
        self.assertEqual(self.build('two.db').read_bytes(), first)
        self.assertEqual(self.rows(self.folder / 'one.db', 'SELECT count(*) FROM related'), [(0,)])
        path = self.build('three.db', cj5=True)
        self.assertEqual(self.rows(path, 'SELECT code,word FROM cj5'), [('a', '日')])
        self.assertEqual(self.rows(path, "SELECT keyboard FROM im WHERE code='cj5' AND title='keyboard'"), [('cj',)])

    def refuse(self, **options):
        with self.assertRaises(ValueError):
            self.build(**options)
        self.assertFalse((self.folder / 'out.db').exists())
        self.assertFalse((self.folder / 'out.db.tmp').exists())

    def test_number_of_the_model_rows(self):
        self.refuse(number=0)
        last = self.build('last.db', number=4)
        self.build(number=4, previous=last)
        (self.folder / 'out.db').unlink()
        self.refuse(number=5, previous=last)
        self.run_sql('model.db', "UPDATE ngram SET basescore=-3")
        self.refuse(number=4, previous=last)
        self.build(number=5, previous=last)
        (self.folder / 'out.db').unlink()
        self.run_sql('model.db', "UPDATE ngram SET basescore=-2")
        self.refuse(number=4, previous=last, related=self.folder / 'related.tsv')
        # The trial version has no table related and no number.
        self.build(number=1, previous=self.folder / 'model.db')

    def test_model_with_its_own_number(self):
        self.run_sql('model.db', "INSERT INTO metadata VALUES('ngram_data','2')")
        self.refuse(number=1)
        self.assertEqual(self.rows(self.build(number=2), "SELECT value FROM metadata WHERE key='ngram_data'"), [('2',)])

    def test_refused_models(self):
        for sql in ("INSERT INTO ngram VALUES('','我的詞',NULL,1,NULL)", 'CREATE TABLE dayi(x)', 'PRAGMA user_version=2',
                    "INSERT INTO metadata VALUES('generation','1')"):
            with self.subTest(sql):
                self.setUp()
                self.run_sql('model.db', sql)
                self.refuse()

    def test_refused_rows(self):
        head = 'pword\tcword\tscore\tbasescore'
        for lines in (['你\t好\t0\t1'], [head, '你\t\t0\t1'], [head, '你\t好\t0\t1', '你\t好\t0\t2'], [head, '你\t好\t0\t-1'],
                      [head, '你\t好\t1\t1'], [head, '你\t好\t0']):
            with self.subTest(lines):
                self.write('related.tsv', *lines)
                self.refuse(related=self.folder / 'related.tsv')
        self.write('cj.tsv', '\t'.join(seed.COLUMNS), 'a\t\t日\t\t0\t900')
        self.refuse()  # The amount is different.
        self.write('cj.tsv', '\t'.join(seed.COLUMNS), 'a\t\t日\t\t5\t900', 'b\t\t月\t\t0\t1', 'c\t\t金\t\t0\t1')
        self.refuse()

    def test_added_rows(self):
        """The sign of an added row of cj is the basescore -1. No other value below 0 is correct."""
        head = '\t'.join(seed.COLUMNS)
        rows = ['a\t\t日\t\t0\t900', 'b\t\t月\t\t0\t0']
        self.write('cj.tsv', head, *rows, 'b\t\t車\t\t0\t-2')
        self.refuse()
        self.write('cj.tsv', head, *rows, 'b\t\t車\t\t0\t-1')
        self.assertEqual(self.rows(self.build('added.db'), 'SELECT word,basescore FROM cj ORDER BY _id'), [('日', 900), ('月', 0), ('車', -1)])

    def test_refused_words(self):
        for rows, count in (((('he', 1),), 2), ((('', 1),), None), ((('he', -1),), None)):
            with self.subTest(rows):
                self.setUp()
                self.words(*rows, count=count)
                self.refuse()
        self.setUp()
        with (self.folder / 'words.db').open('ab') as file:
            file.write(b'\0')
        self.refuse()

    def test_refused_lime_columns(self):
        self.run_sql('lime.db', 'ALTER TABLE keyboard ADD COLUMN extra')
        self.refuse()


if __name__ == '__main__':
    unittest.main()
