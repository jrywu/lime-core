# Purpose: test scripts/build_related_base.py --into with generated data.
# Use: python tests/test_related_list.py
#   The test the_script_writes_the_same_format in src/merge/pairs.rs reads the same list in Rust.
import hashlib
import sqlite3
import sys
import tempfile
import unittest
import zlib
from contextlib import closing
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(ROOT / 'scripts'))
import build_related_base as base


class RelatedList(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory(prefix='lime-list-')
        self.addCleanup(folder.cleanup)
        self.path = Path(folder.name) / '表 #1.db'
        self.run_sql('CREATE TABLE related(_id INTEGER PRIMARY KEY, pword, cword, score, basescore)',
                     "INSERT INTO related(pword,cword,score,basescore) VALUES('甲','乙',0,5),('甲','丙',0,300),('𠮷','字',0,625018),"
                     "('空',NULL,0,1),('空','',0,1)")

    def run_sql(self, *statements):
        with closing(sqlite3.connect(self.path)) as db, db:
            return [db.execute(sql).fetchall() for sql in statements][-1]

    def parts(self):
        return self.run_sql('SELECT part,data FROM lime_related_base ORDER BY part')

    def test_content(self):
        self.assertEqual(base.add(self.path, 300)[0], 3)
        (part, data), = self.parts()
        self.assertEqual((part, data[:4]), (0, b'LRB\x01'))
        self.assertEqual(data[4:36], hashlib.sha256(data[:4] + data[36:]).digest())
        unpacker = zlib.decompressobj(-15)
        self.assertEqual(unpacker.decompress(data[36:]).hex(), '03e58f09c38601bbcf01fa922605ac02')
        # The number of the table
        self.assertEqual(unpacker.unused_data.hex(), 'ac02')
        # A second run replaces the list.
        self.run_sql("UPDATE related SET basescore=6 WHERE cword='乙'")
        base.add(self.path, 301)
        self.assertNotEqual(self.parts(), [(part, data)])

    def test_a_large_list_has_several_parts(self):
        self.run_sql('WITH n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<60000) '
                     "INSERT INTO related(pword,cword,score,basescore) SELECT '前'||i,'後',0,i*7919%600000 FROM n")
        data = base.add(self.path, 3)[1]
        parts = self.parts()
        self.assertGreater(len(parts), 1)
        self.assertEqual([len(part[1]) for part in parts[:-1]], [200_000] * (len(parts) - 1))
        self.assertEqual(b''.join(part[1] for part in parts), data)

    def test_a_table_of_a_user_is_refused(self):
        self.run_sql("UPDATE related SET score=1 WHERE cword='乙'")
        with self.assertRaises(SystemExit):
            base.add(self.path, 3)
        self.assertEqual(self.run_sql("SELECT count(*) FROM sqlite_master WHERE name='lime_related_base'"), [(0,)])

    def test_a_new_table_needs_a_new_number(self):
        for number in (0, 1, 2, 1 << 31):
            with self.assertRaises(SystemExit):
                base.add(self.path, number)
        self.assertEqual(self.run_sql("SELECT count(*) FROM sqlite_master WHERE name='lime_related_base'"), [(0,)])
        # A known table has a fixed number.
        content = base.build(self.path)[1]
        for number, name in ((1, 'related_base.bin'), (2, 'related_d9466e7.bin')):
            known = (ROOT / 'src/merge' / name).read_bytes()
            base.check_number(known, number)
            with self.assertRaises(SystemExit):
                base.check_number(known, 3)
        base.check_number(content, 3)


if __name__ == '__main__':
    unittest.main()
