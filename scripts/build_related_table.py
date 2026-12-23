# Purpose: make the rows of the LIME table related (suggestions after a word) from the language model of DIME.
#   The model has its own license. The rows get this license too. Keep them out of the files with MIT rows.
#   Do not commit the generated rows.
# Use: python scripts/build_related_table.py <model lime.db> <output folder>
#   The folder gets related.tsv with the columns pword, cword, score, basescore. The script prints the SHA-256 value of the model.
# data/README.md explains the rules and the scale of basescore.
import argparse
import hashlib
import sqlite3
import sys
from collections import defaultdict
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import build_cangjie_tables as common

# Increase this number after a change of the rules.
RULES = 2
COLUMNS = ('pword', 'cword', 'score', 'basescore')
# The number of selected rows after a single character, and after a word of two or more characters. The common phrases come on top.
# The merge of lime-core must know the number of supplied rows, so LIME writes it as related_rows into its table lime_core.
CHARACTER_ROWS, WORD_ROWS = 54000, 25000
# LIME knows a phrase as a whole only from the row "first character + rest". All phrases of the model with this count in phrase.occ
# and at most LONGEST characters get this row. They do not count for the limits.
COMMON, LONGEST = 10, 4
# The first suggestions of each single character are always in the table. No word has more than MOST suggestions.
FIRST, MOST = 5, 100
# Two words that follow each other get a lower weight than the parts of one phrase: after a single character, and after a longer word.
CHARACTER_WEIGHT, WORD_WEIGHT = 0.1, 0.3
# After a word, a longer suggestion saves more keys. Its value is multiplied by its length to this power.
LENGTH_POWER = 0.5
# The model has some simplified and Japanese forms from its texts. The rows get the traditional form.
FORMS = str.maketrans('会値内没爲産説诗', '會值內沒為產說詩')
# basescore is the probability of the pair multiplied by this number.
SCALE = 10 ** 8


def probabilities(model):
    """The value of each pair, and the phrases of the model. The value is the probability, but after a word also LENGTH_POWER counts.
    A pair from more than one part of the model keeps the highest value."""
    result = {}

    def add(first, second, value):
        first, second = first.translate(FORMS), second.translate(FORMS)
        if len(first) > 1:
            value *= len(second) ** LENGTH_POWER
        if first and second and value > result.get((first, second), 0):
            result[first, second] = value

    def rows(condition):
        return model.execute(f'SELECT context,word,basescore FROM ngram WHERE basescore IS NOT NULL AND {condition}')

    words = {word: 10 ** value for _, word, value in rows("context=''")}
    for word, probability in words.items():
        for i in range(1, len(word)):
            if i == 1 or word[:i] in words:
                add(word[:i], word[i:], probability)
    count = common.counts()
    characters = sum(amount for word, amount in count.items() if len(word) == 1)
    for context, word, value in rows("context<>'' AND context NOT LIKE '@%'"):
        if context[0] == '~':  # Two characters that follow each other. The value is relative to the first character.
            add(context[1:], word, count.get(context[1:], 0) / characters * 10 ** value)
        else:  # Two words that follow each other.
            add(context, word, (CHARACTER_WEIGHT if len(context) == 1 else WORD_WEIGHT) * words.get(context, 0) * 10 ** value)
    return result, {word.translate(FORMS) for word in words}


def build(model):
    values, words = probabilities(model)
    suggestions = defaultdict(list)
    for (first, second), value in values.items():
        suggestions[first].append((-value, second))
    pairs = {True: [], False: []}  # The key is True for a single character.
    for first, found in suggestions.items():
        for i, (value, second) in enumerate(sorted(found)[:MOST]):
            pairs[len(first) == 1].append((len(first) > 1 or i >= FIRST, value, first, second))
    selected = sorted(pairs[True])[:CHARACTER_ROWS] + sorted(pairs[False])[:WORD_ROWS]
    known = {pair[2:] for pair in selected}
    for word, amount in common.counts().items():
        pair = word[:1], word[1:]
        if amount >= COMMON and 2 <= len(word) <= LONGEST and word in words and pair not in known:
            selected.append((True, -values[pair], *pair))
    selected.sort(key=lambda pair: (pair[2], pair[1], pair[3]))
    return [(first, second, 0, max(1, round(-value * SCALE))) for _, value, first, second in selected]


def read_model(path):
    """The rows and the SHA-256 value of the model. The model does not change."""
    sha256 = hashlib.sha256(path.read_bytes()).hexdigest()
    model = sqlite3.connect(f'{path.resolve().as_uri()}?mode=ro&immutable=1', uri=True)
    try:
        return build(model), sha256
    finally:
        model.close()


def main():
    parser = argparse.ArgumentParser(description='Make the rows of the table related.')
    parser.add_argument('model', type=Path)
    parser.add_argument('folder', type=Path)
    args = parser.parse_args()
    args.folder.mkdir(parents=True, exist_ok=True)
    rows, sha256 = read_model(args.model)
    content = common.tsv(COLUMNS, rows)
    (args.folder / 'related.tsv').write_bytes(content)
    print('model', sha256)
    print('related', hashlib.sha256(content).hexdigest(), f'rows: {len(rows)}, words: {len({row[0] for row in rows})}')


if __name__ == '__main__':
    main()
