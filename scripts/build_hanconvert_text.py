# Purpose: make hanconvert.txt. LIME 6 builds its database hanconvertv2.db from this file. The rows are the 繁簡 table of
#   lime-core, and the scores come from the language model of DIME. No row and no score comes from the present file of LIME.
# Use: python scripts/build_hanconvert_text.py <output folder> --model <model lime.db> --model-notice <NOTICE.txt>
#   NOTICE.txt is the notice that pack_lime_tables.py makes for the download files with the same model. This script takes the
#   section about the model from it. pack_lime_tables.py is on the branch jrywu/cangjie-tables.
#   The script writes hanconvert.txt, NOTICE.txt, and SHA256SUMS.txt into the output folder. The same input always gives the
#   same bytes. Do not commit these files or the model.
# Format of hanconvert.txt: UTF-8 without a byte order mark, and LF at the end of each line. A comment line begins with "# ".
#   Each other line has three fields with a tab between them. A character occurs one time in each kind of row at most:
#   TCSC    繁 and its result 簡, only if the character changes
#   SCTC    簡 and its result 繁, only if the character changes
#   SCORE   a character and its score, only if the score is above 0
#   The file has no row for a character outside the BMP, because LIME 6 reads one UTF-16 unit at a time.
# Scores: lime_values.py has the rules of the 倉頡 and 注音 files of LIME.
#   R1. The amount of a character is the sum of the probabilities of all words in the model that contain it.
#   R2. The score is 20 + 310,645 * amount / amount of 的, rounded.
#   R3. Only for this file: a character without an amount gets 2 + log2(score of its partner by R2), rounded down, and 19 at
#       most. The partner is the other character in a pair of src/han/table.rs. If there are several, the largest score
#       counts. A character without such a partner has the score 0.
#   R4. The rule for several rows of one code has no effect here, because each code has one row.
import argparse
import hashlib
import sqlite3
import sys
from contextlib import closing
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import build_han_table as han
import lime_values

HEAD = """\
# The 繁簡 table with scores, for hanconvertv2.db of LIME
# Conversion: Open Chinese Convert (OpenCC) 1.4.2, https://github.com/BYVoid/OpenCC, commit {commit}
#   Apache License 2.0. The data was changed: one character to one character, some rows left out, 87 corrections.
# Scores: calculated from the DIME language model (DIME 智慧選字詞庫), CC BY 4.0, https://creativecommons.org/licenses/by/4.0/
#   Changes: the probabilities of the words were added for each character and converted to whole numbers.
#   SHA-256 of the model: {model}
# NOTICE.txt has the license texts and the sources. Keep it with this file.
"""
NOTICE = """\
THE 繁簡 FILE OF LIME

本檔的繁簡對照取自 OpenCC 1.4.2，並經修改。授權：Apache License 2.0。
本檔的字頻分數由「DIME 智慧選字詞庫」計算而得，已換算為整數。授權：CC BY 4.0，https://creativecommons.org/licenses/by/4.0/
The conversion is from OpenCC 1.4.2, Apache License 2.0. Changes: one character to one character, some rows left out,
and 87 corrections.
The scores are calculated from the DIME language model ("DIME 智慧選字詞庫"), CC BY 4.0. Changes: the probabilities of the
words were added for each character and converted to whole numbers.
The authors of these projects did not make, examine, or approve this file.

------------------------------------------------------------------------
1. OpenCC (conversion)

Open Chinese Convert (OpenCC) 1.4.2, commit {commit}
https://github.com/BYVoid/OpenCC
Copyright 2010-2026 Carbo Kuo and contributors

{license}

------------------------------------------------------------------------
2. DIME 智慧選字詞庫 (scores)

{model}
"""
MODEL_SECTION = "4. DIME 智慧選字詞庫 (base scores)\n\n"


def read_model(path):
    """The score of each word in the language model. The model does not change."""
    with closing(sqlite3.connect(f"{Path(path).resolve().as_uri()}?mode=ro&immutable=1", uri=True)) as db:
        return dict(db.execute("SELECT word,basescore FROM ngram WHERE context='' AND basescore IS NOT NULL"))


def character_scores(words, tables):  # FILTER B-01
    """The score of each character with a score above 0: by R1 and R2, and by R3."""
    amounts = lime_values.character_amounts(words)
    highest = amounts[lime_values.MOST_COMMON]
    known = {character: lime_values.whole_number(amount, highest, 0) for character, amount in amounts.items()}
    partners = {}
    for table in tables:
        for pair in table.items():
            for character, partner in (pair, pair[::-1]):
                if character not in known and partner in known:
                    partners[character] = max(partners.get(character, 0), known[partner])
    rest = {character: min(lime_values.LOWEST - 1, lime_values.whole_number(0, highest, value)) for character, value in partners.items()}
    return known, rest


def file_rows(words, tables):
    known, rest = character_scores(words, tables)
    return [(name, character, value) for name, values in zip(("TCSC", "SCTC", "SCORE"), (*tables, known | rest), strict=True)
            for character, value in sorted(values.items()) if ord(character) <= 0xFFFF]  # FILTER H-01


def content(rows, model):
    lines = "".join(f"{name}\t{character}\t{value}\n" for name, character, value in rows)
    return (HEAD.format(commit=han.COMMIT, model=model) + lines).encode()


def notice(model_notice):
    """The license of OpenCC from THIRD_PARTY_NOTICES.md, and the section about the model."""
    text = (han.ROOT / "THIRD_PARTY_NOTICES.md").read_text(encoding="utf-8-sig")
    license_text = text.split("## OpenCC\n")[1].split("```text\n")[1].split("\n```")[0]
    _, model = model_notice.split(MODEL_SECTION)
    return NOTICE.format(commit=han.COMMIT, license=license_text, model=model.strip("\n")).encode("utf-8-sig")


def main():
    parser = argparse.ArgumentParser(description="Make the 繁簡 file of LIME 6.")
    parser.add_argument("folder", type=Path)
    parser.add_argument("--model", type=Path, required=True)
    parser.add_argument("--model-notice", type=Path, required=True)
    args = parser.parse_args()
    words, tables = read_model(args.model), han.read_table()
    rows = file_rows(words, tables)
    files = {
        "hanconvert.txt": content(rows, hashlib.sha256(args.model.read_bytes()).hexdigest()),
        "NOTICE.txt": notice(args.model_notice.read_text(encoding="utf-8-sig")),
    }
    args.folder.mkdir(parents=True, exist_ok=True)
    sums = "".join(f"{hashlib.sha256(data).hexdigest()} *{name}\n" for name, data in files.items())
    for name, data in {**files, "SHA256SUMS.txt": sums.encode()}.items():
        (args.folder / name).write_bytes(data)
    print(sums, end="")
    known, _ = character_scores(words, tables)
    parts = {name: [character for part, character, _ in rows if part == name] for name in ("TCSC", "SCTC", "SCORE")}
    by_model = sum(character in known for character in parts["SCORE"])
    print(*(f"{name}: {len(characters)} rows" for name, characters in parts.items()), sep="\n")
    print(f"{by_model} scores by R2, {len(parts['SCORE']) - by_model} by R3")


if __name__ == "__main__":
    main()
