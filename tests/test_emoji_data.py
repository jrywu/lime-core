# Purpose: check scripts/build_emoji_data.py and its two files, src/emoji/emoji.bin and txt/emoji_rows.txt.
# Use: python tests/test_emoji_data.py
#   The variable LIME_EMOJI can give a folder with the three source files. Without it, the test reads them from the network
#   into the memory. The variable LIME_EMOJI_DB can give emoji.db of LIME, for a comparison of the old rows.
#   The reader below does not use the code of the script. src/emoji/tests.rs checks the functions of the library.
import contextlib
import json
import os
import re
import sqlite3
import struct
import sys
import unicodedata
import unittest
import unittest.mock
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(ROOT / 'scripts'))
import build_emoji_data as script


def read(data):
    """The rows and the words of the bytes, as the head of the script describes them"""
    magic, form, version, size, rows, words, places, text, notice, _ = struct.unpack('<8s8IQ', data[:48])
    assert (magic, form, version, size) == (b'LIMEEMOJ', 1, 170, len(data))
    row_part = data[48:48 + 12 * rows]
    word_part = data[48 + len(row_part):][:8 * (words + 1)]
    place_part = data[48 + len(row_part) + len(word_part):][:2 * places]
    texts = data[48 + len(row_part) + len(word_part) + len(place_part):]
    assert len(texts) == text + notice
    result = []
    for start, *lengths, group, number, zero in struct.iter_unpack('<I4B2H', row_part):
        assert zero == 0
        parts = []
        for length in lengths:
            parts.append(texts[start:start + length].decode())
            start += length
        result.append((*parts, group, number))
    numbers = [number for number, in struct.iter_unpack('<H', place_part)]
    entries = list(struct.iter_unpack('<2I', word_part))
    index = {texts[start:end].decode(): numbers[first:last] for (start, first), (end, last) in zip(entries, entries[1:])}
    assert len(index) == words
    return result, index, texts[text:].decode()


class EmojiData(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.texts = script.sources(os.environ.get('LIME_EMOJI'))
        cls.data = script.DATA.read_bytes()
        cls.rows, cls.index, cls.notice = read(cls.data)

    def test_the_script_makes_the_same_bytes(self):
        for _ in range(2):
            rows = script.build(self.texts)
            self.assertEqual(script.content(rows), self.data)
            self.assertEqual(script.listing(rows), script.ROWS.read_bytes())
        self.assertNotIn(b'\r', script.ROWS.read_bytes())

    def test_a_different_input_is_refused(self):
        name = next(iter(script.FILES))
        address, _ = script.FILES[name]
        with unittest.mock.patch.dict(script.FILES, {name: (address, '0' * 64)}), self.assertRaises(SystemExit):
            script.sources(os.environ.get('LIME_EMOJI'))

    def test_all_emoji_are_there(self):
        wanted = re.findall(r'^([0-9A-F ]+?) *; fully-qualified ', self.texts[0], re.MULTILINE)
        wanted = [''.join(chr(int(code, 16)) for code in codes.split()) for codes in wanted]
        wanted = [emoji for emoji in wanted if not re.search('[\U0001f3fb-\U0001f3ff]', emoji)]
        self.assertEqual([row[0] for row in self.rows], wanted)
        self.assertEqual((len(wanted), len(set(map(script.plain, wanted)))), (1914, 1914))
        # The script of LIME looks for the exact code. It misses these rows.
        exact = {''.join(chr(int(code, 16)) for code in record['hexcode'].split('-')) for record in json.loads(self.texts[1])}
        missed = [emoji for emoji in wanted if emoji not in exact]
        self.assertEqual(len(missed), 207)
        self.assertTrue(all('\ufe0f' in emoji for emoji in missed))
        self.assertLessEqual({'❤️', '☀️', '✈️'}, set(missed))

    def test_the_names_and_the_words(self):
        languages = [{script.plain(record['emoji']): record for record in json.loads(text)} for text in self.texts[1:]]
        found = [set() for _ in self.rows]
        for word, places in self.index.items():
            self.assertTrue(word and places == sorted(set(places)), word)
            for place in places:
                found[place].add(word)
        for (emoji, name_en, name_tw, group, version), words in zip(self.rows, found, strict=True):
            english, chinese = (records[script.plain(emoji)] for records in languages)
            self.assertEqual((name_en, name_tw, version), (english['label'], chinese['label'], round(english['version'] * 10)))
            self.assertIn(group, range(9))
            wanted = set()
            for text in (name_en, name_tw, *english.get('tags', []), *chinese.get('tags', [])):
                # Letters and digits, small and without accents
                text = ''.join(c for c in unicodedata.normalize('NFD', text.lower()) if unicodedata.category(c) != 'Mn')
                wanted.update(re.findall(r'[^\W_]+', text))
            wanted.update(c for tag in chinese.get('tags', []) for c in tag if '\u3400' <= c <= '\u9fff')
            self.assertEqual(words, wanted, emoji)
        self.assertEqual(list(self.index), sorted(self.index, key=str.encode))

    def test_two_forms_of_one_character(self):
        row = ('🇹🇼', 8, 20, 'flag: Taiwan', [], '旗子：臺灣', ['臺北', '台南', '神祕'])
        index = dict(script.index([row]))
        self.assertEqual({word.decode() for word in index}, {'flag', 'taiwan', '旗子', '台灣', '台北', '台南', '台', '北', '南', '神秘', '神', '秘'})
        # The name of the row does not change.
        self.assertEqual(read(script.content([row]))[0], [('🇹🇼', 'flag: Taiwan', '旗子：臺灣', 8, 20)])
        # No search word of the data has the other form.
        self.assertFalse([word for word in self.index if '臺' in word or '祕' in word])

    def test_the_accents_of_the_library(self):
        rust = (ROOT / 'src/emoji.rs').read_text(encoding='utf-8-sig')
        table = re.search(r'const ACCENTS: \[&str; 25\] = \[(.*?)\];', rust, re.DOTALL).group(1)
        wanted = {}
        for character in map(chr, (*range(0xC0, 0x250), *range(0x1E00, 0x1F00))):
            first, *marks = unicodedata.normalize('NFD', character)
            if marks and first.isascii() and first.islower():
                wanted.setdefault(first, set()).add(character)
        self.assertEqual({row[0]: set(row[1:]) for row in re.findall('"(.*?)"', table)}, wanted)

    def test_the_licenses(self):
        notices = (ROOT / 'THIRD_PARTY_NOTICES.md').read_text(encoding='utf-8-sig')
        for line in ('Copyright © 1991-2026 Unicode, Inc.', 'Copyright (c) 2017-2019 Miles Johnson'):
            self.assertIn(line, self.notice)
            self.assertIn(line, notices)

    @unittest.skipUnless(os.environ.get('LIME_EMOJI_DB'), 'emoji.db of LIME is not here.')
    def test_the_rows_of_lime_stay(self):
        path = Path(os.environ['LIME_EMOJI_DB']).resolve().as_uri() + '?mode=ro&immutable=1'
        with contextlib.closing(sqlite3.connect(path, uri=True)) as db:
            old = db.execute('SELECT value,name_en,name_tw,group_name,version*10,tags_en,tags_tw FROM emoji_data ORDER BY sort_order')
            old = old.fetchall()
        rows = {row[0]: row for row in script.build(self.texts)}
        # The file of LIME 6, and the one with the 207 other emoji
        self.assertIn(len(old), (1707, 1914))
        order = {emoji: number for number, emoji in enumerate(rows)}
        self.assertEqual([order[row[0]] for row in old], sorted(order[row[0]] for row in old))
        for emoji, name_en, name_tw, group, version, tags_en, tags_tw in old:
            _, number, new_version, *english, chinese, chinese_tags = rows[emoji]
            self.assertEqual((name_en, name_tw, group, round(version)), (english[0], chinese, script.GROUPS[number], new_version))
            self.assertEqual(sorted(filter(None, tags_en.split('|'))), sorted(english[1]))
            # LIME also adds each Chinese character of a tag.
            characters = {c for tag in chinese_tags for c in tag if '\u3400' <= c <= '\u9fff'}
            self.assertEqual(set(filter(None, tags_tw.split('|'))), characters.union(chinese_tags))


if __name__ == '__main__':
    unittest.main()
