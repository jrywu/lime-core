# Purpose: build src/merge/scj_scores.bin, the supplied scores of the LIME download scj.limedb.
#   Each row of that file has a score. lime-core compares an old scj table with these scores to find the
#   rows that the user changed. The output contains scores and one hash, and no code or word.
# Use: python -I scripts/build_scj_scores.py <LIME repository>/Database/scj.limedb src/merge/scj_scores.bin
# Format: 32 bytes SHA-256 of all code and word pairs (UTF-16LE, each text ends with a zero), then raw
#   deflate data with one byte for each pair: the score minus 358. The pairs have the order of SQLite.
import hashlib
import sqlite3
import sys
import tempfile
import zipfile
import zlib
from pathlib import Path

LOWEST = 358


def build(source):
    with tempfile.TemporaryDirectory(prefix="lime-scj-") as folder, zipfile.ZipFile(source) as package:
        path = Path(folder) / "scj.db"
        path.write_bytes(package.read("scj.db"))
        database = sqlite3.connect(path)
        rows = database.execute("SELECT code,word,score FROM custom ORDER BY code,word").fetchall()
        database.close()
    if len({row[:2] for row in rows}) != len(rows):
        raise SystemExit("A pair occurs two times.")
    pairs = hashlib.sha256()
    for code, word, _ in rows:
        pairs.update(f"{code}\0{word}\0".encode("utf-16-le"))
    packer = zlib.compressobj(9, zlib.DEFLATED, -15)
    data = packer.compress(bytes(score - LOWEST for _, _, score in rows)) + packer.flush()
    return len(rows), pairs.digest() + data


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit("Use: build_scj_scores.py <scj.limedb> <output>")
    count, content = build(sys.argv[1])
    Path(sys.argv[2]).write_bytes(content)
    print(f"{count} rows, {len(content)} bytes")
