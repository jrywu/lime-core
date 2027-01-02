-- Purpose: the input tables of the desktop programs. They belong to the common schema, and they have no rows on a phone.
-- Use: src/common.rs runs these statements in each new database and in an upgrade. scripts/add_input_tables.py of DIME runs them in the seed.
-- array40 has the columns of a LIME table. In the other tables, position counts the rows of one code from 1. It never
-- changes: in array_shortcode it is the place of the selection key, and the word U+2394 is an empty place.
-- A semicolon ends each statement. Do not use a semicolon in a text or in a comment.
CREATE TABLE IF NOT EXISTS [array40](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text, word text, related text, score integer, basescore integer, userversion INTEGER);
CREATE TABLE IF NOT EXISTS [array_ext_b](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, position integer, word text);
CREATE TABLE IF NOT EXISTS [array_ext_cd](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, position integer, word text);
CREATE TABLE IF NOT EXISTS [array_ext_ej](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, position integer, word text);
CREATE TABLE IF NOT EXISTS [array_shortcode](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, position integer, word text);
CREATE TABLE IF NOT EXISTS [array_special](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, position integer, word text);
CREATE TABLE IF NOT EXISTS [array_phrase](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, position integer, word text);
CREATE TABLE IF NOT EXISTS [phonetic_symbol](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, position integer, word text);
CREATE INDEX IF NOT EXISTS [array40_idx_code] ON [array40](code);
CREATE UNIQUE INDEX IF NOT EXISTS [array_ext_b_idx_code] ON [array_ext_b](code, position);
CREATE UNIQUE INDEX IF NOT EXISTS [array_ext_cd_idx_code] ON [array_ext_cd](code, position);
CREATE UNIQUE INDEX IF NOT EXISTS [array_ext_ej_idx_code] ON [array_ext_ej](code, position);
CREATE UNIQUE INDEX IF NOT EXISTS [array_shortcode_idx_code] ON [array_shortcode](code, position);
CREATE UNIQUE INDEX IF NOT EXISTS [array_special_idx_code] ON [array_special](code, position);
CREATE UNIQUE INDEX IF NOT EXISTS [array_phrase_idx_code] ON [array_phrase](code, position);
CREATE UNIQUE INDEX IF NOT EXISTS [phonetic_symbol_idx_code] ON [phonetic_symbol](code, position);
CREATE INDEX IF NOT EXISTS [array_ext_b_idx_word] ON [array_ext_b](word);
CREATE INDEX IF NOT EXISTS [array_ext_cd_idx_word] ON [array_ext_cd](word);
CREATE INDEX IF NOT EXISTS [array_ext_ej_idx_word] ON [array_ext_ej](word);
CREATE INDEX IF NOT EXISTS [array_shortcode_idx_word] ON [array_shortcode](word);
CREATE INDEX IF NOT EXISTS [array_special_idx_word] ON [array_special](word);
CREATE INDEX IF NOT EXISTS [array_phrase_idx_word] ON [array_phrase](word);
CREATE INDEX IF NOT EXISTS [phonetic_symbol_idx_word] ON [phonetic_symbol](word);
