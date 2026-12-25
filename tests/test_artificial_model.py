# Purpose: check that the artificial models in txt/ have the rows of scripts/build_artificial_model.py, and check
#   scripts/build_quick_index.py.
# Use: python tests/test_artificial_model.py
#   With LIME_QUICK_DB=<the lime.db of DIME f1f459b5> in the environment, it also checks the 53 phrases of LIME. Another file is
#   not correct for this test, because the places come from this one.
import os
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

    def test_a_phrase_has_the_better_score_of_one_word_and_of_joined_words(self):
        keys = {'不': '1', '是': 'g', '表': '1', '示': 'g', '少': 'g', '很': 'c', '好': 'c', '後': 'c', '會': 'c', '了': 'x'}
        words = [('', '不', -1.9), ('', '是', -1.8), ('', '很', -2.5), ('', '好', -2.8), ('', '不是', -5.8), ('', '表示', -3.4), ('', '不少', -3.9),
                 ('', '很好', -5.9), ('', '後會', -5), ('', '很好了', -7), ('', '會', -2), ('', '了', -1.7)]
        pairs = [('不', '是', -1.2), ('很', '好', -1.1), ('好', '了', -1.5), ('很好', '了', -0.4)]
        self.assertEqual(quick.index(words, keys), {'1g': ['表示', '不少', '不是'], 'cc': ['後會', '很好'], 'ccx': ['很好了']})
        found = quick.index(words + pairs, keys)
        self.assertEqual(found, {'1g': ['不是', '表示', '不少'], 'cc': ['很好', '後會'], 'ccx': ['很好了']})
        scores, following = {word: score for _, word, score in words}, {}
        for before, word, score in pairs:
            following.setdefault(before, {})[word] = score
        # The best way counts, here with three words. The phrase as one word is no way.
        self.assertAlmostEqual(quick.joined('很好了', scores, following), -2.5 - 1.1 - 1.5)
        self.assertAlmostEqual(quick.joined('不是', scores, following), -1.9 - 1.2)
        # A word that the model does not have after the word before it gives no way.
        self.assertIsNone(quick.joined('表示', scores, following))
        self.assertIsNone(quick.joined('後會', scores, following))
        # Joined words never make a score lower, and the pairs of the model add no new phrase.
        self.assertEqual(quick.index([('', '天', -2), ('', '氣', -2), ('', '天氣', -3), ('天', '氣', -4)], {'天': 'w', '氣': 'f'}), {'wf': ['天氣']})
        self.assertEqual(quick.index([('', '天', -2), ('天', '氣', -1)], {'天': 'w', '氣': 'f'}), {})
        # The other rows are no pairs of words.
        special = [('~不', '是', -0.1), ('$', '是', -0.1), ('^不', '是', -0.1)]
        self.assertEqual(quick.index(words + special, keys)['1g'], ['表示', '不少', '不是'])

    @unittest.skipUnless(os.environ.get('LIME_QUICK_DB'), 'needs the lime.db of DIME')
    def test_the_phrases_of_lime(self):
        lines = (ROOT / 'txt' / 'quick_index_phrases_of_lime.txt').read_text(encoding='utf-8-sig').splitlines()
        cases = [line.split('\t') for line in lines if not line.startswith('#')]
        self.assertEqual(len(cases), 53)
        with closing(sqlite3.connect(f"{Path(os.environ['LIME_QUICK_DB']).resolve().as_uri()}?mode=ro", uri=True)) as db:
            keys = quick.first_keys(db.execute('SELECT code,word FROM phonetic'))
            found = quick.index(db.execute('SELECT context,word,basescore FROM ngram WHERE basescore IS NOT NULL'), keys)
        self.assertEqual([(word, found[code].index(word) + 1) for word, code, _, _ in cases], [(word, int(now)) for word, _, _, now in cases])
        self.assertEqual((found['1g'][0], found['cc'][0]), ('不是', '很好'))

    def test_each_score_is_a_share(self):
        shares = {}
        for context, word, score in model.rows():
            self.assertLess(score, 0, (context, word))
            if not context.startswith('@'):
                shares[context] = shares.get(context, 0) + 10 ** score
        self.assertTrue(all(share < 1.00001 for share in shares.values()), shares)


if __name__ == '__main__':
    unittest.main()
