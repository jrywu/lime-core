"""Run the 連打 examples of LIME with lime-core, and measure the time and the memory with real files.

Purpose: the differences between LIME and the C functions of include/lime_ld.h. The tests are in
src/ld_ffi/tests/examples.rs. The script reads the source files, writes only to a folder in %TEMP%, and removes it.
No row of the model or of the tables goes into the repository. It works on Windows only.

Use:
  python -I scripts/evaluate_lime_ld.py --model MODEL --tables FOLDER --examples JSON --missing TSV [--part PART]

--model     a DIME model database
--tables    a folder with phoneticcomplete.db, phonetic.db, and cj.db from the folder Database of LIME
--examples  ldqp_examples.json of LIME
--missing   phrases that the model does not have, one in each line. A tab ends the phrase. The first line is the title.
--part      cases, missing, time, or show. Without it, the script runs the first three. `show` prints the results for the
            inputs in the environment variable LIME_LD_KEYS, with a comma between two inputs.
"""
import argparse
import os
import shutil
import sqlite3
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# Sentences for the times. The keys come from the tables.
SENTENCES = [
    '今天天氣很好我們去公園散步', '明天下午三點在學校門口見面', '這個問題需要大家一起討論', '請你把資料寄到我的電子信箱',
    '台灣的夏天又熱又潮濕', '他昨天晚上看了一部電影', '我想要一杯熱咖啡和一塊蛋糕', '公司決定下個月搬到新的辦公室',
    '老師說這次考試不會太難', '火車因為下雨晚了二十分鐘', '你可以告訴我怎麼去車站嗎', '媽媽正在廚房準備晚餐',
]


def readings(database, table, tones):
    """The codes of each character, the most frequent character code first, and the codes of the phrases."""
    characters, phrases = {}, {}
    rows = database.execute(f"SELECT code,word FROM {table} WHERE word<>'' AND code<>'' ORDER BY basescore DESC,_id")
    for code, word in rows:
        (characters if len(word) == 1 else phrases).setdefault(word, []).append(code)
    return characters, phrases


def bare(code):
    return ''.join(key for key in code if key not in '3467 ')


def split(word, code, characters):
    """The codes of the characters that give the code of the phrase."""
    if not word:
        return [] if not code else None
    for one in characters.get(word[0], []):
        if code.startswith(bare(one)):
            rest = split(word[1:], code[len(bare(one)):], characters)
            if rest is not None:
                return [one] + rest
    return None


def keys(word, characters, phrases):
    for code in phrases.get(word, []):
        found = split(word, bare(code), characters)
        if found:
            return found
    if all(character in characters for character in word):
        return [characters[character][0] for character in word]
    return None


def toned(codes):
    # The first tone has the key Space.
    return ''.join(code if code[-1] in '3467' else code + ' ' for code in codes)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ('model', 'tables', 'examples', 'missing'):
        parser.add_argument('--' + name, type=Path, required=True)
    parser.add_argument('--part', choices=['cases', 'missing', 'time', 'show'])
    options = parser.parse_args()
    folder = Path(tempfile.mkdtemp(prefix='lime-ld-'))
    try:
        shutil.copyfile(options.model, folder / 'model.db')
        shutil.copyfile(options.examples, folder / 'ldqp_examples.json')
        for name in ('phoneticcomplete.db', 'phonetic.db', 'cj.db'):
            shutil.copyfile(options.tables / name, folder / name)
        database = sqlite3.connect(folder / 'phoneticcomplete.db')
        characters, phrases = readings(database, 'phonetic', True)
        database.close()
        database = sqlite3.connect(folder / 'cj.db')
        codes, _ = readings(database, 'cj', False)
        database.close()
        with open(folder / 'missing_keys.tsv', 'w', encoding='utf-8', newline='\n') as output:
            for line in options.missing.read_text(encoding='utf-8-sig').splitlines()[1:]:
                word = line.split('\t')[0]
                found = keys(word, characters, phrases)
                if found:
                    output.write(f'{word}\t{"".join(map(bare, found))}\t{toned(found)}\n')
                else:
                    print('No code:', word)
        with open(folder / 'sentences.tsv', 'w', encoding='utf-8', newline='\n') as output:
            for word in SENTENCES:
                found = [part for start in range(len(word)) for part in [characters[word[start]][0]]]
                output.write(f'{word}\t{"".join(map(bare, found))}\t{toned(found)}\t{"".join(codes[c][0] for c in word)}\n')
        parts = [options.part] if options.part else ['cases', 'missing', 'time']
        environment = dict(os.environ, LIME_LD_EXAMPLES=str(folder))
        for part in parts:
            command = ['cargo', 'test', '--release', '--locked', '--features', 'backup,continuous', '--',
                       '--ignored', '--exact', '--nocapture', f'ld_ffi::tests::examples::{part}']
            subprocess.run(command, cwd=ROOT, env=environment, check=True)
    finally:
        shutil.rmtree(folder)


if __name__ == '__main__':
    sys.stdout.reconfigure(encoding='utf-8')
    main()
