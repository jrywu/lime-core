-- Purpose: the LIME tables of the common database, version 106, and the tables of lime-core for the user.
-- Use: src/common.rs runs these statements in an upgrade. scripts/build_common_seed.py runs them in the seed.
-- The columns are the columns of Database/lime.db in LIME v105. Differences from that file:
--   cj5, ecj and wb have an index on code. LIME 7 makes these three itself in an older file.
--   related has one index on cword, and LIME 6 has two equal ones.
-- The tables pair_decision, phrase_time and lime_core are from lime-core. Each file has them, also without a row.
-- A semicolon ends each statement. Do not use a semicolon in a text or in a comment.
CREATE TABLE IF NOT EXISTS android_metadata(locale TEXT);
INSERT INTO android_metadata(locale) SELECT 'en_US' WHERE NOT EXISTS(SELECT 1 FROM android_metadata);
CREATE TABLE IF NOT EXISTS [array](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text, word text, related text, score integer, basescore integer, userversion INTEGER);
CREATE TABLE IF NOT EXISTS [array10](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text, word text, related text, score integer, basescore integer, userversion INTEGER);
CREATE TABLE IF NOT EXISTS [cj](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text, word text, related text, score integer, basescore integer, userversion INTEGER);
CREATE TABLE IF NOT EXISTS [cj4](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text, word text, related text, score integer, basescore integer, userversion INTEGER);
CREATE TABLE IF NOT EXISTS [cj5](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text, word text, related text, score integer, basescore integer, userversion INTEGER);
CREATE TABLE IF NOT EXISTS [custom](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text, word text, related text, score integer, basescore integer, userversion INTEGER);
CREATE TABLE IF NOT EXISTS [dayi](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text, word text, related text, score integer, basescore integer, userversion INTEGER);
CREATE TABLE IF NOT EXISTS [ecj](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text, word text, related text, score integer, basescore integer, userversion INTEGER);
CREATE TABLE IF NOT EXISTS [ez](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text, word text, related text, score integer, basescore integer, userversion INTEGER);
CREATE TABLE IF NOT EXISTS [hs](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text, word text, related text, score integer, basescore integer, userversion INTEGER);
CREATE TABLE IF NOT EXISTS [phonetic](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text, word text, related text, score integer, basescore integer, userversion INTEGER);
CREATE TABLE IF NOT EXISTS [pinyin](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text, word text, related text, score integer, basescore integer, userversion INTEGER);
CREATE TABLE IF NOT EXISTS [scj](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text, word text, related text, score integer, basescore integer, userversion INTEGER);
CREATE TABLE IF NOT EXISTS [tricode](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text, word text, related text, score integer, basescore integer, userversion INTEGER);
CREATE TABLE IF NOT EXISTS [wb](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text, word text, related text, score integer, basescore integer, userversion INTEGER);
CREATE TABLE IF NOT EXISTS [imtable2](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text, word text, related text, score integer, basescore integer, userversion INTEGER);
CREATE TABLE IF NOT EXISTS [imtable3](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text, word text, related text, score integer, basescore integer, userversion INTEGER);
CREATE TABLE IF NOT EXISTS [imtable4](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text, word text, related text, score integer, basescore integer, userversion INTEGER);
CREATE TABLE IF NOT EXISTS [imtable5](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text, word text, related text, score integer, basescore integer, userversion INTEGER);
CREATE TABLE IF NOT EXISTS [imtable6](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text, word text, related text, score integer, basescore integer, userversion INTEGER);
CREATE TABLE IF NOT EXISTS [imtable7](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text, word text, related text, score integer, basescore integer, userversion INTEGER);
CREATE TABLE IF NOT EXISTS [imtable8](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text, word text, related text, score integer, basescore integer, userversion INTEGER);
CREATE TABLE IF NOT EXISTS [imtable9](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text, word text, related text, score integer, basescore integer, userversion INTEGER);
CREATE TABLE IF NOT EXISTS [imtable10](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text, word text, related text, score integer, basescore integer, userversion INTEGER);
CREATE TABLE IF NOT EXISTS [mapping](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text, word text, related text, score integer);
CREATE TABLE IF NOT EXISTS related(_id INTEGER PRIMARY KEY AUTOINCREMENT, pword, cword, score integer DEFAULT 0 NOT NULL, basescore integer DEFAULT 0, userversion INTEGER);
CREATE TABLE IF NOT EXISTS im(_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, title text, desc text, keyboard TEXT,
    disable boolean, selkey TEXT, endkey TEXT, spacestyle TEXT);
CREATE TABLE IF NOT EXISTS keyboard(_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, name text, desc text, type text,
    image TEXT, imkb TEXT, imshiftkb TEXT, engkb TEXT, engshiftkb TEXT, symbolkb TEXT, symbolshiftkb TEXT,
    defaultkb TEXT, defaultshiftkb TEXT, extendedkb TEXT, extendedshiftkb TEXT, disable boolean);
CREATE TABLE IF NOT EXISTS imlist(_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, name text, description text, preview text, type text, mode text, xml text);
CREATE TABLE IF NOT EXISTS dictionary(word TEXT PRIMARY KEY, basescore INTEGER NOT NULL DEFAULT 0, score INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS emoji_data(value TEXT PRIMARY KEY, cp TEXT NOT NULL, group_name TEXT NOT NULL, subgroup TEXT NOT NULL,
    sort_order INTEGER NOT NULL, name_en TEXT, name_tw TEXT, tags_en TEXT, tags_tw TEXT, version REAL NOT NULL);
CREATE TABLE IF NOT EXISTS emoji_user(value TEXT PRIMARY KEY REFERENCES emoji_data(value), last_used INTEGER, use_count INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS pair_decision(first TEXT NOT NULL, second TEXT NOT NULL, removed INTEGER NOT NULL, time INTEGER NOT NULL,
    PRIMARY KEY(first, second)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS table_decision(name TEXT PRIMARY KEY, removed INTEGER NOT NULL, time INTEGER NOT NULL) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS phrase_time(word TEXT PRIMARY KEY, time INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS lime_core(key TEXT PRIMARY KEY, value TEXT);
CREATE INDEX IF NOT EXISTS [array_idx_code] ON [array](code);
CREATE INDEX IF NOT EXISTS [array10_idx_code] ON [array10](code);
CREATE INDEX IF NOT EXISTS [cj_idx_code] ON [cj](code);
CREATE INDEX IF NOT EXISTS [cj4_idx_code] ON [cj4](code);
CREATE INDEX IF NOT EXISTS [cj5_idx_code] ON [cj5](code);
CREATE INDEX IF NOT EXISTS [custom_idx_code] ON [custom](code);
CREATE INDEX IF NOT EXISTS [dayi_idx_code] ON [dayi](code);
CREATE INDEX IF NOT EXISTS [ecj_idx_code] ON [ecj](code);
CREATE INDEX IF NOT EXISTS [ez_idx_code] ON [ez](code);
CREATE INDEX IF NOT EXISTS [hs_idx_code] ON [hs](code);
CREATE INDEX IF NOT EXISTS [phonetic_idx_code] ON [phonetic](code);
CREATE INDEX IF NOT EXISTS [imtable1_idx_code] ON [pinyin](code);
CREATE INDEX IF NOT EXISTS [scj_idx_code] ON [scj](code);
CREATE INDEX IF NOT EXISTS [tricode_idx_code] ON [tricode](code);
CREATE INDEX IF NOT EXISTS [wb_idx_code] ON [wb](code);
CREATE INDEX IF NOT EXISTS [imtable2_idx_code] ON [imtable2](code);
CREATE INDEX IF NOT EXISTS [imtable3_idx_code] ON [imtable3](code);
CREATE INDEX IF NOT EXISTS [imtable4_idx_code] ON [imtable4](code);
CREATE INDEX IF NOT EXISTS [imtable5_idx_code] ON [imtable5](code);
CREATE INDEX IF NOT EXISTS [imtable6_idx_code] ON [imtable6](code);
CREATE INDEX IF NOT EXISTS [imtable7_idx_code] ON [imtable7](code);
CREATE INDEX IF NOT EXISTS [imtable8_idx_code] ON [imtable8](code);
CREATE INDEX IF NOT EXISTS [imtable9_idx_code] ON [imtable9](code);
CREATE INDEX IF NOT EXISTS [imtable10_idx_code] ON [imtable10](code);
CREATE INDEX IF NOT EXISTS [mapping_idx_code] ON [mapping](code);
CREATE INDEX IF NOT EXISTS phonetic_idx_code3r ON phonetic(code3r);
CREATE INDEX IF NOT EXISTS related_idx_pword ON related(pword);
CREATE INDEX IF NOT EXISTS related_idx_cword ON related(cword);
CREATE UNIQUE INDEX IF NOT EXISTS keyboard_code_idx ON keyboard(code);
CREATE INDEX IF NOT EXISTS idx_emoji_group ON emoji_data(group_name, sort_order);
CREATE INDEX IF NOT EXISTS dictionary_word_idx ON dictionary(word);
CREATE INDEX IF NOT EXISTS dictionary_score_basescore_idx ON dictionary(score DESC, basescore DESC);
-- The last statement can fail, because a Windows version can lack FTS4. The upgrade then continues.
CREATE VIRTUAL TABLE IF NOT EXISTS emoji_fts USING fts4(name_en, name_tw, tags_en, tags_tw, tokenize=unicode61 "remove_diacritics=1", content=emoji_data);
