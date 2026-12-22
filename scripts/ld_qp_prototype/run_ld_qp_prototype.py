"""Measure LD and QP with single-character tables and the shared language model.

Purpose: supply the numbers for design B in docs/LIME_CORE_LD_QP.md. This is throwaway measurement code.
The script opens the databases read-only. It writes text files to %TEMP% and removes them.
It compiles decoder.rs with rustc and runs it on one core.

Use:
  python scripts/ld_qp_prototype/run_ld_qp_prototype.py --lime PATH_TO_LIMEIME --model COPY_OF_LIME_DB

--lime   the LIME repository. The script reads the tables of commit be9fa5ad with `git show`.
--model  a DIME model database (table `ngram`, model version 3)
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
    parser.add_argument("--only", choices=["qp", "boundary", "taps"], help="Run only one part.")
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
        if args.keep:
            shutil.copytree(work, args.keep, dirs_exist_ok=True)
        subprocess.run([str(program), *([args.only] if args.only else [])], cwd=work, check=True)
    finally:
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
