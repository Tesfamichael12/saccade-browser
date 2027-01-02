//! Tables and lists of a page as CSV or JSON.

use std::fmt::Write as _;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::error::{Error, Result};
use crate::observation::escape_text;

/// Most cells that are read from one page.
const MAX_CELLS: usize = 200_000;

/// Reads all visible tables and lists. It runs in our own script world, so the page cannot change
/// it. Merged cells keep their text in the first place and leave the others empty, so that every
/// column stays in its place.
pub(crate) const READ: &str = r#"(limit => {
  const shown = element => element.getClientRects().length > 0;
  const text = element => (element.innerText || '').replace(/\s+/g, ' ').trim();
  const found = [];
  let cells = 0, cut = false;
  const name = element => {
    const label = element.getAttribute('aria-label');
    const by = (element.getAttribute('aria-labelledby') || '').split(/\s+/)
      .map(id => id && document.getElementById(id)).filter(Boolean).map(text).join(' ');
    if (by || label) return by || label;
    if (element.caption) return text(element.caption);
    let before = null;
    for (const heading of document.querySelectorAll('h1,h2,h3,h4,h5,h6'))
      if (heading.compareDocumentPosition(element) & Node.DOCUMENT_POSITION_FOLLOWING && shown(heading)) before = heading;
    return before ? text(before) : '';
  };
  const add = (element, kind, rows, header) => {
    if (rows.length) found.push({kind, name: name(element).slice(0, 200), header, rows});
  };
  for (const table of document.querySelectorAll('table, [role=table], [role=grid], ul, ol')) {
    if (!shown(table)) continue;
    if (table.matches('ul, ol') && !table.matches('[role=table], [role=grid]')) {
      const rows = [];
      for (const item of table.children) {
        if (!shown(item)) continue;
        if (++cells > limit) { cut = true; break; }
        rows.push([text(item)]);
      }
      add(table, 'list', rows, false);
      continue;
    }
    const real = table.tagName === 'TABLE';
    const lines = real ? [...table.rows]
      : [...table.querySelectorAll('[role=row]')].filter(row => row.closest('[role=table], [role=grid]') === table);
    const rows = [], carried = new Map();
    let header = false;
    for (const line of lines) {
      if (!shown(line) || cut) continue;
      const own = real ? [...line.cells]
        : [...line.querySelectorAll('[role=cell], [role=gridcell], [role=columnheader], [role=rowheader]')];
      const row = [];
      const skip = () => {
        while (carried.get(row.length) > 0) {
          carried.set(row.length, carried.get(row.length) - 1);
          row.push('');
        }
      };
      for (const cell of own) {
        skip();
        const wide = Math.min(cell.colSpan || 1, 100), high = Math.min(cell.rowSpan || 1, 1000);
        for (let index = 0; index < wide; index++) {
          if (high > 1) carried.set(row.length, high - 1);
          row.push(index ? '' : text(cell));
        }
        cells += wide;
      }
      skip();
      if (cells > limit) { cut = true; break; }
      if (!rows.length) header = own.length > 0 && own.every(cell => cell.tagName === 'TH' || cell.getAttribute('role') === 'columnheader');
      if (own.length) rows.push(row);
    }
    add(table, 'table', rows, header);
  }
  return {found, cut};
})"#;

pub(crate) fn script() -> String {
    format!("{READ}({MAX_CELLS})")
}

/// One table or list.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Table {
    /// `table` or `list`.
    pub kind: String,
    /// Its label or caption, or the heading before it.
    pub name: String,
    /// The first row has the names of the columns.
    pub header: bool,
    /// Text of every cell.
    pub rows: Vec<Vec<String>>,
}

/// Everything found on a page.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct Found {
    pub found: Vec<Table>,
    /// The page has more than we read.
    pub cut: bool,
}

/// The chosen table. A page with several needs a number.
pub(crate) fn choose(tables: &[Table], number: Option<usize>) -> Result<&Table> {
    let problem = |text: String| Error::browser("table_not_found", text);
    match (number, tables) {
        (_, []) => Err(problem("there is no visible table or list".to_owned())),
        (None, [only]) => Ok(only),
        (None, several) => Err(problem(format!(
            "choose one with its number:\n{}",
            list(several)
        ))),
        (Some(number), all) => number
            .checked_sub(1)
            .and_then(|index| all.get(index))
            .ok_or_else(|| {
                problem(format!(
                    "there is no number {number}; choose one of:\n{}",
                    list(all)
                ))
            }),
    }
}

/// One line for each table.
fn list(tables: &[Table]) -> String {
    let mut text = String::new();
    for (index, table) in tables.iter().enumerate() {
        let columns = table.rows.iter().map(Vec::len).max().unwrap_or_default();
        let _ = writeln!(
            text,
            "{}. {} \"{}\", {} rows, {columns} columns",
            index + 1,
            table.kind,
            escape_text(&table.name),
            table.rows.len()
        );
    }
    text.pop();
    text
}

impl Table {
    /// Comma-separated values (RFC 4180).
    #[must_use]
    pub fn to_csv(&self) -> String {
        let cell = |text: &String| {
            if text.contains(['"', ',', '\n', '\r']) {
                format!("\"{}\"", text.replace('"', "\"\""))
            } else {
                text.clone()
            }
        };
        let lines = self
            .rows
            .iter()
            .map(|row| row.iter().map(cell).collect::<Vec<_>>().join(","));
        lines.collect::<Vec<_>>().join("\n")
    }

    /// A list of objects when the columns have names, and a list of lists otherwise.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let Some((names, rows)) = self.rows.split_first().filter(|_| self.header) else {
            return json!(self.rows);
        };
        let mut keys: Vec<String> = Vec::new();
        let width = self.rows.iter().map(Vec::len).max().unwrap_or_default();
        for index in 0..width {
            let name = names.get(index).filter(|name| !name.is_empty());
            let name = name.map_or_else(|| format!("column {}", index + 1), Clone::clone);
            let mut key = name.clone();
            let mut number = 2;
            while keys.contains(&key) {
                key = format!("{name} ({number})");
                number += 1;
            }
            keys.push(key);
        }
        rows.iter()
            .map(|row| {
                let cells = keys.iter().cloned().zip(row.iter().map(|cell| json!(cell)));
                Value::Object(Map::from_iter(cells))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(header: bool, rows: &[&[&str]]) -> Table {
        let row = |row: &&[&str]| row.iter().map(|cell| (*cell).to_owned()).collect();
        Table {
            kind: "table".to_owned(),
            name: "Orders".to_owned(),
            header,
            rows: rows.iter().map(row).collect(),
        }
    }

    #[test]
    fn csv_keeps_special_characters() {
        let table = table(true, &[&["Name", "Note"], &["ዳቦ", "a, \"b\""]]);
        assert_eq!(table.to_csv(), "Name,Note\nዳቦ,\"a, \"\"b\"\"\"");
    }

    #[test]
    fn json_uses_the_names_of_columns() {
        let named = table(true, &[&["Name", "", "Name"], &["a", "b", "c"]]);
        assert_eq!(
            named.to_json(),
            json!([{"Name": "a", "column 2": "b", "Name (2)": "c"}])
        );
        assert_eq!(table(false, &[&["a", "b"]]).to_json(), json!([["a", "b"]]));
    }

    #[test]
    fn several_tables_need_a_number() {
        let tables = [table(true, &[&["a"]]), table(true, &[&["b"]])];
        assert_eq!(choose(&tables, Some(2)).unwrap(), &tables[1]);
        assert_eq!(choose(&tables[..1], None).unwrap(), &tables[0]);
        for (tables, number) in [
            (&tables[..], None),
            (&tables, Some(0)),
            (&tables, Some(3)),
            (&[], None),
        ] {
            assert_eq!(
                choose(tables, number).unwrap_err().code(),
                "table_not_found"
            );
        }
    }
}
