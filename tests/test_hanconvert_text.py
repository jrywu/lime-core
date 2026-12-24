# Purpose: test scripts/build_hanconvert_text.py. The language model in this test is a small invented example.
# Use: python tests/test_hanconvert_text.py
#   To compare the scores with the finished 倉頡 files of LIME, set LIME_MODEL to the model, and LIME_PACKAGES to a folder
#   with cj*.limedb of the same model. The model and these files are not in the repository.
import contextlib
import hashlib
import io
import os
import sqlite3
import sys
import tempfile
import unicodedata
import unittest
import zipfile
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(ROOT / 'scripts'))
import build_han_table as han
import build_hanconvert_text as script
import lime_values

# 髒 and 臟 have one 簡 character. 發 and 發展 give 發 an amount of 0.02.
WORDS = {'的': -1, '發': -2, '發展': -2, '髒': -6, '內臟': -3, '學': -1, '里': -4, '嘩': -9}
MODEL_NOTICE = '\ufeff1. Other\n\n' + script.MODEL_SECTION + 'the license of the model\n'
MODEL, PACKAGES = os.environ.get('LIME_MODEL'), os.environ.get('LIME_PACKAGES')


class HanconvertText(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tables = han.read_table()
        cls.rows = script.file_rows(WORDS, cls.tables)
        cls.parts = [{character: value for name, character, value in cls.rows if name == part} for part in ('TCSC', 'SCTC', 'SCORE')]
        cls.scores = cls.parts[2]

    def test_the_rows(self):
        self.assertEqual(sum(map(len, self.parts)), len(self.rows))
        # All pairs of lime-core from a character of the BMP are there.
        for found, table, count in zip(self.parts, self.tables, (3012, 2732)):
            self.assertEqual(found, {character: result for character, result in table.items() if ord(character) < 0x10000})
            self.assertEqual(len(found), count)
        self.assertTrue(all(ord(character) < 0x10000 and character != value for _, character, value in self.rows))
        self.assertTrue(all(type(score) is int and score > 0 for score in self.scores.values()))
        order = ['TCSC', 'SCTC', 'SCORE']
        self.assertEqual(self.rows, sorted(self.rows, key=lambda row: (order.index(row[0]), row[1])))

    def test_the_scores_of_the_model(self):
        # R1 and R2: 發 has 0.02 of the amount 0.1 of 的.
        self.assertEqual(self.scores['的'], 310665)
        self.assertEqual(self.scores['發'], 20 + round(310645 * 0.2))
        self.assertEqual(self.scores['展'], 20 + round(310645 * 0.1))
        self.assertEqual(self.scores['嘩'], 20)

    def test_the_scores_of_the_partners(self):
        # R3: 臟 has a larger score than 髒: 20 + 3106, so 2 + 11. 學 has the highest score, so 19 at most.
        self.assertEqual([self.scores[character] for character in '髒臟脏'], [23, 3126, 13])
        self.assertEqual([self.scores[character] for character in '学哗'], [19, 6])
        # 里 has an own amount, and 裡 is its partner in the other direction.
        self.assertEqual([self.scores[character] for character in '里裡'], [331, 10])
        # No partner with an amount, and a character that the table does not have
        for character in '這这一':
            self.assertNotIn(character, self.scores)

    def test_the_library_has_the_same_scores(self):
        known, rest = script.character_scores(script.read_model(ROOT / 'txt/artificial_model.sqlite'), self.tables)
        self.assertTrue(rest)
        scores = sorted((character, score) for character, score in (known | rest).items() if score)
        value = 0xcbf29ce484222325
        for byte in ''.join(f'{character}\t{score}\n' for character, score in scores).encode():
            value = (value ^ byte) * 0x100000001b3 % 2 ** 64
        rust = (ROOT / 'src/han/scores/tests.rs').read_text(encoding='utf-8-sig')
        self.assertIn(f'ARTIFICIAL_MODEL: (usize, u64) = ({len(scores)}, {value:#x});', rust)

    def test_the_files(self):
        with tempfile.TemporaryDirectory(prefix='lime-繁簡-') as name:
            folder = Path(name)
            with contextlib.closing(sqlite3.connect(folder / 'model #1.db')) as db, db:
                db.execute('CREATE TABLE ngram(context, word, basescore)')
                db.executemany("INSERT INTO ngram VALUES('',?,?)", WORDS.items())
                db.executemany('INSERT INTO ngram VALUES(?,?,?)', [('的', '國', -0.1), ('@su3', '你', -0.1), ('', '他', None)])
            (folder / 'notice.txt').write_text(MODEL_NOTICE, encoding='utf-8')
            arguments = ['', '', '--model', str(folder / 'model #1.db'), '--model-notice', str(folder / 'notice.txt')]
            results = []
            for output in (folder / 'a', folder / 'b/c'):
                arguments[1] = str(output)
                with mock.patch.object(sys, 'argv', arguments), contextlib.redirect_stdout(io.StringIO()):
                    script.main()
                results.append({path.name: path.read_bytes() for path in output.iterdir()})
            model = hashlib.sha256((folder / 'model #1.db').read_bytes()).hexdigest()
        self.assertEqual(*results)
        files = results[0]
        for line in files['SHA256SUMS.txt'].decode().splitlines():
            value, name = line.split(' *')
            self.assertEqual(hashlib.sha256(files[name]).hexdigest(), value)
        text = files['hanconvert.txt'].decode()
        self.assertTrue(text.startswith('# ') and text.endswith('\n'))
        self.assertNotIn('\r', text)
        lines = [tuple(line.split('\t')) for line in text[:-1].split('\n') if not line.startswith('# ')]
        self.assertEqual(lines, [(name, character, str(value)) for name, character, value in self.rows])
        for part in (han.COMMIT, model, 'Apache License 2.0', 'CC BY 4.0'):
            self.assertIn(part, text)
        notice = files['NOTICE.txt'].decode('utf-8-sig')
        for part in ('END OF TERMS AND CONDITIONS', '4. Redistribution.', 'the license of the model', 'CC BY 4.0', han.COMMIT):
            self.assertEqual(notice.count(part), 1 if part != 'CC BY 4.0' else 2, part)
        self.assertNotIn('1. Other', notice)

    @unittest.skipUnless(MODEL and PACKAGES, 'needs LIME_MODEL and LIME_PACKAGES')
    def test_the_finished_files_have_the_same_scores(self):
        known, _ = script.character_scores(script.read_model(MODEL), self.tables)
        equal, checked = set(), 0
        for path in sorted(Path(PACKAGES).glob('cj*.limedb')):
            with zipfile.ZipFile(path) as archive, tempfile.TemporaryDirectory() as folder:
                file = Path(archive.extract(*archive.namelist(), folder))
                with contextlib.closing(sqlite3.connect(file)) as db:
                    table, = db.execute("SELECT name FROM sqlite_master WHERE name IN ('cj','cj5')").fetchone()
                    codes = {}
                    for code, word, score in db.execute(f'SELECT code,word,basescore FROM {table} ORDER BY basescore DESC,_id'):
                        codes.setdefault(code, []).append((word, score))
            for code, rows in codes.items():
                equal.update(word for word, score in rows if known.get(word) == score)
                places = [word in known for word, _ in rows if unicodedata.category(word[0]) != 'Co']
                # A character without an amount has another rule in these files. It cannot change the characters before it.
                if table == 'cj' and places == sorted(places, reverse=True):
                    wanted = [None if unicodedata.category(word[0]) == 'Co' else known.get(word, 0) for word, _ in rows]
                    for (word, score), value in zip(rows, lime_values.with_private(wanted), strict=True):
                        if word in known:
                            self.assertEqual(score, value, (path.name, code, word))
                            checked += 1
        print(f'{len(equal)} of {len(known)} characters have a row with exactly this score. {checked} rows of cj fit with the rule R4.')
        self.assertGreater(checked, 0)


if __name__ == '__main__':
    unittest.main()
