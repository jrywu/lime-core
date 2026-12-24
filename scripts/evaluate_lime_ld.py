"""Run the 連打 examples of LIME with lime-core, and measure the time and the memory with real files.

Purpose: the differences between LIME and the C functions of include/lime_ld.h. The tests are in
src/ld_ffi/tests/examples.rs. The script reads the source files, writes only to a folder in %TEMP%, and removes it.
No row of the model or of the tables goes into the repository. It works on Windows only.

Use:
  python -I scripts/evaluate_lime_ld.py --model MODEL --tables FOLDER --examples JSON --missing TSV [--texts CONLLU ...] [--part PART]

--model     a DIME model database
--tables    a folder with phoneticcomplete.db, phonetic.db, and cj.db from the folder Database of LIME
--examples  ldqp_examples.json of LIME
--missing   phrases that the model does not have, one in each line. A tab ends the phrase. The first line is the title.
--texts     texts with word borders for `characters`, instead of a list of frequent characters, for example the parts dev and test of UD Chinese-GSD. The model must
            not contain them.
--part      cases, missing, characters, time, short, or show. Without it, the script runs all but the last one. `short` has the places of
            phrases for their short code (快拼). `show` prints the results for the inputs in the environment variable
            LIME_LD_KEYS, with a comma between two inputs.
With LIME_LD_QUICK=1 in the environment, the sessions use 快拼. The model must then have the index of scripts/build_quick_index.py.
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


def first_characters(texts, model, characters):
    """The places of the texts where the user types two characters and wants the first one alone, with their number.

    The texts have word borders (CoNLL-U). Two groups have a word of one character: the two characters are the start of a
    phrase of the model, or they are not. The third group has the first character of a word that the model does not have.
    """
    database = sqlite3.connect(model)
    known = {word for word, in database.execute("SELECT word FROM ngram WHERE context='' AND length(word)>1")}
    database.close()
    starts = {word[:2] for word in known}
    found = {}
    for path in texts:
        for sentence in path.read_text(encoding='utf-8').split('\n\n'):
            words = [row.split('\t')[1] for row in sentence.splitlines() if row.split('\t')[0].isdigit()]
            for word, following in zip(words, words[1:] + ['']):
                pair = (word + following)[:2] if len(word) == 1 else word[:2]
                if len(pair) < 2 or any(character not in characters for character in pair):
                    continue
                if len(word) == 1:
                    group = 'one character, start of a phrase' if pair in starts else 'one character, no phrase'
                elif word not in known:
                    group = 'word that the model does not have'
                else:
                    continue
                found[group, *pair] = found.get((group, *pair), 0) + 1
    return found


def short_codes(texts, model, table):
    """The short codes of phrases with their number: the rows of the table with two keys, and the words of the texts.

    The code of a word of a text comes from the one reading that the model has for it.
    """
    database = sqlite3.connect(model)
    readings = {}
    for context, word in database.execute("SELECT context,word FROM ngram WHERE context LIKE '@%' AND length(word)>1"):
        parts = context[1:].split(' ')
        if len(parts) == len(word) and all(parts):
            readings.setdefault(word, set()).add(''.join(part[0] for part in parts))
    database.close()
    found = {}
    database = sqlite3.connect(table)
    for word, code in database.execute('SELECT DISTINCT word,code3r FROM phonetic WHERE length(word)=2 AND length(code3r)=2'):
        found['rows with two keys', code, word] = 1
    database.close()
    for path in texts:
        for row in path.read_text(encoding='utf-8').splitlines():
            parts = row.split('\t')
            if parts[0].isdigit() and 2 <= len(parts[1]) <= 8 and len(readings.get(parts[1], ())) == 1:
                word, code = parts[1], *readings[parts[1]]
                size = len(word) if len(word) < 5 else '5 to 8'
                key = f'words of texts, {size} characters', code, word
                found[key] = found.get(key, 0) + 1
    return found


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ('model', 'tables', 'examples', 'missing'):
        parser.add_argument('--' + name, type=Path, required=True)
    parser.add_argument('--part', choices=['cases', 'missing', 'characters', 'time', 'short', 'show'])
    parser.add_argument('--texts', type=Path, nargs='*', default=[])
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
        # The most frequent characters, with the start of a sentence after or before them. The character row with the
        # best score comes first in `characters`.
        database = sqlite3.connect(folder / 'phoneticcomplete.db')
        frequent = [word for word, in database.execute(
            'SELECT word FROM phonetic WHERE length(word)=1 GROUP BY word ORDER BY max(basescore) DESC,min(_id) LIMIT 200')]
        database.close()
        with open(folder / 'character_keys.tsv', 'w', encoding='utf-8', newline='\n') as output:
            for form, make in [('no tones', lambda c: ''.join(map(bare, c))), ('all tones', toned)]:
                for sentence in [] if options.texts else SENTENCES[::2]:
                    two = [characters[c][0] for c in sentence[:2]]
                    for word in frequent:
                        code = [characters[word][0]]
                        front = make(code)
                        for group, rest in [('one key', make(two)[:1]), ('one syllable', make(two[:1])), ('one phrase', make(two))]:
                            output.write(f'{form}, then {group}\t{word}\t{front}{rest}\t1\n')
                        output.write(f'{form}, after a phrase\t{sentence[:2]}{word}\t{make(two)}{front}\t1\n')
            for (group, one, two), count in sorted(first_characters(options.texts, folder / 'model.db', characters).items()):
                code = [characters[one][0], characters[two][0]]
                for form, make in [('no tones', lambda c: ''.join(map(bare, c))), ('all tones', toned)]:
                    output.write(f'{form}, {group}\t{one}\t{make(code)}\t{count}\n')
        with open(folder / 'short_keys.tsv', 'w', encoding='utf-8', newline='\n') as output:
            found = short_codes(options.texts, folder / 'model.db', folder / 'phoneticcomplete.db')
            for (group, code, word), count in sorted(found.items(), key=lambda one: (one[0][1], one[0])):
                output.write(f'{group}\t{word}\t{code}\t{count}\n')
        parts = [options.part] if options.part else ['cases', 'missing', 'characters', 'time', 'short']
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
