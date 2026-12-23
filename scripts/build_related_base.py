# Purpose: build the list of the supplied rows of `related` for one table that we publish.
#   lime-core uses them to find a supplied row that the user edited. The output has a part of a hash and the base
#   score for each row, and no text.
# Use for each new table that we publish: python -I scripts/build_related_base.py --into <database with the table related>
#   This writes the list into the table lime_related_base of the database. lime_related_update refuses a file without it.
#   Do this as the last step, because the list must have exactly the rows of `related`. A database with a score above 0
#   has data of a user, so the script refuses it.
# Use for a table that was published without a list: python -I scripts/build_related_base.py <database> src/merge/<name>.bin
#   related_base.bin: lime.db of LIME 6.1.38. related_d9466e7.bin: the database in related.limedb of d9466e7.
#   For a later table, also add the file to KNOWN in src/merge/pairs.rs, and its license to THIRD_PARTY_NOTICES.md.
# Format: raw deflate data. First the number of rows. Then the places of the rows, sorted, each as the difference
#   to the place before. Then the base scores in the same order. Each number has 7 bits in a byte, the lowest bits
#   first, and the bit 128 if more bytes follow.
#   The place of a row is hash * rows * 65536 >> 64. The hash is the first 8 bytes (big-endian) of the SHA-256 of the
#   first word, a zero, and the second word in UTF-8. src/merge/pairs.rs has the same rules.
#   In a database, the bytes "LRB", the version 1, and a SHA-256 of these four bytes and of the packed data come first.
#   Each row of lime_related_base has up to 200,000 bytes.
import hashlib
import sqlite3
import sys
import zlib
from pathlib import Path


def number(value):
    data = bytearray()
    while value > 127:
        data.append(value & 127 | 128)
        value >>= 7
    data.append(value)
    return bytes(data)


def build(source):
    database = sqlite3.connect(f"{Path(source).resolve().as_uri()}?mode=ro&immutable=1", uri=True)
    rows = database.execute("SELECT pword,cword,basescore FROM related WHERE pword<>'' AND cword<>''").fetchall()
    database.close()
    places = []
    for first, second, base in rows:
        value = int.from_bytes(hashlib.sha256(f"{first}\0{second}".encode()).digest()[:8], "big")
        places.append((value * len(rows) << 16 >> 64, max(base or 0, 0)))
    places.sort()
    data, last = number(len(rows)), 0
    for place, _ in places:
        data += number(place - last)
        last = place
    data += b"".join(number(base) for _, base in places)
    packer = zlib.compressobj(9, zlib.DEFLATED, -15)
    return len(rows), packer.compress(data) + packer.flush()


def seal(content):
    head = b"LRB\x01"
    return head + hashlib.sha256(head + content).digest() + content


def add(path):
    count, content = build(path)
    if not 0 < count <= 1_000_000:
        raise SystemExit("The table related must have 1 to 1,000,000 pairs.")
    data = seal(content)
    database = sqlite3.connect(f"{Path(path).resolve().as_uri()}?mode=rw", uri=True)
    try:
        with database:
            if database.execute("SELECT count(*) FROM related WHERE score>0").fetchone()[0]:
                raise SystemExit("The table related has a score, so it is a table of a user.")
            database.execute("DROP TABLE IF EXISTS lime_related_base")
            database.execute("CREATE TABLE lime_related_base(part INTEGER PRIMARY KEY, data BLOB NOT NULL)")
            for part, start in enumerate(range(0, len(data), 200_000)):
                database.execute("INSERT INTO lime_related_base VALUES(?,?)", (part, data[start:start + 200_000]))
    finally:
        database.close()
    return count, data


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit("Use: build_related_base.py --into <database>, or build_related_base.py <database> <output>")
    if sys.argv[1] == "--into":
        count, data = add(sys.argv[2])
        print(f"{count} rows, {len(data)} bytes in lime_related_base")
        raise SystemExit
    count, content = build(sys.argv[1])
    Path(sys.argv[2]).write_bytes(content)
    print(f"{count} rows, {len(content)} bytes")
