"""Test if a restore into a live lime.db is safe on Windows.

Purpose: several processes read and learn while another process restores a
backup into the same database. The parent also stops the restore at random
times. The test looks for mixed data, damage, and learning that is lost or
that comes from before the restore.

Use:   python scripts/restore_safety_test.py <seed lime.db> [--kills 40] [--extra-mb 0]

The seed is copied to a temporary folder and is not changed. The folder is
removed at the end. The test uses winsqlite3.dll, the same library as DIME.
It ends a process, so it does not prove safety after a power loss.
"""
import argparse, ctypes, json, os, random, shutil, subprocess, sys, tempfile, time
from ctypes import c_char_p, c_int, c_void_p, byref

BUSY, LOCKED, ROW, DONE = 5, 6, 100, 101
lib = ctypes.WinDLL(os.path.join(os.environ["SystemRoot"], "System32", "winsqlite3.dll"))
def api(name, ret, *args):
    f = getattr(lib, "sqlite3_" + name); f.restype = ret; f.argtypes = args; return f
_open = api("open_v2", c_int, c_char_p, c_void_p, c_int, c_char_p)
_close = api("close", c_int, c_void_p)
_prep = api("prepare_v2", c_int, c_void_p, c_char_p, c_int, c_void_p, c_void_p)
_step = api("step", c_int, c_void_p)
_fin = api("finalize", c_int, c_void_p)
_text = api("column_text", c_char_p, c_void_p, c_int)
_cols = api("column_count", c_int, c_void_p)
_binit = api("backup_init", c_void_p, c_void_p, c_char_p, c_void_p, c_char_p)
_bstep = api("backup_step", c_int, c_void_p, c_int)
_bfin = api("backup_finish", c_int, c_void_p)
_ver = api("libversion", c_char_p)

class SqlError(Exception):
    pass

class Db:
    def __init__(self, path, timeout=30, create=False):
        self.h = c_void_p()
        rc = _open(path.encode(), byref(self.h), 6 if create else 2, None)
        if rc: raise SqlError(rc)
        self.run(f"PRAGMA busy_timeout={timeout}")
    def run(self, sql):
        s = c_void_p(); rc = _prep(self.h, sql.encode(), -1, byref(s), None)
        if rc: raise SqlError(rc & 255)
        rows = []
        while (rc := _step(s)) == ROW:
            rows.append([(_text(s, i) or b"").decode() for i in range(_cols(s))])
        _fin(s)
        if rc != DONE: raise SqlError(rc & 255)
        return rows
    def one(self, sql): return self.run(sql)[0][0]
    def undo(self):
        try: self.run("ROLLBACK")
        except SqlError: pass
    def close(self): _close(self.h)

GEN = "SELECT value FROM metadata WHERE key='generation'"

def mark(path, gen):
    """Give all probe data in a staged file one generation."""
    d = Db(path, 2000); d.run("BEGIN IMMEDIATE")
    d.run(f"INSERT OR REPLACE INTO metadata VALUES('generation','{gen}')")
    d.run(f"UPDATE probe SET gen={gen}")
    d.run(f"UPDATE ngram SET userscore={gen} WHERE context='' AND word GLOB '一*'")
    d.run("DELETE FROM learned"); d.run("COMMIT"); d.close()

def copy(src, dst, limit=10):
    """Copy all pages with the SQLite backup function. Retry while the target is busy."""
    b = _binit(dst.h, b"main", src.h, b"main")
    if not b: raise SqlError(1)
    end = time.time() + limit
    while (rc := _bstep(b, -1)) in (BUSY, LOCKED) and time.time() < end: time.sleep(.005)
    _bfin(b)
    if rc != DONE: raise SqlError(rc & 255)

def attach_restore(live, staged):
    """Restore table by table in one transaction."""
    live.run("PRAGMA cache_size=-200000"); live.run(f"ATTACH '{staged}' AS s")
    live.run("BEGIN IMMEDIATE")
    for t in ("ngram", "probe", "learned", "extra", "metadata"):
        live.run(f"DELETE FROM main.{t}"); live.run(f"INSERT INTO main.{t} SELECT * FROM s.{t}")
    end = time.time() + 10
    while True:
        try: live.run("COMMIT"); break
        except SqlError as e:
            if e.args[0] != BUSY or time.time() > end: raise
            time.sleep(.005)
    live.run("DETACH s")

def problem(d):
    """Return a text if one read transaction sees data of two generations."""
    d.run("BEGIN")
    try:
        g = d.one(GEN); a = random.randrange(19000)
        p = d.run(f"SELECT min(gen),max(gen),count(*) FROM probe WHERE id BETWEEN {a} AND {a+500}")[0]
        n = d.run("SELECT min(userscore),max(userscore) FROM ngram WHERE context='' AND word GLOB '一*'")[0]
        v = d.one("PRAGMA data_version")
        old = d.one(f"SELECT count(*) FROM learned WHERE gen<>{g}")
    finally: d.undo()
    if p[:2] != [g, g] or n != [g, g]: return f"mixed data gen={g} probe={p} ngram={n}", g, v
    if old != "0": return f"{old} learned rows from an old generation", g, v
    return None, g, v

def worker(role, live, stop, out, name):
    # Half of the readers use a 1 ms timer, as browsers do. SQLite then gives up sooner.
    if role == "reader" and int(name[1:]) % 2: ctypes.WinDLL("winmm").timeBeginPeriod(1)
    r = dict(role=role, ok=0, busy=0, bad=[], stale=0, longest_ms=0, switches=0, missed_version=0)
    d = Db(live, 30 if role == "reader" else 1000); known = ver = None; acks = []; last = time.perf_counter(); n = 0
    while not os.path.exists(stop):
        try:
            if role == "reader":
                bad, g, v = problem(d)
                if bad: r["bad"].append(bad)
                if known is not None and g != known:
                    r["switches"] += 1; r["missed_version"] += v == ver
                known, ver = g, v; time.sleep(.004)
            else:
                d.run("BEGIN IMMEDIATE"); g = d.one(GEN)
                if known is not None and g != known:
                    d.run("ROLLBACK"); r["stale"] += 1; known = g; continue
                known = g; n += 1
                d.run(f"INSERT INTO learned VALUES({g},'{name}',{n})"); d.run("COMMIT")
                acks.append([g, name, str(n)]); time.sleep(.05)
            r["ok"] += 1; now = time.perf_counter()
            r["longest_ms"] = max(r["longest_ms"], (now - last) * 1000); last = now
        except SqlError as e:
            d.undo()
            if e.args[0] in (BUSY, LOCKED): r["busy"] += 1; time.sleep(.004)
            else: r["bad"].append(f"SQLite error {e.args[0]}"); time.sleep(.02)
    d.close(); r["acks"] = acks[-400:]; r["bad_count"] = len(r["bad"]); r["bad"] = r["bad"][:3]
    json.dump(r, open(out, "w"))

def restore(method, live, staged):
    print("go", flush=True); t = time.perf_counter()
    if method == "overwrite":      # Control: write the file without SQLite.
        with open(staged, "rb") as s, open(live, "r+b") as t2:
            while b := s.read(65536): t2.write(b); t2.flush()
            t2.truncate()
    else:
        d = Db(live, 1000)
        if method == "backup": s = Db(staged); copy(s, d); s.close()
        else: attach_restore(d, staged)
        d.close()
    print(round((time.perf_counter() - t) * 1000, 1), flush=True)

def full_check(live):
    d = Db(live, 5000); bad, g, _ = problem(d); i = d.one("PRAGMA integrity_check"); d.close()
    return bad or (None if i == "ok" else "integrity: " + i[:80]), g

def scenario(root, seed, method, times, kills):
    folder = os.path.join(root, method); os.mkdir(folder)
    live, staged, stop = (os.path.join(folder, x) for x in ("lime.db", "staged.db", "stop"))
    shutil.copy(seed, live); shutil.copy(seed, staged); me = [sys.executable, os.path.abspath(__file__)]
    roles = ["reader"] * 6 + ["learner"] * 3
    ps = [subprocess.Popen(me + ["--worker", x, live, stop, os.path.join(folder, f"{i}.json"), f"p{i}"]) for i, x in enumerate(roles)]
    time.sleep(1); gen = 1; took = []; kept = done = midway = 0; errors = []
    for i in range(times + kills):
        mark(staged, gen + 1)
        p = subprocess.Popen(me + ["--restore", method, live, staged], stdout=subprocess.PIPE, text=True)
        p.stdout.readline()
        if i >= times:
            time.sleep(random.uniform(0, .8 * min(took or [200]) / 1000)); p.kill(); p.wait()
            try: midway += os.path.getsize(live + "-journal") > 0
            except OSError: pass
        else:
            line = p.stdout.readline().strip(); p.wait()
            if line: took.append(float(line))
            else: errors.append("restore failed")
        try: bad, g = full_check(live)
        except (SqlError, IndexError) as e: bad, g = f"check failed {e!r}", gen
        if bad: errors.append(bad)
        if str(g) == str(gen + 1): done += i >= times; gen += 1
        elif str(g) == str(gen): kept += 1
        else: errors.append(f"unknown generation {g}")
        if method == "overwrite" and errors: break
        time.sleep(.15)
    time.sleep(.5); open(stop, "w").close(); [p.wait() for p in ps]
    rs = [json.load(open(os.path.join(folder, f"{i}.json"))) for i in range(len(roles)) if os.path.exists(os.path.join(folder, f"{i}.json"))]
    lost = "not checked"
    if not errors:
        d = Db(live, 5000); have = set(map(tuple, d.run("SELECT gen,who,n FROM learned"))); d.close()
        want = {tuple(a) for r in rs for a in r["acks"] if a[0] == str(gen)}; lost = f"{len(want - have)} of {len(want)}"
    sel = lambda role, k: [r[k] for r in rs if r["role"] == role]
    print(json.dumps(dict(method=method, restores=times, restore_ms=took, stopped=kills, stopped_old_data=kept, stopped_new_data=done, stopped_with_open_journal=midway,
        errors=len(errors), first_errors=errors[:3], reads=sum(sel("reader", "ok")), reads_busy=sum(sel("reader", "busy")),
        longest_read_gap_ms=round(max(sel("reader", "longest_ms"), default=0)), saves=sum(sel("learner", "ok")), save_busy=sum(sel("learner", "busy")),
        old_learning_refused=sum(sel("learner", "stale")), new_learning_lost=lost, worker_errors=sum(r["bad_count"] for r in rs),
        first_worker_errors=[b for r in rs for b in r["bad"]][:3], generation_changes_seen=sum(sel("reader", "switches")),
        data_version_missed=sum(sel("reader", "missed_version"))), ensure_ascii=False, indent=1), flush=True)

def extras(root, seed):
    live, staged, safe = (os.path.join(root, x) for x in ("x.db", "xs.db", "safe.db"))
    shutil.copy(seed, live); shutil.copy(seed, staged); mark(staged, 2)
    r = Db(live); r.run("BEGIN"); r.one(GEN); d = Db(live, 200); s = Db(staged)
    try: copy(s, d, 2); a = "restored"
    except SqlError as e: a = f"refused with code {e.args[0]}"
    b = r.one(GEN); r.undo(); same = full_check(live); copy(s, d); print("open read transaction:", a, "| reader still sees generation", b, "| data after:", same, "| after the reader ends:", full_check(live))
    stop, out = os.path.join(root, "xstop"), os.path.join(root, "x.json")
    p = subprocess.Popen([sys.executable, os.path.abspath(__file__), "--worker", "learner", live, stop, out, "p0"]); time.sleep(.5); res = []
    for _ in range(10):
        t = time.perf_counter(); o = Db(safe, 1000, True); copy(d, o); o.close(); res.append(round((time.perf_counter() - t) * 1000)); assert full_check(safe)[0] is None
    open(stop, "w").close(); p.wait(); print("safety copy while another process learns: 10 of 10 correct, ms:", res)
    for h in (r, d, s): h.close()

def main():
    if sys.argv[1:2] == ["--worker"]: return worker(*sys.argv[2:])
    if sys.argv[1:2] == ["--restore"]: return restore(*sys.argv[2:])
    a = argparse.ArgumentParser(); a.add_argument("seed"); a.add_argument("--kills", type=int, default=40); a.add_argument("--extra-mb", type=int, default=0); a = a.parse_args()
    root = tempfile.mkdtemp(prefix="lime_restore_")
    try:
        seed = os.path.join(root, "seed.db"); shutil.copy(a.seed, seed)
        d = Db(seed); d.run("BEGIN"); d.run("CREATE TABLE probe(id INTEGER PRIMARY KEY, gen INTEGER, pad TEXT)")
        d.run("WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM c WHERE i<20000) INSERT INTO probe SELECT i,1,hex(zeroblob(40)) FROM c")
        d.run("CREATE TABLE extra(pad BLOB)")
        if a.extra_mb: d.run(f"WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM c WHERE i<{a.extra_mb*1000}) INSERT INTO extra SELECT randomblob(1000) FROM c")
        d.run("CREATE TABLE learned(gen INTEGER, who TEXT, n INTEGER)"); d.run("COMMIT"); d.close(); mark(seed, 1)
        print("winsqlite3", _ver().decode(), "| database MB", round(os.path.getsize(seed) / 1e6, 1), flush=True)
        extras(root, seed)
        scenario(root, seed, "backup", 5, a.kills); scenario(root, seed, "attach", 5, a.kills // 2); scenario(root, seed, "overwrite", 5, 0)
    finally: shutil.rmtree(root, ignore_errors=True); print("temporary folder removed:", not os.path.exists(root))

if __name__ == "__main__": main()
