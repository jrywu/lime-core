# Purpose: check src/han/words.bin with an own converter, and check scripts/build_han_words.py.
# Use: python tests/test_han_words.py
#   The variable LIME_OPENCC can give a folder with the source of OpenCC 1.4.2. Without it, the test reads the files from
#   GitHub into the memory.
#   The converter below reads words.bin itself and goes through a tree of characters. The script and the library look for one
#   length after the other. src/han/tests.rs checks the C functions of the library with the same values and examples.
import os
import re
import struct
import sys
import unittest
import unittest.mock
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(ROOT / 'scripts'))
import build_han_table as characters
import build_han_words as script

EXAMPLES = ROOT / 'txt/han_words_examples.txt'
# The complete list and the necessary rows of each direction
COUNTS = [(89003, 1950), (96094, 28713)]


def rows_of(data):
    """The rows of words.bin for each direction, in their order. The header of the script describes the format."""
    text = data.decode('utf-16-le')
    place, answers = 0, []
    for _ in range(2):
        first, longest = map(ord, text[place : place + 2])
        counts = [ord(number) for number in text[place + 2 : place + 2 + 2 * longest]]
        place += 2 + 2 * longest
        lengths = {text[row]: ord(text[row + 1]) for row in range(place, place + 2 * first, 2)}
        place += 2 * first
        rows = []
        for length in range(1, longest + 1):
            for same in (False, True):
                size = length if same else 2 * length
                for _ in range(counts.pop(0)):
                    row = text[place : place + size]
                    rows.append((row[:length], None if same else row[length:]))
                    place += size
        answers.append((lengths, rows))
    assert place == len(text)
    return answers


class Converter:
    """The longest word from the left wins, and then the single character."""

    def __init__(self, single, rows):
        self.single = single | {word: result for word, result in rows if len(word) == 1}
        self.tree = {}
        for word, result in rows:
            node = self.tree
            for character in word:
                node = node.setdefault(character, {})
            node[''] = result or ''.join(self.single.get(character, character) for character in word)

    def convert(self, text):
        output, place = [], 0
        while place < len(text):
            node, end, found = self.tree, place, None
            while end < len(text) and text[end] in node:
                node, end = node[text[end]], end + 1
                found = node.get('', found)
            found = found or self.single.get(text[place], text[place])
            output.append(found)
            place += len(found)
        return ''.join(output)


def fnv(text):
    value = 0xCBF29CE484222325
    for byte in text.encode():
        value = (value ^ byte) * 0x100000001B3 & 0xFFFFFFFFFFFFFFFF
    return value


class HanWords(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.texts = script.sources(os.environ.get('LIME_OPENCC'))
        cls.rules = script.RULES.read_text(encoding='utf-8-sig')
        cls.data = script.DATA.read_bytes()
        cls.made = script.directions(cls.texts, cls.rules)
        cls.rows = rows_of(cls.data)
        singles = characters.read_table()
        cls.converters = [Converter(single, rows) for single, (_, rows) in zip(singles, cls.rows, strict=True)]

    def test_the_script_makes_the_same_bytes(self):
        self.assertEqual(script.binary(self.made), self.data)
        for table, (lengths, rows), converter in zip(script.read(self.data), self.rows, self.converters, strict=True):
            self.assertEqual({word: converter.convert(word) for word, _ in rows}, table)
            wanted = {}
            for word, _ in rows:
                wanted[word[0]] = wanted.get(word[0], 0) | 1 << len(word) - 1
            self.assertEqual(wanted, lengths)

    def test_the_rows_without_a_space_have_the_value_of_the_rust_test(self):
        rust = (ROOT / 'src/han/tests.rs').read_text(encoding='utf-8-sig')
        wanted = re.search(r'EVERY_WORD: .*?;\n', rust, re.DOTALL).group()
        for converter, (_, rows) in zip(self.converters, self.rows, strict=True):
            value = fnv(converter.convert(''.join(word for word, _ in rows)))
            self.assertIn(f'{len(rows)}, {value:#x}', wanted)

    def test_each_word_of_the_complete_lists_has_its_result(self):
        """The rows that are not in words.bin have no effect on a word."""
        for (_, _, complete, kept), converter, count in zip(self.made, self.converters, COUNTS, strict=True):
            self.assertEqual((len(complete), len(kept)), count)
            for word, result in complete.items():
                self.assertEqual(len(word), len(result))
                self.assertEqual(converter.convert(word), result, word)
                self.assertEqual(converter.convert(result), result, word)

    def test_a_character_that_exists_only_in_traditional_stays(self):
        """The person already typed 繁. 麽 is also a character of China (幺麽), so it is not in this group."""
        simplified, traditional = characters.read_table()
        both = simplified.keys() & traditional.keys()
        self.assertEqual(len(both), 33)
        self.assertEqual({old for old in both if self.converters[1].convert(old) != old}, {'麽'})

    def test_a_result_differs_from_opencc_only_with_a_reason(self):
        """Each difference is a pair of [forms], it is inside a word of words.txt, or it is in a name of TWVariantsPhrases."""
        simple, back, taiwan, taiwan_words, _ = [
            [line.split('\t') for line in text.splitlines() if line and line[0] != '#'] for text in self.texts
        ]
        taiwan = {old: new.split()[0] for old, new in taiwan}
        names = {new for _, new in taiwan_words}
        parts = script.rules(self.rules)
        for converter, rows, (forms, words, inner, _), changes in (
            (self.converters[0], back, parts[0], {}),
            (self.converters[1], simple, parts[1], taiwan),
        ):
            own = dict(words + inner)
            for word, choices in rows:
                wanted = ''.join(changes.get(character, character) for character in choices.split()[0])
                if max(word + wanted) > '\uffff' or len(word) == 1:
                    continue
                covered = {
                    place
                    for start in range(len(word))
                    for end in range(start + 1, len(word) + 1)
                    if word[start:end] in own
                    for place in range(start, end)
                }
                output = converter.convert(word)
                for place, pair in enumerate(zip(output, wanted, strict=True)):
                    if pair[0] != pair[1] and output not in names:
                        self.assertTrue(pair in forms or place in covered, (word, pair))

    def test_the_examples(self):
        text, part, counts = EXAMPLES.read_text(encoding='utf-8-sig'), None, [0, 0]
        for line in text.splitlines():
            if line.startswith('['):
                part = script.DIRECTIONS.index(line[1:-1])
            elif line and not line.startswith('#'):
                for entry in line.split(' '):
                    old, _, new = entry.partition('>')
                    self.assertEqual(self.converters[part].convert(old), new or old)
                    counts[part] += 1
        self.assertEqual(counts, [149, 549])

    def test_a_wrong_input_is_refused(self):
        head = '[簡 to 繁: words]\n'
        # An entry that is there two times, one without a result, and one with another length. Then a word without an effect.
        for wrong in ('头发>頭髮 头发>頭髮', '头发', '头发>頭', '发展>發展'):
            with self.assertRaises(SystemExit):
                script.directions(self.texts, head + wrong)
        with self.assertRaises(KeyError):
            script.rules('[another part]\n')
        name = next(iter(script.FILES))
        with unittest.mock.patch.dict(script.FILES, {name: '0' * 64}), self.assertRaises(SystemExit):
            script.sources(os.environ.get('LIME_OPENCC'))


if __name__ == '__main__':
    unittest.main()
