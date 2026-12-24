# Purpose: check src/han/table.rs with an own converter, and check scripts/build_han_table.py.
# Use: python tests/test_han_table.py
#   The variable LIME_OPENCC can give a folder with the source of OpenCC 1.4.2. Without it, the test reads the three
#   files from GitHub into the memory.
#   The converter below does not use the code of the script. It looks up one character at a time in the files of OpenCC,
#   for each character of Unicode. src/han/tests.rs checks the C functions of the library with the same values.
import os
import re
import sys
import unittest
import unittest.mock
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(ROOT / 'scripts'))
import build_han_table as script

EVERY_CHARACTER = [chr(number) for number in range(0x110000) if not 0xD800 <= number <= 0xDFFF]
# The accepted corrections, as the LIME document has them: a character and its result
TO_SIMPLIFIED = dict('著着 簷檐 痺痹 砲炮 暱昵 燄焰 徬彷 籐藤 燿耀 姪侄 歛敛 瑯琅 銲焊 賸剩 搾榨 慇殷 搆构 倣仿 濬浚 鼇鳌 餽馈 '
                     '毬球 燐磷 櫺棂 嬝袅 隄堤 撚捻 勗勖 跼局 唚吣 沍冱 睪睾 '
                     # The check with the official tables. Two equal characters mean that the character does not change.
                     '揹背 勦剿 彊强 啣衔 瘉愈 煖暖 婬淫 攷考 啗啖 傚效 嬾懒 羢绒 艸草 衹只 甦苏 糢模 伕夫 迆迤 玆兹 玨珏 螘蚁 鉋刨 槼规 紬绸 頴颖 騌鬃 '
                     '鰌鳅 讌宴 篠筱 穭稆 薹薹 薳薳 扞扞 碕碕 鉳鉳 錼錼 鍅鍅'.split())
TO_TRADITIONAL = dict('干乾 钟鐘 台台 杆桿 签簽 岩岩 湿濕 艳艷 污污 岳岳 占占 凶凶 虱虱 伙伙 祢祢 苧苧 哗嘩 凄淒'.split())


class Converter:
    def __init__(self, texts):
        self.first = [dict(re.findall(r'^([^#\s])\t(\S)', text, re.MULTILINE)) for text in texts]

    def character(self, direction, old):
        simplified, traditional, taiwan = self.first
        if direction == 1:
            new = TO_SIMPLIFIED.get(old) or simplified.get(old, old)
        else:
            new = traditional.get(old, old)
            new = TO_TRADITIONAL.get(old) or taiwan.get(new, new)
        # No character of the BMP leaves the BMP.
        return old if len(old.encode('utf-16-le')) < len(new.encode('utf-16-le')) else new

    def convert(self, direction, text):
        return ''.join(self.character(direction, old) for old in text)


def fnv(text):
    value = 0xCBF29CE484222325
    for byte in text.encode():
        value = (value ^ byte) * 0x100000001B3 & 0xFFFFFFFFFFFFFFFF
    return value


class HanTable(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.texts = script.sources(os.environ.get('LIME_OPENCC'))
        cls.changes = script.CORRECTIONS.read_text(encoding='utf-8-sig')
        cls.table = script.TABLE.read_bytes()

    def test_the_table_is_equal_to_the_other_converter(self):
        converter, rust = Converter(self.texts), (ROOT / 'src/han/tests.rs').read_text(encoding='utf-8-sig')
        wanted = re.search(r'EVERY_CHARACTER: .*?;\n', rust, re.DOTALL).group()
        for direction, rows, count in zip((1, 2), script.read_table(), (3078, 3873), strict=True):
            output = converter.convert(direction, EVERY_CHARACTER)
            self.assertEqual({old: new for old, new in zip(EVERY_CHARACTER, output) if old != new}, rows)
            self.assertEqual(len(rows), count)
            # The Rust test has the same value for the C functions.
            self.assertIn(f'{fnv(output):#x}', wanted)
        self.assertIn(f"{fnv(''.join(EVERY_CHARACTER)):#x}", wanted)

    def test_the_script_makes_the_same_bytes(self):
        for _ in range(2):
            self.assertEqual(script.source(script.build(self.texts, self.changes)), self.table)
        self.assertNotIn(b'\r', self.table)

    def test_the_corrections(self):
        self.assertEqual(list(script.corrections(self.changes)), [TO_SIMPLIFIED, TO_TRADITIONAL])
        self.assertEqual((len(TO_SIMPLIFIED), len(TO_TRADITIONAL)), (69, 18))
        # A correction without an effect, one with two characters, and two rows for one character
        for wrong in ('[繁 to 簡]\n發\t发\n', '[繁 to 簡]\n著\t着着\n', '[繁 to 簡]\n著\t着\n著\t著\n'):
            with self.assertRaises(SystemExit):
                script.build(self.texts, wrong)

    def test_a_different_input_is_refused(self):
        name = next(iter(script.FILES))
        with unittest.mock.patch.dict(script.FILES, {name: '0' * 64}), self.assertRaises(SystemExit):
            script.sources(os.environ.get('LIME_OPENCC'))


if __name__ == '__main__':
    unittest.main()
