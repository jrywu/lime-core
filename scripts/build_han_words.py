# Purpose: build src/han/words.bin, the words of the 繁簡 conversion, from the word lists of OpenCC 1.4.2 and from
#   src/han/words.txt. A word wins over the single characters. No row comes from the conversion of Apple, or from a table
#   of LIME or DIME.
# Use: python scripts/build_han_words.py [<folder with the source of OpenCC 1.4.2>]
#   Without a folder, the script reads the files from GitHub into the memory. It writes no other file.
#   It refuses a file with a different SHA-256. The same input always gives the same bytes.
#   Run it again after a change of words.txt, of corrections.txt, or of table.rs. Then run tests/test_han_words.py and
#   cargo test.
#   python scripts/build_han_words.py --list  writes the rows of words.bin to the standard output, for a review.
# Rules:
#   1. 簡 to 繁 is the first choice of STPhrases.txt, and then the forms of Taiwan (TWVariants.txt, TWVariantsPhrases.txt).
#   2. 繁 to 簡 is the first choice of TSPhrases.txt. TWVariantsRevPhrases.txt and STPhrases.txt from the right to the left
#      add the words that TSPhrases.txt does not have.
#   3. A part [forms] of words.txt has two forms of one character. A row takes the form of lime-core.
#   4. A part [words] of words.txt replaces a row or adds a row. A row with one character replaces the result of table.rs,
#      but only for the conversion with words. The rows of [inner words] also win inside a longer row of OpenCC.
#   5. A part [products] makes a row from each entry on the left with each entry on the right.
#   6. The result of a word is also a word, and it does not change. So a text that already has the wanted form stays.
#   7. A row with a character outside the BMP stays out. A row always has the same length on both sides.
#   8. A row stays only if it is necessary: the shorter rows and the single characters give another result, or the row
#      stops a wrong word that starts inside it and ends after it.
#   9. 簡 to 繁 does not change a character that exists only in 繁, for example 祕 and 樑. The person already typed 繁 there.
#      These are the characters that the table 繁 to 簡 also changes, if no result of 繁 to 簡 has them. (幺麽小丑 has 麽.)
# Format of words.bin: all numbers are unsigned, have 16 bits, and are little-endian. The parts have no space between them.
#   For each direction (繁 to 簡, then 簡 to 繁):
#     the number of first characters, and the longest length N
#     for each length from 1 to N: the number of rows with a result, and the number of rows without a result
#     for each first character, in order: the character, and a bit for each length of its rows (bit 0 is the length 1)
#     for each length from 1 to N: the rows with a result, and then the rows without a result, each in the order of their
#       words. A row has the word, and then its result. The result of a row without a result is the result of its single
#       characters. These are the rows of the length 1, and then table.rs.
import hashlib
import struct
import sys
import urllib.request
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(ROOT / "scripts"))
import build_han_table as characters

DATA = ROOT / "src/han/words.bin"
RULES = ROOT / "src/han/words.txt"
FILES = {
    "data/dictionary/STPhrases.txt": "f6eab5e5c6dd7640597878d3dfc6599ee1279d2bc91561eadd8e114194e2925a",
    "data/dictionary/TSPhrases.txt": "362fa1b9a7d6edd04b462a32e12c9fef3adae822ab1dee9c83561cc37c06cb1f",
    "data/dictionary/TWVariants.txt": "e187278e119c427ca561180ac5da5b20e9f8681190458f35c327ce499e95a6a5",
    "data/dictionary/TWVariantsPhrases.txt": "36df033675a2e9152927fa8419f0732a061cb4909c5060f25a5cfc9b08ffff06",
    "data/dictionary/TWVariantsRevPhrases.txt": "5ebfb4bdc938c2b14e01ace378988d5d3dc12462b3496ef1d424951ccd371256",
}
DIRECTIONS = ("繁 to 簡", "簡 to 繁")
KINDS = ("forms", "words", "inner words", "products")


def sources(folder=None):
    """The text of the files, after the check of their SHA-256."""
    texts = []
    for name, wanted in FILES.items():
        if folder:
            data = (Path(folder) / name).read_bytes()
        else:
            with urllib.request.urlopen(characters.ADDRESS + name, timeout=60) as answer:
                data = answer.read()
        if hashlib.sha256(data).hexdigest() != wanted:
            raise SystemExit(f"{name} is not the file of OpenCC 1.4.2.")
        texts.append(data.decode("utf-8"))
    return texts


def rows(text):
    """Each line that is not a comment has a key, a tab, and one or more choices. The first choice counts."""
    lines = (line.split("\t") for line in text.splitlines() if line and not line.startswith("#"))
    return {key: choices.split(" ")[0] for key, choices in lines}


def entries(line):
    """The entries of a line. An entry without the sign > has no result yet."""
    result = [tuple(entry.split(">")) if ">" in entry else (entry, None) for entry in line.split(" ")]
    if any(len(entry) != 2 or not entry[0] or len(entry[0]) != len(entry[1] or entry[0]) for entry in result):
        raise SystemExit(f"A wrong line in words.txt: {line}")
    return result


def rules(text):
    """The parts of words.txt for each direction. A product is a pair of lists."""
    parts = {f"[{direction}: {kind}]": [] for direction in DIRECTIONS for kind in KINDS}
    part = name = None
    for line in text.splitlines():
        if line.startswith("["):
            name, part = line, parts[line]
        elif line and not line.startswith("#"):
            if "products" in name:
                left, right = line.split(" + ")
                part.append((entries(left), entries(right)))
            else:
                part.extend(entries(line))
    for name, part in parts.items():
        if "products" not in name:
            keys = part if "forms" in name else [key for key, _ in part]
            if len(set(keys)) != len(keys) or any(result is None for _, result in part):
                raise SystemExit(f"{name} has an entry two times, or an entry without a result.")
    return [[parts[f"[{direction}: {kind}]"] for kind in KINDS] for direction in DIRECTIONS]


def replace(table, text):
    return "".join(table.get(character, character) for character in text)


def convert(base, words, text, longest=16):
    """The longest word at each place wins. A place without a word takes the single character."""
    output, place = [], 0
    while place < len(text):
        for length in range(min(longest, len(text) - place), 1, -1):
            word = text[place : place + length]
            if word in words:
                output.append(words[word])
                place += length
                break
        else:
            output.append(base.get(text[place], text[place]))
            place += 1
    return "".join(output)


def necessary(base, wanted):
    """Rule 8."""
    kept = {}
    for word in sorted(wanted, key=lambda word: (len(word), word)):
        if len(word) > 1 and convert(base, kept, word) != wanted[word]:
            kept[word] = wanted[word]
    while True:
        starts = defaultdict(list)
        for word, result in kept.items():
            for length in range(1, len(word)):
                starts[word[:length]].append(result[:length])
        more = {
            word: result
            for word, result in wanted.items()
            if word not in kept
            and any(start != result[place:] for place in range(1, len(word)) for start in starts.get(word[place:], ()))
        }
        # A row that stops a word can also change a longer word.
        kept |= more
        more |= {word: result for word, result in wanted.items() if len(word) > 1 and convert(base, kept, word) != result}
        if not more:
            return kept
        kept |= more


def wanted_rows(texts, simplified):
    """The rows of OpenCC for both directions."""
    simple, taiwan_simple, taiwan, taiwan_words, back = map(rows, texts)
    to_traditional = {key: convert(taiwan, taiwan_words, result) for key, result in simple.items()}
    to_simplified = {}
    for key in simple:
        to_simplified.setdefault(to_traditional[key], key)
    # OpenCC writes 着 for the sign of an action, so 著 in its result is really 著.
    literary = simplified | {"著": "著"}
    for key, result in back.items():
        to_simplified[key] = replace(literary, result)
    for key, result in taiwan_simple.items():
        to_simplified[key] = to_simplified[replace(taiwan, key)] = result
    return to_simplified, to_traditional


def directions(texts, text):
    """The single characters of table.rs, those with words, all rows, and the necessary rows. For both directions."""
    singles = characters.read_table()
    answers = []
    for name, single, wanted, parts in zip(DIRECTIONS, singles, wanted_rows(texts, singles[0]), rules(text)):
        forms, words, inner, products = parts
        stay = singles[0].keys() & single.keys() - set("".join(answers[0][2].values())) if answers else ()
        base = single | {key: key for key in stay} | {key: result for key, result in words if len(key) == 1}
        forms, used, complete = set(forms), set(), {}
        for key, result in wanted.items():
            if len(key) > 1:
                pairs = [(single.get(old, old), new) for old, new in zip(key, result, strict=True)]
                used.update(forms.intersection(pairs))
                result = "".join(pair[0] if pair in forms else pair[1] for pair in pairs)
                for word, new in inner:
                    for place in range(len(key)):
                        if key.startswith(word, place) and not result.startswith(new, place):
                            used.add(word)
                            result = result[:place] + new + result[place + len(word) :]
                complete[key] = result
        own = {key: result for key, result in words + inner if len(key) > 1}
        used.update(key for key, result in words if complete.get(key, result) != result or len(key) == 1)
        complete |= own
        for left, right in products:
            sides = [[(key, result or convert(base, complete, key)) for key, result in side] for side in (left, right)]
            for start, first in sides[0]:
                for end, last in sides[1]:
                    complete.setdefault(start + end, first + last)
        complete = {result: result for result in complete.values()} | complete
        complete = {key: result for key, result in complete.items() if max(map(ord, key + result)) <= 0xFFFF}
        kept = necessary(base, complete)
        used.update(key for key in own if key in kept and key not in wanted)
        useless = {">".join(entry) for entry in forms | set(words + inner) if entry not in used and entry[0] not in used}
        useless |= {">".join(entry) for entry in words if single.get(entry[0], entry[0]) == entry[1] and len(entry[0]) == 1}
        if useless:
            raise SystemExit(f"These entries of {name} have no effect: {' '.join(sorted(useless))}")
        answers.append((single, base, complete, kept))
    return answers


def binary(answers):
    data = bytearray()
    number = lambda *values: data.extend(struct.pack(f"<{len(values)}H", *values))
    for single, base, _, words in answers:
        table = {key: result for key, result in base.items() if single.get(key, key) != result} | words
        plain = {key for key, result in words.items() if replace(base, key) == result}
        longest = max(map(len, table))
        groups = [
            sorted(key for key in table if len(key) == length and (key in plain) == same)
            for length in range(1, longest + 1)
            for same in (False, True)
        ]
        first = defaultdict(int)
        for key in table:
            first[key[0]] |= 1 << len(key) - 1
        number(len(first), longest, *map(len, groups))
        for key, bits in sorted(first.items()):
            number(ord(key), bits)
        for keys in groups:
            for key in keys:
                data.extend((key if key in plain else key + table[key]).encode("utf-16-le"))
    return bytes(data)


def read(data):
    """The rows of words.bin: a dictionary for each direction."""
    numbers = struct.unpack(f"<{len(data) // 2}H", data)
    place, tables = 0, []
    for base in characters.read_table():
        first, longest = numbers[place : place + 2]
        counts = numbers[place + 2 : place + 2 + 2 * longest]
        place += 2 + 2 * longest + 2 * first
        table = {}
        for group, count in enumerate(counts):
            length, plain = group // 2 + 1, group % 2
            for _ in range(count):
                size = length if plain else 2 * length
                row = "".join(map(chr, numbers[place : place + size]))
                table[row[:length]] = replace(base, row) if plain else row[length:]
                if length == 1:
                    base[row[0]] = row[1]
                place += size
        tables.append(table)
    if place != len(numbers):
        raise SystemExit("words.bin has a wrong size.")
    return tables


if __name__ == "__main__":
    if sys.argv[1:] == ["--list"]:
        sys.stdout.reconfigure(encoding="utf-8")
        for name, table in zip(DIRECTIONS, read(DATA.read_bytes())):
            print(f"[{name}: {len(table)}]")
            for key, result in table.items():
                print(f"{key}\t{result}")
        sys.exit()
    if len(sys.argv) > 2:
        raise SystemExit("Use: build_han_words.py [--list | <folder with the source of OpenCC 1.4.2>]")
    made = directions(sources(*sys.argv[1:]), RULES.read_text(encoding="utf-8-sig"))
    DATA.write_bytes(binary(made))
    for name, (_, _, complete, words) in zip(DIRECTIONS, made):
        print(f"{name}: {len(complete)} words, {len(words)} necessary")
    print(f"{DATA.stat().st_size} bytes, SHA-256 {hashlib.sha256(DATA.read_bytes()).hexdigest()}")
