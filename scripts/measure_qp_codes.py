"""Measure the QP codes that the built-in phrases of an ngram model would give.

Purpose: count QP codes and collisions for one open decision in docs/LD_QP.md.
The script opens each database read-only. It writes nothing.
A QP code is the first key of each syllable. The key set is the standard phonetic keyboard.
The `@reading` contexts of the model give the syllables of each phrase.

Use:
  python scripts/measure_qp_codes.py --model COPY_OF_LIME_DB --phonetic COPY_OF_PHONETIC_DB

--model     a DIME model database (table `ngram`, model version 3)
--phonetic  a LIME phonetic database (table `phonetic`)
"""
import argparse
import re
import sqlite3
import statistics
import sys
from collections import Counter, defaultdict
from pathlib import Path

TONES = str.maketrans("", "", "3467 ")


def connect(path):
    return sqlite3.connect(f"{Path(path).resolve().as_uri()}?mode=ro", uri=True)


def describe(groups):
    sizes = sorted(len(words) for words in groups.values())
    total = sum(sizes)
    single = sum(1 for size in sizes if size == 1)

    def within(limit):
        return 100 * sum(min(size, limit) for size in sizes) / total

    # The candidate position of a phrase within its code, seen by the average phrase.
    seen = sorted(size for size in sizes for _ in range(size))
    return (f"pairs={total} codes={len(sizes)} unique_codes={single} colliding_codes={len(sizes) - single} "
            f"pairs_in_collision={total - single} ({100 * (total - single) / total:.1f}%) "
            f"group_median={statistics.median(sizes)} group_max={sizes[-1]} "
            f"median_for_a_phrase={seen[len(seen) // 2]} top10={within(10):.1f}% top15={within(15):.1f}% top210={within(210):.1f}%")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--model", required=True)
    parser.add_argument("--phonetic", required=True)
    args = parser.parse_args()
    sys.stdout.reconfigure(encoding="utf-8")
    model, phonetic = connect(args.model), connect(args.phonetic)

    groups, readings, ld = defaultdict(set), Counter(), defaultdict(set)
    scores, skipped = {}, 0
    for context, word, score in model.execute("SELECT context,word,basescore FROM ngram WHERE context LIKE '@%'"):
        keys = context[1:].split(" ")
        if len(word) < 2:
            continue
        if len(keys) != len(word) or "" in keys:
            skipped += 1
            continue
        code = "".join(key[0] for key in keys)
        groups[code].add(word)
        ld["".join(keys).translate(TONES)].add(word)
        scores[code, word] = max(score, scores.get((code, word), float("-inf")))
        readings[word] += 1
    print(f"phrases with a reading: {len(readings)}, readings: {sum(readings.values())}, "
          f"phrases with more than one reading: {sum(1 for n in readings.values() if n > 1)}, skipped rows: {skipped}")
    print("all lengths:", describe(groups))
    for length in range(2, max(map(len, groups)) + 1):
        part = {code: words for code, words in groups.items() if len(code) == length}
        if part:
            keys = len({key for code in groups for key in code})
            print(f"length {length} (of {keys ** length} possible codes):", describe(part))
    print("LD codes without tones:", describe(ld))

    vocabulary = {word for (word,) in model.execute("SELECT DISTINCT word FROM ngram WHERE context='' AND length(word)>1")}
    chinese = {word for word in vocabulary if re.fullmatch(r"[\u3400-\u9fff\U00020000-\U0003ffff]+", word)}
    print(f"vocabulary phrases: {len(vocabulary)}, only Chinese characters: {len(chinese)}, "
          f"of those without a reading: {len(chinese - readings.keys())}")

    floor = min(scores.values())
    base = Counter(scores[code, word] for code in groups for word in groups[code])
    value, count = base.most_common(1)[0]
    print(f"most frequent base score: {value} in {count} pairs (lowest score {floor:.3f})")
    trusted = {code: {word for word in words if word in vocabulary} for code, words in groups.items()}
    print("only phrases that are also in the vocabulary:", describe({code: words for code, words in trusted.items() if words}))

    # LD learning looks up a front pick by character and takes the first row. Count the phrases that get another code.
    first, wrong_ld, wrong_qp, known = {}, 0, 0, 0
    for word, code in phonetic.execute("SELECT word,code FROM phonetic WHERE length(word)=1 ORDER BY _id"):
        first.setdefault(word, code)
    several = phonetic.execute("SELECT count(*) FROM (SELECT word FROM phonetic WHERE length(word)=1 "
                               "GROUP BY word HAVING count(DISTINCT code3r)>1)").fetchone()[0]
    for context, word in model.execute("SELECT context,word FROM ngram WHERE context LIKE '@%' AND length(word) BETWEEN 2 AND 4"):
        keys = context[1:].split(" ")
        front = [(first.get(char), key) for char, key in zip(word[:-1], keys)]
        if any(code is None for code, _ in front):
            continue
        known += 1
        wrong_ld += any(code.translate(TONES) != key.translate(TONES) for code, key in front)
        wrong_qp += any(code[0] != key[0] for code, key in front)
    print(f"characters with more than one code without tone: {several} of {len(first)}")
    print(f"readings of 2 to 4 characters: {known}; first-row lookup gives another LD code: {wrong_ld} ({100 * wrong_ld / known:.1f}%), "
          f"another QP code: {wrong_qp} ({100 * wrong_qp / known:.1f}%)")

    exact, no_tone = set(), defaultdict(int)
    for code, bare in phonetic.execute("SELECT code,code3r FROM phonetic WHERE word IS NOT NULL"):
        exact.add(code)
        no_tone[bare] += 1
    clash = [code for code in groups if code in no_tone or code in exact]
    phrases = sum(len(groups[code]) for code in clash)
    pairs = sum(map(len, groups.values()))
    print(f"QP codes that are also a syllable code without tone: {len(clash)}; phrases with such a code: {phrases} ({100 * phrases / pairs:.1f}%)")
    top = sorted(groups, key=lambda code: -len(groups[code]))[:8]
    print("largest groups:", [(code, len(groups[code])) for code in top])
    for code in ("sc", "sj"):
        words = sorted(groups[code], key=lambda word: -scores[code, word])
        print(f"{code}: {len(words)} phrases, first by score: {words[:10]}, syllable rows: {no_tone[code]}")
    if "你好" in groups["sc"]:
        words = sorted(groups["sc"], key=lambda word: -scores["sc", word])
        print("position of 你好 in sc by score:", words.index("你好") + 1)


if __name__ == "__main__":
    main()
