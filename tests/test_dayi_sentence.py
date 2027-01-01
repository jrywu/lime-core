# Purpose: the sentence of docs/test_dayi_sentence.md in 大易, with 智慧選字 and no data of a user.
# The test reads the 大易 table and the model at run time. The repository has no row and no code of the table.
#
# Use, on Windows only, after `cargo build --release`:
#   set LIME_DB=<a lime.db with the language model>
#   python tests/test_dayi_sentence.py -v
# LIME_CORE_DLL (default target/release/lime_core.dll) and DAYI_CIN (default %APPDATA%/DIME/Dayi.cin) are optional.
# The test skips if one of the three files is absent.
import ctypes as c
import os
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / 'scripts'))
from compare_selection import Library, Unit  # noqa: E402

SENTENCE = '車門的門片是一大片'


def paths():
    model = os.environ.get('LIME_DB')
    dll = os.environ.get('LIME_CORE_DLL', ROOT / 'target' / 'release' / 'lime_core.dll')
    table = os.environ.get('DAYI_CIN', Path(os.environ.get('APPDATA', '')) / 'DIME' / 'Dayi.cin')
    if sys.platform != 'win32' or not model or not all(Path(one).is_file() for one in (model, dll, table)):
        return None
    return dll, model, table


def read_cin(path):
    """{code: characters in the order of the table} and {character: its codes}"""
    data = Path(path).read_bytes()
    text = data.decode('utf-16' if data[:2] in (b'\xff\xfe', b'\xfe\xff') else 'utf-8-sig')
    lists, codes, inside = {}, {}, False
    for line in text.splitlines():
        if line.startswith('%chardef'):
            inside = 'begin' in line
            continue
        parts = line.split()
        if not inside or len(parts) < 2:
            continue
        code, word = parts[0].strip('"').lower(), parts[1].strip('"')
        if len(word) == 1 and word not in lists.setdefault(code, []):
            lists[code].append(word)
            codes.setdefault(word, []).append(code)
    return lists, codes


@unittest.skipUnless(paths(), 'set LIME_DB, build the library, and install a 大易 table')
class DayiSentence(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        dll, model, table = paths()
        cls.lists, cls.codes = read_cin(table)
        cls.library = Library(dll, model)

    @classmethod
    def tearDownClass(cls):
        cls.library.close()

    def convert(self, pick):
        """The text after each character. `pick` selects one of the codes of a character."""
        units = [('#d/' + code, self.lists[code], [], 0) for code in (pick(self.codes[one], key=len) for one in SENTENCE)]
        # The shared Library gives the selected places of each new result.
        results = self.library.type(units, 0, set())
        selected, texts = [0] * len(units), []
        for end, (ok, _, _, _, found) in enumerate(results, 1):
            self.assertTrue(ok)
            for place, choice, _ in found:
                if place < end:
                    selected[place] = choice
            texts.append(''.join(units[i][1][selected[i]] for i in range(end)))
        return texts

    def test_longest_codes(self):
        self.assertEqual(self.convert(max)[-1], SENTENCE)

    # Known fault: 門 and 片 share a short code with 車, and the model prefers 車車 and 大車.
    # When this test passes, remove the decorator.
    @unittest.expectedFailure
    def test_shortest_codes(self):
        self.assertEqual(self.convert(min)[-1], SENTENCE)


if __name__ == '__main__':
    unittest.main()
