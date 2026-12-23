# Purpose: find the readings of a phrase that are correct in Taiwan. The sources are two dictionaries of the Ministry of Education:
#   dict_concised_*.zip (國語辭典簡編本) and dict_revised_*.zip (重編國語辭典修訂本), from https://language.moe.gov.tw
#   Their license is CC BY-ND 3.0 TW. The script only compares readings. Do not commit the dictionaries or text from them.
# Use: from read_moe_dictionaries import read, right_codes
#   pack_lime_tables.py uses this file for the present codes of the 注音 phrases.
import collections
import io
import itertools
import re
import sys
import zipfile
from pathlib import Path
from xml.etree.ElementTree import iterparse

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import build_phonetic_tables as phonetic

SPREADSHEET = '{http://schemas.openxmlformats.org/spreadsheetml/2006/main}'
NUMBERS = '一二三四五六七八九'
COLUMNS = {'word': '字詞名', 'reading': '注音一式', 'other': '變體注音', 'place': '多音排序', 'meaning': '釋義'}
# The title of this column also contains the list of its values.
KIND = '變體類型'
# These readings are common in speech in Taiwan, but the dictionaries do not have them: character, reading, common reading.
SPOKEN = (('說', 'ㄕㄨㄟ', 'ㄕㄨㄛ'), ('暴', 'ㄆㄨ', 'ㄅㄠ'), ('給', 'ㄐㄧ', 'ㄍㄟ'), ('剖', 'ㄆㄡ', 'ㄆㄛ'), ('繫', 'ㄒㄧ', 'ㄐㄧ'), ('嚇', 'ㄏㄜ', 'ㄒㄧㄚ'))


def sheet(path):
    """The rows of the first sheet of the dictionary in a ZIP file. A row is a dictionary from the title to the text."""
    with zipfile.ZipFile(path) as archive:
        # The other spreadsheet explains the columns and is small.
        largest = max((item for item in archive.infolist() if item.filename.endswith('.xlsx')), key=lambda item: item.file_size)
        book = zipfile.ZipFile(io.BytesIO(archive.read(largest)))
    texts = []
    for _, item in iterparse(book.open('xl/sharedStrings.xml')):
        if item.tag == SPREADSHEET + 'si':
            texts.append(''.join(part.text or '' for part in item.iter(SPREADSHEET + 't')))
            item.clear()
    first = min(name for name in book.namelist() if name.startswith('xl/worksheets/sheet'))
    titles = None
    for _, item in iterparse(book.open(first)):
        if item.tag != SPREADSHEET + 'row':
            continue
        row = {}
        for cell in item:
            value = cell.find(SPREADSHEET + 'v')
            if value is not None:
                row[re.match('[A-Z]+', cell.get('r'))[0]] = texts[int(value.text)] if cell.get('t') == 's' else value.text
        item.clear()
        if titles is None:
            titles = row
        else:
            yield {titles[column]: text for column, text in row.items() if column in titles}


def codes(text, size):
    """The keys of each reading without tones, or None if the number of readings is not size."""
    keys, _ = phonetic.keys_and_characters()
    parts = text.split() if text else []
    if len(parts) != size or not all(set(part) <= set(keys) for part in parts):
        return None
    return tuple(phonetic.TONES.sub('', ''.join(keys[symbol] for symbol in part)) for part in parts)


def read(path):
    """Return the readings of each phrase, and the other readings (又音, 語音, 讀音, 或讀) of each pair of character and reading."""
    phrases, characters = collections.defaultdict(set), collections.defaultdict(list)
    for row in sheet(path):
        word, reading = row[COLUMNS['word']], codes(row.get(COLUMNS['reading']), len(row[COLUMNS['word']]))
        if len(word) > 1:
            phrases[word] |= {reading, codes(row.get(COLUMNS['other']), len(word))} - {None}
        elif reading:
            kind = next((text.strip() for title, text in row.items() if title.startswith(KIND)), '')
            characters[word].append((row.get(COLUMNS['place'], '').strip(), kind, reading[0], row.get(COLUMNS['meaning'], '')))
    others = collections.defaultdict(set)
    for character, rows in characters.items():
        places = {place: reading for place, _, reading, _ in rows}
        for _, kind, reading, meaning in rows:
            if not kind:
                continue
            # The meaning names the first reading: (一)之又音。
            named = re.search(rf'\(([{NUMBERS}])\)[^。]{{0,4}}之', meaning)
            if named:
                found = [places.get(str(NUMBERS.index(named[1]) + 1))]
            elif kind in ('語音', '讀音'):
                found = [other for _, other_kind, other, _ in rows if other_kind and other_kind != '又音']
            else:
                found = [places.get('1')]
            for other in set(found) - {None, reading}:
                others[character, reading].add(other)
                others[character, other].add(reading)
    return dict(phrases), dict(others)


def right_codes(word, readings, dictionaries):
    """All correct codes of a phrase: with all keys, and with the first key of each reading. No code has a tone.

    readings are the readings in McBopomofo. A dictionary can add a reading of the phrase, or another reading of a character."""
    choices = [{reading[i] for reading in readings} for i in range(len(word))]
    for phrases, _ in dictionaries:
        for reading in phrases.get(word, ()):
            for i, code in enumerate(reading):
                choices[i].add(code)
    spoken = {}
    for character, reading, other in SPOKEN:
        spoken.setdefault((character, *codes(reading, 1)), set()).update(codes(other, 1))
    for i, found in enumerate(choices):
        pairs = [(word[i], code) for code in found]
        choices[i] = found.union(*(others.get(pair, ()) for pair in pairs for _, others in [*dictionaries, ((), spoken)]))
    found = set(itertools.product(*choices))
    return {''.join(reading) for reading in found} | {''.join(code[0] for code in reading) for reading in found}
