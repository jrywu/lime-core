# Purpose: check that txt/artificial_model.sqlite has the rows of scripts/build_artificial_model.py.
# Use: python tests/test_artificial_model.py
import sqlite3
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(ROOT / 'scripts'))
import build_artificial_model as model
import build_common_seed as seed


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

    def test_each_score_is_a_share(self):
        shares = {}
        for context, word, score in model.rows():
            self.assertLess(score, 0, (context, word))
            if not context.startswith('@'):
                shares[context] = shares.get(context, 0) + 10 ** score
        self.assertTrue(all(share < 1.00001 for share in shares.values()), shares)


if __name__ == '__main__':
    unittest.main()
