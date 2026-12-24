//! The tables of the input methods in the LIME v105 schema, for the 連打 search. It reads only.
use crate::codes::{Column, Row, Table};
use crate::entry::{Entry, Result, Rows};
use crate::model::Model;
use crate::selection::Dictionary;
use std::cell::RefCell;
use std::ffi::CStr;

struct Statements {
    name: &'static str,
    code: &'static str,
    code3r: &'static str,
    code_length: &'static str,
    code3r_length: &'static str,
}

// The order is the order of LIME for an exact match: characters with a score, then the scores.
// A table without scores keeps the order of its source.
macro_rules! select {
    ($table:literal, $column:literal) => {
        concat!(
            "SELECT coalesce(code,''),word FROM ", $table, " WHERE ", $column, "=? AND word<>''
            ORDER BY length(word)=1 AND (score>0 OR basescore>0) DESC,score DESC,basescore DESC,_id\0"
        )
    };
}
macro_rules! longest {
    ($table:literal, $column:literal) => {
        concat!("SELECT coalesce(max(length(", $column, ")),0) FROM ", $table, " WHERE length(word)=1\0")
    };
}
macro_rules! tables {
    ($($table:literal)*) => {
        &[$(Statements {
            name: $table,
            code: select!($table, "code"),
            code3r: select!($table, "code3r"),
            code_length: longest!($table, "code"),
            code3r_length: longest!($table, "code3r"),
        }),*]
    };
}
/// The mapping tables of LIME v105. A name from the host is never a part of a statement.
const TABLES: &[Statements] = tables!(
    "phonetic" "dayi" "array" "array10" "cj" "cj4" "cj5" "scj" "ecj" "ez" "hs" "pinyin" "tricode" "wb" "custom"
    "imtable2" "imtable3" "imtable4" "imtable5" "imtable6" "imtable7" "imtable8" "imtable9" "imtable10"
);

fn sql(text: &'static str) -> &'static CStr {
    CStr::from_bytes_with_nul(text.as_bytes()).unwrap()
}

/// A table of an input method. It has no rows in memory.
pub struct Info {
    statements: &'static Statements,
    code: usize,
    code3r: usize,
}

impl Info {
    /// Open the table again if the version of the data changes.
    pub fn open(model: &Model, name: &str) -> Result<Self> {
        let statements = TABLES.iter().find(|table| table.name == name).ok_or(1)?;
        let length = |text| model.db.number(sql(text)).map(|n| n.max(0) as usize);
        Ok(Self {
            statements,
            code: length(statements.code_length)?,
            code3r: length(statements.code3r_length)?,
        })
    }
}

/// The model and a table use one connection. The search reads one of them at a time.
pub struct Shared<'a>(pub &'a RefCell<&'a mut Model>);

impl Dictionary for Shared<'_> {
    /// The search keeps each row until the end of the input, so the cache of the model is not necessary.
    fn lookup(&mut self, word: &[u16]) -> Result<Entry> {
        let mut model = self.0.borrow_mut();
        let mut found = model.db.query(
            c"SELECT basescore,userscore,nullif(customorder,-3) FROM ngram WHERE context='' AND word=?
            AND (customorder IS NULL OR customorder>=-1 OR customorder=-3)",
            &[word],
        )?;
        Ok(if found.next()? {
            Entry { base: found.base(0), uses: found.int(1), order: found.int(2) }
        } else {
            Entry::default()
        })
    }
    fn scan(&mut self, context: &[u16], head: &[u16]) -> Result<Rows> {
        self.0.borrow_mut().scan(context, head)
    }
}

pub struct Mapping<'a> {
    pub model: &'a RefCell<&'a mut Model>,
    pub info: &'a Info,
}

impl Table for Mapping<'_> {
    fn longest(&self, column: Column) -> usize {
        match column {
            Column::Code => self.info.code,
            Column::Code3r => self.info.code3r,
        }
    }

    fn rows(&mut self, column: Column, code: &[u16]) -> Result<Vec<Row>> {
        let statement = match column {
            Column::Code => self.info.statements.code,
            Column::Code3r => self.info.statements.code3r,
        };
        let mut model = self.model.borrow_mut();
        let mut found = model.db.query(sql(statement), &[code])?;
        let mut rows = Vec::new();
        while found.next()? {
            rows.push(Row { code: found.text(0)?, word: found.text(1)? });
        }
        Ok(rows)
    }
}

impl Model {
    /// The version of the data that this connection reads. Call it between `begin` and `end`.
    /// `data_version` shows the writes of other connections, and `total_changes` the writes of this one.
    pub fn version(&mut self) -> Result<[i32; 3]> {
        let other = self.db.number(c"PRAGMA data_version")?;
        let own = self.db.number(c"SELECT total_changes()")?;
        Ok([other, own, self.generation])
    }
}

#[cfg(test)]
mod tests;
