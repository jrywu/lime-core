# Purpose: calculate the basescore of LIME for the tables cj, cj5, and phonetic from the language model of DIME.
#   The order of the rows of cj and phonetic is given, and the values never contradict it. cj5 keeps its present first characters.
# Use: pack_lime_tables.py imports this file. data/README.md explains the rules.
import math
import re

# The value of 的, the most common character, is LOWEST + SCALE. This is the highest present value of LIME.
LOWEST, SCALE = 20, 310_645
MOST_COMMON = '的'
# These characters are common words. The amount of the word belongs to one reading.
WORD_READINGS = dict(pair.split() for pair in '''的 2k7,個 ek4,了 xk7,都 2.,著 5k7,種 5j/3,為 jo4,呢 sk7,嗎 a87,吧 187,喔 i,啊 87,將 ru;,更 e/4,給 eo3,
幾 ru3,分 zp,應 u/,喝 ck,啦 x87,得 2k7,一 u,不 1j4'''.replace('\n', '').split(','))
# Each reading of a character gets at least this part of the amount of the character.
SMALLEST_SHARE = 1 / 1000
ROUNDS = 6


def character_amounts(scores):
    """The amount of each character: the sum of the probabilities of all words that contain it."""
    amounts = {}
    for word, score in scores.items():
        for character in word:
            amounts[character] = amounts.get(character, 0) + 10 ** score
    return amounts


def whole_number(amount, highest, present):  # FILTER B-01
    """The basescore of an amount. Without an amount, a character with a present value stays below all others in the present order."""
    if amount:
        return LOWEST + round(SCALE * amount / highest)
    return 2 + math.floor(math.log2(present)) if present > 0 else 0


def reading_amounts(scores, readings, table):
    """The amount of each pair (code, character) of the table phonetic.

    readings: {word: a set of tuples with the code of each character}. table: the pairs of the table.
    A phrase with several readings is divided by the shares of the readings in the other phrases."""
    codes = {}
    for code, character in table:
        codes.setdefault(character, []).append(code)
    known, single, several, free = set(table), {}, [], {}
    for word, score in scores.items():
        if len(word) == 1:
            continue
        amount, found = 10 ** score, sorted(readings.get(word, ()))
        if len(found) == 1:
            for pair in zip(found[0], word):
                target, key = (single, pair) if pair in known else (free, pair[1])
                target[key] = target.get(key, 0) + amount
        elif found:
            several.append((word, amount, found))
        else:
            for character in word:
                free[character] = free.get(character, 0) + amount

    def shares(amounts):
        result = {}
        for character, its_codes in codes.items():
            total = sum(amounts.get((code, character), 0) for code in its_codes)
            for code in its_codes:
                result[code, character] = amounts.get((code, character), 0) / total if total else 1 / len(its_codes)
        return result

    amounts, unknown = single, {}
    for _ in range(ROUNDS):
        part, amounts, unknown = shares(amounts), dict(single), {}
        for word, amount, found in several:
            weights = [math.prod(part.get(pair, SMALLEST_SHARE) for pair in zip(codes_, word)) for codes_ in found]
            total = sum(weights)
            for codes_, weight in zip(found, weights):
                weight = weight / total if total else 1 / len(found)
                for pair in zip(codes_, word):
                    target, key = (amounts, pair) if pair in known else (unknown, pair[1])
                    target[key] = target.get(key, 0) + amount * weight
    part, result = shares(amounts), {}
    for character, its_codes in codes.items():
        word = 10 ** scores[character] if character in scores else 0
        rest = free.get(character, 0) + unknown.get(character, 0)
        main = WORD_READINGS.get(character)
        if main and main not in its_codes:
            raise ValueError(f'the table has no pair {main} {character}')
        found = {code: amounts.get((code, character), 0) + part[code, character] * (rest + (0 if main else word))
                 + (word if code == main else 0) for code in its_codes}
        total = sum(found.values())
        result.update(((code, character), max(amount, total * SMALLEST_SHARE)) for code, amount in found.items())
    return result


def model_readings(contexts):
    """{word: the codes of its characters} from the readings of the model. The context of a reading is @ and the codes."""
    result = {}
    for context, word in contexts:
        codes = tuple(context[1:].split(' '))
        if len(codes) == len(word) and all(codes):
            result.setdefault(word, set()).add(codes)
    return result


def in_order(values):
    """The values of one code in the given order. Rows with a higher value than a row before them get a common value."""
    groups = []
    for value in values:
        groups.append([math.log(value + 1), 1])
        while len(groups) > 1 and groups[-2][0] / groups[-2][1] < groups[-1][0] / groups[-1][1]:
            total, amount = groups.pop()
            groups[-1][0] += total
            groups[-1][1] += amount
    return [round(math.exp(total / amount) - 1) for total, amount in groups for _ in range(amount)]


def with_private(values):
    """The same for a code with private-use characters. Their value is None. They get the value of the next normal character."""
    normal = iter(reversed(in_order([value for value in values if value is not None])))
    result, last = [], 0
    for value in reversed(values):
        if value is not None:
            last = next(normal)
        result.append(last)
    return result[::-1]


def with_first(rows, first):
    """The rows (word, value, with an amount in the model, normal pair) of one code of cj5 with the new values, in the new order.

    An extra pair stays below the highest normal character. Then the present first character gets the first place."""
    highest = max((value for _, value, amount, normal in rows if amount and normal), default=None)
    values = [(word, value if normal or highest is None else min(value, highest - 1)) for word, value, _, normal in rows]
    values.sort(key=lambda row: -row[1])
    if first is not None and values[0][0] != first:
        raised = [(word, values[0][1] + 1) for word, _ in values if word == first]
        values = raised + [row for row in values if row[0] != first]
    return values
