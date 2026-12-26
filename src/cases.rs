//! The reference cases of LIME in txt/ld_qp_cases.json, for the tests only.
//! LIME ran these cases on Android. The field `about` of the file describes the format.
use crate::keys::Keyboard;
use serde_json::Value;

pub struct Case(Value);

/// A row of a case: code, word, score, and base score.
pub type Row = (String, String, i64, i64);

/// All cases of these areas.
pub fn area(names: &[&str]) -> Vec<Case> {
    let text = include_str!("../txt/ld_qp_cases.json");
    let file: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap();
    assert_eq!(file["format"], 1);
    let cases = file["cases"].as_array().unwrap();
    let found = cases.iter().filter(|case| names.contains(&case["area"].as_str().unwrap()));
    found.map(|case| Case(case.clone())).collect()
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

impl Case {
    pub fn id(&self) -> String {
        text(&self.0["id"])
    }

    pub fn table(&self) -> String {
        text(&self.0["table"])
    }

    /// No keyboard means Hsu or ETEN26. LD does not support them.
    pub fn keyboard(&self) -> Option<Keyboard> {
        match self.0["settings"]["phonetic_keyboard_type"].as_str() {
            None | Some("phonetic") => Some(Keyboard::Standard),
            Some("eten") => Some(Keyboard::Eten),
            Some(_) => None,
        }
    }

    pub fn rows(&self) -> Vec<Row> {
        let rows = self.0["rows"].as_array().unwrap();
        let number = |value: &Value| value.as_i64().unwrap_or(0);
        rows.iter().map(|r| (text(&r[0]), text(&r[1]), number(&r[2]), number(&r[3]))).collect()
    }

    pub fn has(&self, field: &str) -> bool {
        !self.0[field].is_null()
    }

    pub fn steps(&self) -> &[Value] {
        self.0["steps"].as_array().unwrap()
    }

    /// The words of the table rows that learning writes, in their order. A proposed result has priority over Android.
    pub fn saved(&self) -> Vec<String> {
        let places = [&self.0["proposed"]["writes"]["table"], &self.0["expect"]["android"]["writes"]["table"]];
        let rows = places.into_iter().find_map(|rows| rows.as_array());
        rows.into_iter().flatten().map(|row| text(&row[2])).collect()
    }

    /// The related pairs that LIME writes, with their scores
    pub fn related(&self) -> Vec<(String, String, i64)> {
        let rows = self.0["expect"]["android"]["writes"]["related"].as_array().unwrap();
        rows.iter().map(|r| (text(&r[0]), text(&r[1]), r[2].as_i64().unwrap())).collect()
    }

    pub fn setting(&self, name: &str) -> Option<bool> {
        self.0["settings"][name].as_bool()
    }

    /// The expected result of a step. A proposed result of the case has priority over Android.
    pub fn expected(&self, step: usize, field: &str) -> Value {
        let proposed = &self.0["proposed"];
        let places = [
            &proposed["steps"][step][field],
            &proposed[field],
            &self.0["expect"]["android"]["steps"][step][field],
        ];
        places.into_iter().find(|v| !v.is_null()).cloned().unwrap_or(Value::Null)
    }
}

mod tests {
    use super::*;
    use crate::keys::remap;

    #[test]
    fn the_reader_finds_all_cases() {
        let areas = ["remap", "split", "session", "learning", "runtime", "query", "settings"];
        assert_eq!(area(&areas).len(), 88);
    }

    #[test]
    fn area_remap() {
        let mut used = 0;
        for case in area(&["remap"]) {
            let Some(keyboard) = case.keyboard() else { continue };
            for (i, step) in case.steps().iter().enumerate() {
                let code = remap(keyboard, step["remap"].as_str().unwrap());
                assert_eq!(String::from_utf16(&code).unwrap(), case.expected(i, "code"), "{}", case.id());
                used += 1;
            }
        }
        // The other nine cases are for Hsu and ETEN26.
        assert_eq!(used, 2);
    }
}
