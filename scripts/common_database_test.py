"""Measure the common database of DIME and LIME, and test the rules of the converter.

Purpose: this script supplies the measurements of docs/LIME_CORE_DBSERVER.md.
It is a prototype of the rules. It is not product code.

Use:   python scripts/common_database_test.py <DIME lime.db> <LIME lime.db>
           [--packages <LIME Database folder>] [--core <lime_core.dll>]

  fts      winsqlite3.dll can use the FTS4 table of LIME. A database with an
           unknown module stays usable.
  seed     size of the common database, and the time of an upgrade in place
  score    write cost of a score in cj for one pick
  sizes    size of the tables that DIME stores for LIME
  core     a lime_core.dll of the v3 schema opens the upgraded database
  convert  fixed cases, supplied packages without learning, generated learning
  rows     phrase rows of the supplied tables: can the core derive the code?

The inputs are not changed. All other files are in a temporary folder, which is
removed at the end. All data of the converter test is generated. The script uses
winsqlite3.dll, the same library as DIME.
"""
import argparse, ctypes, os, random, shutil, subprocess, sys, tempfile, time, zipfile
from restore_safety_test import Db, SqlError, copy, _ver

COMMON = 105
IM = ("array array10 cj cj4 cj5 custom dayi ecj ez hs phonetic pinyin scj tricode wb " +
      " ".join(f"imtable{i}" for i in range(2, 11))).split()
# Supplied phrase rows with a score. Only scj.limedb has such rows.
SUPPLIED = [("zxaa", "2000", 500), ("zxqe", "2000", 500)]
LIMIT = 1000000

def quote(text): return "'" + str(text).replace("'", "''") + "'"
def objects(db, schema="main"):
    return db.run(f"SELECT type,name,sql FROM {schema}.sqlite_master WHERE sql<>'' ORDER BY type='index',rowid")
def exists(db, name, schema="main"):
    return db.one(f"SELECT count(*) FROM {schema}.sqlite_master WHERE type='table' AND name={quote(name)}") != "0"

# ---- the common database

def upgrade(db, lime):
    """Add the tables of LIME to a v3 database in one transaction. Existing tables stay."""
    db.run(f"ATTACH {quote(lime)} AS s")
    db.run("BEGIN IMMEDIATE")
    have = {name for _, name, _ in objects(db)}
    for _, name, sql in objects(db, "s"):
        # idx_related_cword is a copy of related_idx_cword.
        if name in have or name.startswith(("sqlite_", "emoji_fts_")) or name == "idx_related_cword": continue
        db.run(sql)
        if name in ("related", "keyboard", "android_metadata"):
            db.run(f"INSERT INTO main.[{name}] SELECT * FROM s.[{name}]")
    db.run("INSERT OR REPLACE INTO metadata VALUES('ngram_schema','3')")
    db.run(f"PRAGMA user_version={COMMON}")
    db.run("COMMIT"); db.run("DETACH s")

def trial(dime, lime, common, folder):
    """A v3 database with learning and a Dayi table keeps all rows and gets the schema of the seed."""
    path = os.path.join(folder, "trial.db"); shutil.copy(dime, path); d = Db(path, 1000)
    d.run(f"ATTACH {quote(lime)} AS s")
    for name in ("dayi", "im", "dayi_idx_code"): d.run(d.one(f"SELECT sql FROM s.sqlite_master WHERE name='{name}'"))
    d.run("DETACH s"); d.run("CREATE INDEX [dayi_idx_code3r] ON [dayi] ([code3r])")
    for i in range(1000): d.run(f"INSERT INTO dayi(code,word,score) VALUES('a{i}','x{i}',{i % 5})")
    d.run("INSERT INTO im(code,title,desc) VALUES('dayi','version','dime-dayi-2-test')")
    d.run("UPDATE ngram SET userscore=7 WHERE context='' AND word GLOB '一*'")
    d.run("INSERT INTO ngram VALUES('','自己的詞',NULL,3,1)"); d.run("INSERT INTO metadata VALUES('generation','4')")
    read = lambda: [d.run(q) for q in ("SELECT * FROM dayi", "SELECT * FROM im", "SELECT * FROM ngram WHERE userscore>0 OR customorder>0",
        "SELECT * FROM metadata WHERE key IN ('model','generation')", "SELECT count(*),total(basescore) FROM ngram")]
    before = read(); upgrade(d, lime); same = before == read()
    names = lambda db: {(t, n, sql) for t, n, sql in objects(db) if n != "dayi_idx_code3r"}
    c = Db(common); equal = names(c) == names(d); c.close(); d.close()
    print(f"  v3 database with learning and dayi: all rows kept: {same}, same schema as the seed: {equal}")

def scores(common, packages, folder):
    """The cost of a score in cj for one picked character."""
    path = os.path.join(folder, "score.db"); shutil.copy(common, path); d = Db(path, 1000)
    src = os.path.join(folder, "scorecj.db")
    with open(src, "wb") as f: f.write(zipfile.ZipFile(os.path.join(packages, "cj.zip")).read("cj.db"))
    d.run(f"ATTACH {quote(src)} AS c"); d.run("INSERT INTO main.cj(code,word,score,basescore) SELECT code,word,score,basescore FROM c.cj")
    d.run("DETACH c"); rows = d.run("SELECT code,word FROM cj ORDER BY random() LIMIT 400")
    def commit(extra):
        times = []
        for code, word in rows:
            start = time.perf_counter(); d.run("BEGIN IMMEDIATE")
            d.run(f"INSERT INTO ngram(context,word,userscore) VALUES('',{quote(word)},1) ON CONFLICT(context,word) DO UPDATE SET userscore=userscore+1")
            if extra: d.run(f"UPDATE cj SET score=score+1 WHERE code={quote(code)} AND word={quote(word)}")
            d.run("COMMIT"); times.append((time.perf_counter() - start) * 1000)
        return sorted(times)
    commit(False)
    for extra in (False, True, False, True):
        t = commit(extra); print(f"  one pick, ngram{' and cj.score' if extra else '':<14}: median {t[200]:.2f} ms, 95% {t[380]:.2f} ms")
    start = time.perf_counter()
    for code, _ in rows: d.run(f"SELECT word FROM cj WHERE code={quote(code)} ORDER BY score DESC,basescore DESC,_id")
    print(f"  read one cj code in score order: {(time.perf_counter() - start) / len(rows) * 1000:.3f} ms"); d.close()

def sizes(packages):
    print("  size of an installed table with its index, in bytes:")
    for name in sorted(os.listdir(packages)):
        path = os.path.join(packages, name)
        if zipfile.is_zipfile(path) and name != "lime.zip":
            z = zipfile.ZipFile(path); print(f"    {name:<26}{z.getinfo(z.namelist()[0]).file_size:>12,}")

def compressed(path, folder):
    # makecab cannot open a database that is in use.
    result = []; path = shutil.copy(path, os.path.join(folder, "x.db"))
    for memory in (18, 21):
        out = os.path.join(folder, "x.cab")
        subprocess.run(["makecab", "/D", "CompressionType=LZX", "/D", f"CompressionMemory={memory}", path, out],
                       check=True, stdout=subprocess.DEVNULL)
        result.append(os.path.getsize(out))
    return result

def seed(dime, lime, packages, folder):
    def show(name, path):
        raw = os.path.getsize(path); small, large = compressed(path, folder)
        print(f"  {name:<44}{raw:>12,}{small:>12,}{large:>12,}")
    print(f"  {'file':<44}{'bytes':>12}{'LZX:18':>12}{'LZX:21':>12}")
    show("DIME seed today", dime); show("LIME lime.db", lime)
    path = os.path.join(folder, "common.db"); shutil.copy(dime, path)
    db = Db(path, 1000)
    digest = "SELECT count(*),total(basescore),total(length(word)),total(userscore) FROM ngram"
    before = db.run(digest); start = time.perf_counter(); upgrade(db, lime)
    print(f"  upgrade in place: {(time.perf_counter() - start) * 1000:.0f} ms, "
          f"ngram unchanged: {before == db.run(digest)}, integrity: {db.one('PRAGMA integrity_check')}")
    db.run("VACUUM"); show("common seed", path)
    print("  rows:", {n: db.one(f"SELECT count(*) FROM {n}") for n in ("related", "keyboard", "ngram")},
          "tables:", db.one("SELECT count(*) FROM sqlite_master WHERE type='table'"))
    if packages:
        other = os.path.join(folder, "cj.db")
        with open(other, "wb") as f: f.write(zipfile.ZipFile(os.path.join(packages, "cj.zip")).read("cj.db"))
        more = os.path.join(folder, "more.db"); shutil.copy(path, more); d = Db(more, 1000)
        d.run(f"ATTACH {quote(other)} AS c")
        d.run("INSERT INTO main.cj(code,word,score,basescore) SELECT code,word,score,basescore FROM c.cj")
        d.run("DETACH c"); d.run("VACUUM"); d.close(); show("common seed with a filled cj (size only)", more)
    db.close(); return path

def fts(lime, folder):
    path = os.path.join(folder, "fts.db"); shutil.copy(lime, path); db = Db(path, 1000)
    print("  winsqlite3", _ver().decode(), [o[0] for o in db.run("PRAGMA compile_options") if "FTS" in o[0]])
    db.run("INSERT INTO emoji_data VALUES('x','1','g','s',1,'cat face',quote('貓'),'cat','貓',1)")
    db.run("INSERT INTO emoji_fts(emoji_fts) VALUES('rebuild')")
    print("  match:", db.one("SELECT count(*) FROM emoji_fts WHERE emoji_fts MATCH 'cat*'"),
          "integrity:", db.one("PRAGMA integrity_check"))
    # A virtual table with an unknown module stands for a library without FTS4.
    db.run("PRAGMA writable_schema=ON")
    db.run("INSERT INTO sqlite_master(type,name,tbl_name,rootpage,sql) "
           "VALUES('table','lost','lost',0,'CREATE VIRTUAL TABLE lost USING unknown(a)')"); db.close()
    db = Db(path, 1000)
    for sql in ("SELECT count(*) FROM related", "UPDATE related SET score=0 WHERE _id=1", "PRAGMA integrity_check",
                "VACUUM", "SELECT * FROM lost", "DROP TABLE lost"):
        try: db.run(sql); print("  unknown module, works: ", sql)
        except SqlError as e: print(f"  unknown module, error {e}:", sql)
    out = Db(os.path.join(folder, "fts2.db"), create=True); copy(db, out); print("  unknown module, works:  backup function")
    out.close(); db.close()

def core(dll, common):
    """The v3 core reads and learns in the common database."""
    class Text(ctypes.Structure): _fields_ = [("data", ctypes.c_wchar_p), ("size", ctypes.c_size_t)]
    class Pair(ctypes.Structure): _fields_ = [("context", Text), ("word", Text)]
    class Entry(ctypes.Structure): _fields_ = [("base", ctypes.c_double), ("uses", ctypes.c_int), ("order", ctypes.c_int)]
    lib = ctypes.CDLL(dll); t = lambda s: Text(s, len(s)); V = ctypes.c_void_p
    lib.lime_model_open.restype = V; lib.lime_model_open.argtypes = [Text, Text, ctypes.c_int, ctypes.c_int]
    lib.lime_model_begin.argtypes = lib.lime_model_end.argtypes = lib.lime_model_close.argtypes = [V]
    lib.lime_model_lookup.argtypes = [V, Text, Text, V]
    lib.lime_model_learn.argtypes = [V, V, ctypes.c_size_t, ctypes.c_size_t, ctypes.c_int]
    m = lib.lime_model_open(t(common), t(""), 0, 0)
    ok = lib.lime_model_learn(m, ctypes.byref(Pair(t(""), t("測試詞"))), 1, 1, -1)
    e = Entry(); lib.lime_model_begin(m); lib.lime_model_lookup(m, t(""), t("測試詞"), ctypes.byref(e)); lib.lime_model_end(m)
    lib.lime_model_close(m); db = Db(common)
    print(f"  open: {bool(m)}, learn: {ok}, count: {e.uses}, user_version after: {db.one('PRAGMA user_version')}")
    db.close()

# ---- the converter

def convert(db, schema, mark=True):
    """Write the learning of a LIME database into ngram. Return None if the mark exists."""
    db.run("BEGIN IMMEDIATE")
    if mark and db.one("SELECT count(*) FROM main.metadata WHERE key='lime_learning'") != "0":
        db.run("ROLLBACK"); return None
    parts = []
    for name in [n + s for n in IM for s in ("", "_user")]:
        # <table>_user is an old copy. It counts only if its table is empty.
        table = name.removesuffix("_user")
        if name != table and exists(db, table, schema) and db.run(f"SELECT 1 FROM {schema}.[{table}] LIMIT 1"): continue
        if exists(db, name, schema):
            parts.append(f"SELECT code,word,score FROM {schema}.[{name}] WHERE typeof(score)='integer' AND score>0 "
                         "AND length(word) BETWEEN 2 AND 4 AND instr(word,char(0))=0")
    supplied = " UNION ALL ".join(f"SELECT {quote(c)} c,{quote(w)} w,{s} s" for c, w, s in SUPPLIED)
    rows = " UNION ALL ".join(parts) or "SELECT '' code,'' word,0 score WHERE 0"
    upsert = "ON CONFLICT(context,word) DO UPDATE SET userscore=max(userscore,excluded.userscore)"
    db.run(f"""INSERT INTO main.ngram(context,word,userscore)
        SELECT '',word,min(max(score-coalesce(s,0)),{LIMIT}) n FROM ({rows}) LEFT JOIN ({supplied}) ON c=code AND w=word
        WHERE substr(word,1,1) NOT IN ('@','~','*','+','-') GROUP BY word HAVING n>0 {upsert}""")
    count = [int(db.one("SELECT changes()"))]
    if exists(db, "related", schema):
        db.run(f"""INSERT INTO main.ngram(context,word,userscore)
            SELECT pword,cword,min(max(score),{LIMIT}) FROM {schema}.related
            WHERE typeof(score)='integer' AND score>0 AND pword<>'' AND cword<>''
            AND instr(pword,char(0))=0 AND instr(cword,char(0))=0
            AND substr(pword,1,1) NOT IN ('@','~','*','+','-') AND substr(cword,1,1) NOT IN ('@','~','*','+','-')
            GROUP BY pword,cword {upsert}""")
        count.append(int(db.one("SELECT changes()")))
    if mark: db.run("INSERT INTO main.metadata VALUES('lime_learning','1')")
    db.run("COMMIT"); return count

NGRAM = """CREATE TABLE ngram(context TEXT NOT NULL, word TEXT NOT NULL, basescore REAL,
    userscore INTEGER NOT NULL DEFAULT 0, customorder INTEGER, PRIMARY KEY(context,word)) WITHOUT ROWID"""

def target(path):
    db = Db(path, 1000, create=True)
    db.run(NGRAM); db.run("CREATE TABLE metadata(key TEXT PRIMARY KEY, value TEXT)"); return db

def learned(db): return {(c, w): int(n) for c, w, n in db.run("SELECT context,word,userscore FROM ngram WHERE userscore>0")}

def cases(lime, folder):
    src = os.path.join(folder, "case.db"); shutil.copy(lime, src); s = Db(src, 1000)
    def row(table, code, word, score, base="NULL"):
        s.run(f"INSERT INTO {table}(code,word,score,basescore) VALUES({quote(code)},{quote(word)},{score},{base})")
    for name in ("cj", "cj4"): s.run(f"CREATE TABLE {name}_user AS SELECT * FROM cj WHERE 0")
    row("phonetic", "su3cl3", "你好", 5); row("phonetic", "sc", "你好", 7); row("dayi", "abcd", "你好", 3, 0)
    row("phonetic", "wj", "台灣", 0, 120)                  # supplied, not used
    row("phonetic", "su3", "你", 90)                       # one character
    row("cj", "abc", "明天", 4); row("cj4_user", "abd", "後天", 6)
    row("cj_user", "abe", "昨天", 6)                       # not used, because cj is filled
    row("custom", "zz", "今天天氣很好", 9)                 # six characters
    row("cj", "qq", "𠀀𠀁", 2)                             # two characters outside the BMP
    row("cj", "at", "@家", 8); row("cj", "big", "很多", 5000000); row("cj", "neg", "負數", -3)
    row("scj", "zxaa", "2000", 500, 1); row("scj", "zxqe", "2000", 502, 1)
    for p, c, n in (("你", "好", 3), ("你", "好", 8), ("我", "們", 0), ("*", "號", 4), ("說", "@", 4), ("", "空", 4)):
        s.run(f"INSERT INTO related(pword,cword,score) VALUES({quote(p)},{quote(c)},{n})")
    s.run("INSERT INTO related(pword,cword,score) VALUES('舊',NULL,30)"); s.close()
    d = target(os.path.join(folder, "case-out.db"))
    d.run("INSERT INTO ngram VALUES('','你好',-2.5,2,1)"); d.run("INSERT INTO ngram VALUES('','明天',-3,50,NULL)")
    d.run(f"ATTACH {quote(src)} AS s"); convert(d, "s")
    want = {("", "你好"): 7, ("", "明天"): 50, ("", "後天"): 6, ("", "𠀀𠀁"): 2, ("", "很多"): LIMIT, ("", "2000"): 2,
            ("你", "好"): 8}
    assert learned(d) == want, learned(d)
    assert d.run("SELECT basescore,customorder FROM ngram WHERE context='' AND word='你好'") == [["-2.5", "1"]]
    assert convert(d, "s") is None                         # the mark stops a second run
    convert(d, "s", mark=False); assert learned(d) == want  # without the mark, no count doubles
    d.run("DELETE FROM ngram WHERE word='後天'"); convert(d, "s"); assert ("", "後天") not in learned(d)
    convert(d, "s", mark=False); assert ("", "後天") in learned(d)  # so the mark is necessary
    d.close(); print("  fixed cases: passed")

def supplied(packages, folder):
    total = 0
    for name in sorted(os.listdir(packages)):
        path = os.path.join(packages, name)
        if not zipfile.is_zipfile(path) or name == "lime.zip": continue
        z = zipfile.ZipFile(path); src = os.path.join(folder, name + ".src")
        with open(src, "wb") as f: f.write(z.read(z.namelist()[0]))
        d = target(os.path.join(folder, name + ".out")); d.run(f"ATTACH {quote(src)} AS s")
        found = convert(d, "s"); assert not any(found), (name, found); d.close(); total += 1
    print(f"  supplied packages without learning: {total}, records: 0")

def generated(dime, lime, packages, folder, phrases, pairs):
    """Generated learning in phonetic, dayi, scj, cj, and related."""
    rnd = random.Random(phrases); src = os.path.join(folder, f"gen{phrases}.db"); shutil.copy(lime, src); s = Db(src, 1000)
    for name, table in (("phoneticcomplete.zip", "phonetic"), ("dayiunip.zip", "dayi"), ("scj.limedb", "scj"), ("cj.zip", "cj")):
        z = zipfile.ZipFile(os.path.join(packages, name)); p = os.path.join(folder, "in.db")
        with open(p, "wb") as f: f.write(z.read(z.namelist()[0]))
        s.run(f"ATTACH {quote(p)} AS i"); inner = "custom" if name.endswith(".limedb") else table
        s.run(f"INSERT INTO main.{table}(code,code3r,word,score,basescore) SELECT code,code3r,word,score,basescore FROM i.{inner}")
        s.run("DETACH i"); os.remove(p)
    common = [w for w, in s.run("SELECT DISTINCT word FROM phonetic WHERE length(word) BETWEEN 2 AND 4")]
    chars = [w for w, in s.run("SELECT DISTINCT word FROM phonetic WHERE length(word)=1 AND basescore>0")]
    want = {}; added = 0; s.run("BEGIN")
    while len(want) < phrases:
        new = rnd.random() < .5
        word = "".join(rnd.sample(chars, rnd.randint(2, 4))) if new else rnd.choice(common)
        if ("", word) in want: continue
        uses = min(500, int(rnd.paretovariate(1))); scores = [uses, rnd.randint(1, uses)]; rnd.shuffle(scores)
        want["", word] = uses
        s.run(f"UPDATE phonetic SET score={scores[0]} WHERE word={quote(word)}")
        for n, table in ((scores[0], "phonetic"), (scores[1], rnd.choice(("phonetic", "dayi", "cj")))):
            code = "".join(rnd.choices("abcdefghijklmnop", k=6)); base = rnd.choice(("NULL", "0"))
            s.run(f"INSERT INTO {table}(code,word,score,basescore) VALUES('{code}',{quote(word)},{n},{base})"); added += 1
    for word in rnd.sample(chars, 3000): s.run(f"UPDATE phonetic SET score=score+{rnd.randint(1, 300)} WHERE word={quote(word)}")
    ids = rnd.sample(range(1, 64327), pairs)
    for i in ids: s.run(f"UPDATE related SET score={min(500, int(rnd.paretovariate(1)))} WHERE _id={i}")
    s.run("COMMIT")
    for p, c, n in s.run("SELECT pword,cword,max(score) FROM related WHERE score>0 GROUP BY 1,2"): want[p, c] = int(n)
    every = int(s.one("SELECT sum(score) FROM (" + " UNION ALL ".join(
        f"SELECT score FROM {t} WHERE score>0 AND length(word) BETWEEN 2 AND 4 AND word<>'2000'" for t in ("phonetic", "dayi", "cj", "scj")) + ")"))
    s.run("VACUUM"); s.run("CREATE TEMP TABLE old AS SELECT 1"); full = os.path.getsize(src)
    slim = os.path.join(folder, "slim.db"); shutil.copy(src, slim); x = Db(slim, 1000)
    for t in ("phonetic", "dayi", "cj"): x.run(f"DELETE FROM {t} WHERE length(word)>1 AND score>0 AND coalesce(basescore,0)=0")
    x.run("VACUUM"); x.close(); saved = full - os.path.getsize(slim)
    print(f"  a deletion of the {added} learned rows saves {saved:,} bytes, {saved / added:.0f} for each row")
    s.close(); out = os.path.join(folder, f"gen{phrases}-out.db"); shutil.copy(dime, out); d = Db(out, 1000)
    before = d.run("SELECT count(basescore),total(basescore) FROM ngram"); d.run(f"ATTACH {quote(src)} AS s")
    start = time.perf_counter(); count = convert(d, "s"); ms = (time.perf_counter() - start) * 1000
    assert learned(d) == want, "different counts"
    assert before == d.run("SELECT count(basescore),total(basescore) FROM ngram")
    first = learned(d); convert(d, "s", mark=False); assert first == learned(d)
    real = sum(n for (c, _), n in want.items() if not c)
    print(f"  generated: {phrases} phrases, {pairs} pair rows, {added} added rows, source {os.path.getsize(src):,} bytes: "
          f"{count} records in {ms:.0f} ms. Uses {real}, sum of all rows {every}. All counts correct, second run equal.")
    d.close()

# ---- phrase rows

def derived(word, code, codes, phonetic):
    """True: joined codes or, for phonetic, first keys. False: another code. None: a character has no code."""
    if any(c not in codes for c in word): return None
    if phonetic and len(code) == len(word) and all(any(k[:1] == q for k in codes[c]) for c, q in zip(word, code)): return True
    clean = (lambda k: "".join(x for x in k if x not in "3467 ")) if phonetic else (lambda k: k)
    ends = {0}; code = clean(code)
    for c in word: ends = {e + len(k) for e in ends for k in map(clean, codes[c]) if k and code.startswith(k, e)}
    return len(code) in ends

def phrase_rows(dime, packages, folder):
    path = os.path.join(folder, "model.db"); shutil.copy(dime, path); m = Db(path)
    words = {w for w, in m.run("SELECT word FROM ngram WHERE context='' AND length(word)>1")}
    readings = {w for w, in m.run("SELECT DISTINCT word FROM ngram WHERE context>='@' AND context<'A' AND length(word)>1")}; m.close()
    print("  A derived, in the vocabulary. B derived, only in the readings. C derived, not in the model.")
    print("  D another code. E a character has no code. F five or more characters. (F derived)")
    print(f"  {'package':<26}{'phrases':>8}" + "".join(f"{k:>8}" for k in "ABCDEF") + f"{'(F)':>8}")
    for name in sorted(os.listdir(packages)):
        path = os.path.join(packages, name)
        if not zipfile.is_zipfile(path) or name == "lime.zip": continue
        z = zipfile.ZipFile(path); src = os.path.join(folder, "rows.db")
        with open(src, "wb") as f: f.write(z.read(z.namelist()[0]))
        s = Db(src); table = next(t for t in IM if exists(s, t) and s.one(f"SELECT count(*) FROM {t}") != "0")
        rows = s.run(f"SELECT lower(code),word FROM {table}"); s.close(); os.remove(src); codes = {}
        for code, word in rows:
            if len(word) == 1: codes.setdefault(word, set()).add(code)
        n = dict.fromkeys("ABCDEFG", 0); phonetic = table == "phonetic"
        for code, word in rows:
            if len(word) < 2: continue
            d = derived(word, code, codes, phonetic)
            if len(word) > 4: n["F"] += 1; n["G"] += d is True
            elif d is None: n["E"] += 1
            elif not d: n["D"] += 1
            else: n["A" if word in words else "B" if word in readings else "C"] += 1
        total = sum(n[k] for k in "ABCDEF")
        if total: print(f"  {name:<26}{total:>8}" + "".join(f"{n[k]:>8}" for k in "ABCDEFG"))

def main():
    p = argparse.ArgumentParser(); p.add_argument("dime"); p.add_argument("lime"); p.add_argument("--packages"); p.add_argument("--core")
    a = p.parse_args(); folder = tempfile.mkdtemp(prefix="lime-common-")
    try:
        print("fts"); fts(a.lime, folder)
        print("seed"); common = seed(a.dime, a.lime, a.packages, folder)
        trial(a.dime, a.lime, common, folder)
        if a.packages: print("score"); scores(common, a.packages, folder); print("sizes"); sizes(a.packages)
        if a.core: print("core"); core(os.path.abspath(a.core), common)
        print("convert"); cases(a.lime, folder)
        if a.packages:
            print("rows"); phrase_rows(a.dime, a.packages, folder); print("convert")
            supplied(a.packages, folder)
            for n, m in ((5000, 2000), (20000, 8000)): generated(a.dime, a.lime, a.packages, folder, n, m)
    finally: shutil.rmtree(folder, ignore_errors=True)

if __name__ == "__main__": main()
