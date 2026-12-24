# Purpose: check that the artificial models in txt/ have the rows of scripts/build_artificial_model.py, and check
#   scripts/build_quick_index.py.
# Use: python tests/test_artificial_model.py
import sqlite3
import sys
import tempfile
import unittest
from contextlib import closing
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(ROOT / 'scripts'))
import build_artificial_model as model
import build_common_seed as seed
import build_quick_index as quick


class ArtificialModel(unittest.TestCase):
    def content(self, path):
        db = sqlite3.connect(f'{path.resolve().as_uri()}?mode=ro', uri=True)
        self.addCleanup(db.close)
        # The builder of the common database accepts the file.
        number, = db.execute("SELECT value FROM metadata WHERE key='ngram_data'").fetchone()
        seed.check_model(db, int(number))
        return number, db.execute('SELECT context,word,basescore FROM ngram ORDER BY context,word').fetchall()

    def test_the_file_is_the_result_of_the_script(self):
        self.assertEqual(self.content(model.OUTPUT), ('1', model.rows()))
        self.assertLess(model.OUTPUT.stat().st_size, 50_000)
        with tempfile.TemporaryDirectory(prefix='lime-model-') as folder:
            path = Path(folder) / 'model.sqlite'
            model.build(path, 7)
            db = sqlite3.connect(path)
            self.assertEqual(db.execute("SELECT value FROM metadata WHERE key='ngram_data'").fetchone(), ('7',))
            self.assertEqual(db.execute('PRAGMA user_version').fetchone(), (3,))
            db.close()

    def quick_rows(self, path):
        with closing(sqlite3.connect(f'{path.resolve().as_uri()}?mode=ro', uri=True)) as db:
            self.assertEqual(db.execute("SELECT value FROM metadata WHERE key='quick'").fetchone(), (str(quick.VERSION),))
            # DIME must not get the index.
            with self.assertRaisesRegex(ValueError, 'other tables'):
                seed.check_model(db, 1)
            return (db.execute('SELECT context,word,basescore FROM ngram ORDER BY context,word').fetchall(),
                    dict(db.execute('SELECT code,words FROM quick')), dict(db.execute('SELECT word,keys FROM quick_keys')))

    def test_the_index_has_the_phrases_of_each_short_code(self):
        rows, codes, keys = self.quick_rows(model.QUICK_OUTPUT)
        self.assertEqual(rows, model.rows())
        self.assertEqual((codes['wf'], codes['em'], codes['cqu'], keys['好']), ('天氣', '公園 公員', '好朋友', 'c'))
        with tempfile.TemporaryDirectory(prefix='lime-model-') as folder:
            table, output = Path(folder) / 'table.db', Path(folder) / 'model.sqlite'
            db = sqlite3.connect(table)
            db.execute('CREATE TABLE phonetic(code TEXT, word TEXT)')
            db.executemany('INSERT INTO phonetic VALUES(?,?)', model.character_codes() + [('wf', '天氣'), ('', '空')])
            db.commit()
            db.close()
            before = model.OUTPUT.read_bytes()
            quick.build(model.OUTPUT, table, output)
            self.assertEqual(self.quick_rows(output), (rows, codes, keys))
            self.assertEqual(model.OUTPUT.read_bytes(), before)
            # A model with the index is no input.
            with self.assertRaisesRegex(ValueError, 'other tables'):
                quick.build(output, table, Path(folder) / 'again.sqlite')
            self.assertEqual(sorted(path.name for path in Path(folder).iterdir()), ['model.sqlite', 'table.db'])
            # The supplied lime.db keeps its tables and its version.
            seed, output = Path(folder) / 'seed.db', Path(folder) / 'lime.db'
            seed.write_bytes(before)
            db = sqlite3.connect(seed)
            for text in ('CREATE TABLE related(pword TEXT, cword TEXT)', "INSERT INTO related VALUES('天','氣')", 'PRAGMA user_version=105'):
                db.execute(text)
            db.commit()
            quick.build(seed, table, output)
            new = sqlite3.connect(output)
            found = [new.execute(text).fetchall() for text in ('PRAGMA user_version', 'SELECT * FROM related', 'SELECT code,words FROM quick')]
            new.close()
            self.assertEqual(found, [[(105,)], [('天', '氣')], sorted(codes.items())])
            quick.build(seed, table, output, True)
            new = sqlite3.connect(output)
            found = [new.execute(text).fetchall() for text in ('SELECT * FROM related', "SELECT value FROM metadata WHERE key='related_rows'")]
            new.close()
            self.assertEqual(found, [[], [('0',)]])
            with self.assertRaisesRegex(ValueError, 'other tables'):
                quick.build(output, table, Path(folder) / 'again.sqlite')
            db.execute("UPDATE ngram SET userscore=1 WHERE word='天氣'")
            db.commit()
            db.close()
            with self.assertRaisesRegex(ValueError, 'learning of a user'):
                quick.build(seed, table, Path(folder) / 'again.sqlite')

    def test_a_code_without_a_reading_of_the_model_has_a_deduction(self):
        rows = [('', '大氣', -3), ('', '天氣', -3.4), ('', '同情', -3.6), ('', '一' * 9, -1), ('@29 fu4', '大氣', -3), ('@wu0 fu4', '天氣', -3.4)]
        found = quick.index(rows, {'大': '2w', '氣': 'f', '天': 'w', '同': 'w', '情': 'f', '一': 'u'})
        self.assertEqual(found, {'2f': ['大氣'], 'wf': ['天氣', '大氣', '同情']})
        # The reading of the model gives a code also if the table does not have the character.
        self.assertEqual(quick.index([('', '大氣', -3), ('@29 fu4', '大氣', -3)], {}), {'2f': ['大氣']})
        # A phrase with many readings has a limited number of codes.
        self.assertEqual(len(quick.index([('', '甲' * 8, -1)], {'甲': 'abc'})), quick.CODES)

    def test_each_score_is_a_share(self):
        shares = {}
        for context, word, score in model.rows():
            self.assertLess(score, 0, (context, word))
            if not context.startswith('@'):
                shares[context] = shares.get(context, 0) + 10 ** score
        self.assertTrue(all(share < 1.00001 for share in shares.values()), shares)


if __name__ == '__main__':
    unittest.main()
