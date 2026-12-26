"""Measure LD and QP with single-character tables and the shared language model.

Purpose: supply the numbers for the choice of the search in docs/DESIGN_LD_QP.md, sections 3 and 9. This is throwaway measurement code.
The script opens the databases read-only. It writes text files to %TEMP% and removes them.
It compiles decoder.rs with rustc and runs it on one core.

Use:
  python scripts/ld_qp_prototype/run_ld_qp_prototype.py --lime PATH_TO_LIMEIME --model COPY_OF_LIME_DB

--lime   the LIME repository. The script reads the tables of commit be9fa5ad with `git show`.
--model  a DIME model database (table `ngram`, model version 3)
--shortcode  Array-shortcode.cin of the DIME installer (optional). It adds the short codes with a digit.
--only   run one part: qp, boundary, taps, or codes (Dayi two-key codes and Array short codes)
"""
import argparse
import io
import os
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import zipfile
from collections import defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
COMMIT = "be9fa5ad"
TONES = str.maketrans("", "", "3467 ")
COUNTS = {2: 500, 3: 250, 4: 250}
RANGE = {2: 10000, 3: 3000, 4: 3000}
# Everyday sentences for the count of taps. The slash separates the words for QP. The author wrote them for this test.
SENTENCES = """我/現在/在/公司 你/吃飯/了/嗎 明天/早上/見面 我們/一起/去/看/電影 今天/天氣/很/好 請/你/等/一下 我/已經/到/了
晚上/要/吃/什麼 謝謝/你/的/幫忙 這個/問題/很/重要 他/昨天/沒有/來/上課 媽媽/在/家/等/我 我/想/買/新/的/手機 會議/改/到/下午/三/點
你/什麼/時候/回家 路上/小心/開車 我/不/知道/怎麼/走 生日/快樂 祝/你/身體/健康 週末/有/空/嗎 這/家/餐廳/很/好吃 我/的/電腦/壞/了
請/把/資料/寄/給/我 老師/說/明天/要/考試 他們/正在/開會 可以/幫/我/一個/忙/嗎 外面/下雨/了 記得/帶/雨傘 我/覺得/這樣/比較/好
下班/以後/再/聯絡 小孩/已經/睡/了 火車/快/到/站/了 這/件/事情/不/急 我們/應該/早點/出發 你/看到/我/的/訊息/了/嗎 醫生/說/要/多/休息
今年/的/工作/很/多 台灣/的/水果/很/甜 請問/洗手間/在/哪裡 我/下/個/月/要/去/日本""".split()

# The clauses of the weather text in docs/SMART_SELECTION.md of DIME.
PASSAGE = """中央氣象署今天表示 受到東北季風影響 北部和東部地區明天可能出現短暫降雨 清晨氣溫將比今天低三度 氣象署提醒民眾外出時記得攜帶雨具
山區道路濕滑 請駕駛人減速慢行 交通局也將加派人力 維持車站周邊的交通秩序""".split()


def read_text(text, readings, codes):
    """Return the phonetic codes. The longest known word at each position gives the reading."""
    out = []
    while text:
        n = next((n for n in range(min(8, len(text)), 1, -1) if text[:n] in readings), 1)
        out += readings[text[:n]][0] if n > 1 else [codes[text[0]][0]]
        text = text[n:]
    return out


def save_code_sets(save, tables, codes, sample, readings, vocabulary, shortcode):
    """Write the tables and samples for the two-key Dayi mode and the Array short codes, and print the counts."""
    two = lambda c: c[0] + c[-1] if len(c) > 1 else c + " "
    dayi = [(c, w) for c, w in tables["dayi"] if len(w) == 1]
    array = [(c, w) for c, w in tables["array"] if len(w) == 1]
    # Digits select one place in a short-code row. The digit also ends the code. w + digit opens a symbol group.
    places = []
    if shortcode:
        text = Path(shortcode).read_bytes()
        text = text.decode("utf-16" if text[:2] in (b"\xff\xfe", b"\xfe\xff") else "utf-8-sig")
        rows = defaultdict(list)
        for line in text.split("%chardef begin")[1].split("%chardef end")[0].splitlines():
            parts = [x[1:-1] if len(x) > 2 and x[0] == x[-1] == '"' else x for x in line.split()]
            if len(parts) == 2:
                rows[parts[0].lower()].append(parts[1])
        for code, row in rows.items():
            if code not in ("w", "hg"):
                places += [(f"{code}{(i + 1) % 10}", w) for i, w in enumerate(row[:10]) if len(w) == 1 and w != "\u2394"]
    sets = {
        "dayi full codes, LD": (dayi, None), "dayi full codes, Space after each": ([(c + " ", w) for c, w in dayi], None),
        "dayi two keys, Space after one key": ([(two(c), w) for c, w in dayi], None),
        "dayi two keys, one key without Space": ([(two(c).strip(), w) for c, w in dayi], None),
        "array first row, LD": (array, None), "array shortest code, LD": (array, min), "array longest code, LD": (array, max),
        "array shortest code with digits, LD": (array + places, min),
        "array longest code, Space after each": ([(c + " ", w) for c, w in array], max),
    }
    names = []
    for number, (label, (rows, choose)) in enumerate(sets.items()):
        by = defaultdict(list)
        for c, w in rows:
            by[w].append(c)
        # Ignore symbol groups such as w1.
        code = lambda w: (choose(by[w], key=len) if choose else by[w][0])
        save(f"set{number}.tsv", rows)
        texts = [(g, w) for g, w in sample if g != "unscored"] + [("sentences", s.replace("/", "")) for s in SENTENCES] + [("passage", s) for s in PASSAGE]
        save(f"set{number}_sample.tsv", ((g, w, "\t".join(code(c) for c in w)) for g, w in texts if all(c in by for c in w)))
        names.append((number, label))
    save("sets.tsv", names)
    number = len(names)
    phonetic = [(c.translate(TONES), w) for c, w in tables["phonetic"] if len(w) == 1 and c.translate(TONES)]
    save(f"set{number}.tsv", phonetic)
    save(f"set{number}_sample.tsv", ((g, w, "\t".join(c.translate(TONES) for c in read_text(w, readings, codes["phonetic"]))) for g, w in texts))
    save("sets.tsv", names + [(number, "phonetic without tones, LD")])
    # Counts for the two-key codes.
    weight = {w: 10 ** b for w, b in vocabulary.items() if len(w) == 1}
    for label, form in (("full codes", lambda c: c), ("two-key codes", two)):
        groups, main_code = defaultdict(list), {}
        for c, w in dayi:
            if w not in groups[form(c)]:
                groups[form(c)].append(w)
            main_code.setdefault(w, form(c))
        total = sum(weight.get(w, 0) for w in main_code)
        order = {c: sorted(g, key=lambda w: -weight.get(w, 0)) for c, g in groups.items()}
        right = [sum(weight.get(w, 0) for w, c in main_code.items() if w in order[c][:n]) / total for n in (1, 5, 10)]
        sizes = sorted(len(g) for g in groups.values())
        print(f"dayi {label}: codes={len(groups)} median={sizes[len(sizes) // 2]} largest={sizes[-1]} ({max(groups, key=lambda c: len(groups[c]))}) "
              f"characters={len(main_code)} right first={right[0]:.1%} first5={right[1]:.1%} first10={right[2]:.1%}")
    one = {w for c, w in dayi if len(c) == 1}
    first_one = {w for w in one if next(c for c, x in dayi if x == w) and min(len(c) for c, x in dayi if x == w) == 1}
    print(f"dayi one-key characters={len(one)} share of text={sum(weight.get(w, 0) for w in first_one) / sum(weight.get(w, 0) for w in {w for _, w in dayi}):.1%}")
    full = {c for c, _ in dayi}
    pairs = {two(c) for c, _ in dayi if len(c) > 1}
    print(f"dayi codes with two keys={len(pairs)} also full codes={len(pairs & full)}")
    print("keys for each character by text share:", {label: round(sum(weight.get(w, 0) * len((choose or (lambda x, key: x[0]))([c for c in cs], key=len)) for w, cs in groups_of(rows).items())
          / sum(weight.get(w, 0) for w in groups_of(rows)), 2) for label, (rows, choose) in sets.items()})
    codes_a = sorted({c for c, _ in array})
    print("array codes that start a longer code:", {n: f"{sum(any(x.startswith(c) and x != c for x in codes_a[i + 1:i + 2]) for i, c in enumerate(codes_a) if len(c) == n)} of {sum(len(c) == n for c in codes_a)}" for n in (1, 2, 3, 4)},
          "characters with codes of several lengths:", sum(len({len(c) for c in cs}) > 1 for cs in groups_of(array).values()), "digit places:", len(places))


def groups_of(rows):
    out = defaultdict(list)
    for c, w in rows:
        out[w].append(c)
    return out


def table(lime, work, archive):
    data = subprocess.run(["git", "-C", lime, "show", f"{COMMIT}:Database/{archive}.zip"], check=True, capture_output=True).stdout
    with zipfile.ZipFile(io.BytesIO(data)) as source:
        member = next(n for n in source.namelist() if n.endswith(".db"))
        path = work / f"{archive}.db"
        path.write_bytes(source.read(member))
    db = sqlite3.connect(path)
    other = {"im", "related", "android_metadata", "sqlite_sequence", "sqlite_stat1", "sqlite_stat4"}
    name = next(n for n, in db.execute("SELECT name FROM sqlite_master WHERE type='table'") if n not in other)
    rows = [(c.lower(), w) for c, w in db.execute(f"SELECT code,word FROM {name} WHERE code<>'' AND word<>'' ORDER BY _id")]
    db.close()
    return rows


def pick(words, count):
    return [words[i * len(words) // count] for i in range(count)] if len(words) > count else words


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--lime", required=True)
    parser.add_argument("--model", required=True)
    parser.add_argument("--shortcode", help="Array-shortcode.cin of the DIME installer, for the part 'codes'")
    parser.add_argument("--only", choices=["qp", "boundary", "taps", "codes", "dump"], help="Run only one part. dump writes dump.tsv for scripts/evaluate_ld_core.py.")
    parser.add_argument("--keep", help="Copy the text files to this folder.")
    args = parser.parse_args()
    sys.stdout.reconfigure(encoding="utf-8")
    work = Path(tempfile.mkdtemp(prefix="ld_qp_proto_"))
    try:
        model = sqlite3.connect(f"{Path(args.model).resolve().as_uri()}?mode=ro", uri=True)
        words, readings = {}, {}
        for context, word, base in model.execute("SELECT context,word,basescore FROM ngram WHERE context LIKE '@%'"):
            if len(word) > 1 and (word not in readings or base > readings[word][1]):
                readings[word] = (context[1:].split(" "), base)
                words[word] = base
        vocabulary = dict(model.execute("SELECT word,basescore FROM ngram WHERE context=''"))
        words.update(vocabulary)
        pairs = model.execute("SELECT context,word,basescore FROM ngram WHERE context<>'' AND context NOT LIKE '@%' AND word NOT LIKE '@%'")

        def save(name, rows):
            (work / name).write_text("".join("\t".join(map(str, r)) + "\n" for r in rows), encoding="utf-8", newline="\n")

        save("words.tsv", sorted(words.items()))
        save("pairs.tsv", pairs)
        save("readings.tsv", ((w, c[1:]) for c, w in model.execute("SELECT context,word FROM ngram WHERE context LIKE '@%'") if len(w) > 1))
        tables = {im: table(args.lime, work, im) for im in ("phonetic", "dayi", "array", "phoneticcomplete", "dayiunip")}
        codes = {}
        for im in ("phonetic", "dayi", "array"):
            single = [(c, w) for c, w in tables[im] if len(w) == 1]
            save(f"{im}.tsv", single)
            codes[im] = defaultdict(list)
            for c, w in single:
                codes[im][w].append(c)
        prebuilt = defaultdict(set)
        for c, w in tables["phoneticcomplete"]:
            prebuilt[w].add(c.translate(TONES))
        common = sorted(prebuilt.keys() & {w for _, w in tables["dayiunip"]})
        sample = []
        for length, count in COUNTS.items():
            ranked = sorted((w for w in vocabulary if len(w) == length), key=lambda w: (-vocabulary[w], w))[:RANGE[length]]
            sample += [("model", w) for w in pick(ranked, count)]
            sample += [("prebuilt", w) for w in pick([w for w in common if len(w) == length], count)]
        # Common two-character phrases for which the model has only the lowest reading score, such as 你好.
        sample += [("unscored", w) for w in pick([w for w in common if len(w) == 2 and words.get(w, 0) <= -7.5], 500)]
        # Phrases of the prebuilt tables that the model does not contain. LD must combine them from parts.
        known = {c for c, in model.execute("SELECT word FROM ngram WHERE context=''") if len(c) == 1}
        outside = sorted(w for w in prebuilt.keys() | {w for _, w in tables["dayiunip"]} if w not in words and set(w) <= known)
        for length, count in {2: 250, 3: 125, 4: 125}.items():
            sample += [("outside", w) for w in pick([w for w in outside if len(w) == length], count)]
        print("prebuilt sample: phrases that the model does not have:", sum(1 for s, w in sample if s == "prebuilt" and w not in words))
        if args.only in (None, "codes"):
            save_code_sets(save, tables, codes, sample, readings, vocabulary, args.shortcode)
        for im in ("phonetic", "dayi"):
            rows = []
            for sentence in SENTENCES:
                parts = []
                for word in sentence.split("/"):
                    known = readings.get(word)
                    parts += known[0] if im == "phonetic" and known else [codes[im][c][0] for c in word]
                rows.append((sentence, " ".join(parts)))
            save(f"sentences_{im}.tsv", rows)
        for im in ("phonetic", "dayi", "array"):
            rows, missing, guessed, several = [], 0, 0, 0
            for group, word in sample:
                lists = [codes[im].get(c) for c in word]
                if not all(lists):
                    missing += 1
                    continue
                several += any(len(x) > 1 for x in lists)
                chosen = [x[0] for x in lists]
                if im == "phonetic":
                    # Use the reading of the model, then the reading of the prebuilt code, then the first row.
                    if word in readings and all(k in x for k, x in zip(readings[word][0], lists)):
                        chosen = readings[word][0]
                    else:
                        found, chosen_ok = [""], None
                        options = [[]]
                        for x in lists:
                            options = [o + [k] for o in options for k in x][:4096]
                        chosen_ok = next((o for o in options if "".join(o).translate(TONES) in prebuilt[word]), None)
                        guessed += chosen_ok is None and any(len({k.translate(TONES) for k in x}) > 1 for x in lists)
                        chosen = chosen_ok or chosen
                rows.append((group, word, " ".join(chosen)))
            save(f"sample_{im}.tsv", rows)
            print(f"{im}: {len(rows)} sample phrases, {missing} skipped (character without a code), "
                  f"{several} with a character that has several codes, {guessed} with an uncertain reading")
        program = work / "decoder.exe"
        subprocess.run(["rustc", "--edition", "2024", "-O", str(HERE / "decoder.rs"), "-o", str(program)], check=True)
        sys.stdout.flush()
        subprocess.run([str(program), *([args.only] if args.only else [])], cwd=work, check=True)
        if args.keep:
            shutil.copytree(work, args.keep, dirs_exist_ok=True)
    finally:
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
