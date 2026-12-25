use super::{Align, Table, encoded};
use crate::latex;
use anyhow::{Context as _, Result, bail, ensure};
use regex::Regex;
use std::{ops::Range, sync::LazyLock};

/// Include the float as a hit target only when it has a single tabular.
pub fn tabular_at(text: &str, at: usize) -> Option<Range<usize>> {
    static MARK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\(begin|end)\s*\{(table\*?|tabular\*?)\}").unwrap());
    let code = latex::code_only(text);
    let mut stack = Vec::new();
    let mut tables = Vec::new();
    let mut float = None;
    for mark in MARK.captures_iter(&code) {
        let name = mark.get(2)?.as_str();
        let hit = mark.get(0)?;
        if &mark[1] == "begin" {
            stack.push((name, hit.start()));
            continue;
        }
        let Some((opened, start)) = stack.pop() else {
            continue;
        };
        if opened != name {
            continue;
        }
        let range = start..hit.end();
        if name.starts_with("tabular") {
            if range.contains(&at) {
                return Some(range);
            }
            tables.push(range);
        } else if range.contains(&at) {
            float = Some(range);
        }
    }
    let float = float?;
    let mut inside = tables.into_iter().filter(|r| float.contains(&r.start));
    let first = inside.next()?;
    inside.next().is_none().then_some(first)
}

struct Row {
    before: String,
    raw: Vec<String>,
    terminated: bool,
}

/// Retain the source fragments between editable values. Untouched cells keep
/// their spelling and spacing, even in a document with mixed line endings.
pub struct Existing {
    pub model: Table,
    opening: String,
    spec: String,
    rows: Vec<Row>,
    ending: String,
}

fn decode(raw: &str) -> Result<String> {
    let mut txt = raw.trim();
    if let Some(inner) = txt
        .strip_prefix('{')
        .and_then(|s| s.strip_suffix('}'))
        .filter(|s| s.starts_with('['))
    {
        txt = inner;
    }
    let mut result = String::new();
    while !txt.is_empty() {
        if let Some(rest) = txt.strip_prefix(r"\textbackslash{}") {
            result.push('\\');
            txt = rest;
        } else if let Some(rest) = txt.strip_prefix(r"\textasciitilde{}") {
            result.push('~');
            txt = rest;
        } else if let Some(rest) = txt.strip_prefix(r"\textasciicircum{}") {
            result.push('^');
            txt = rest;
        } else if let Some(rest) = txt.strip_prefix('\\') {
            let ch = rest.chars().next().context("Unfinished cell command")?;
            ensure!(r"#%&$_{}".contains(ch), "Table contains commands or spans");
            result.push(ch);
            txt = &rest[ch.len_utf8()..];
        } else {
            let ch = txt.chars().next().unwrap();
            ensure!(!"#%&$_{}~^".contains(ch), "Table contains TeX markup");
            result.push(ch);
            txt = &txt[ch.len_utf8()..];
        }
    }
    Ok(result)
}

impl Existing {
    pub fn parse(text: &str) -> Result<Self> {
        static BEGIN: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^\\begin\s*\{tabular\}\s*(?:\[[tbc]\]\s*)?\{([lcr|\s]+)\}").unwrap()
        });
        static END: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"\\end\s*\{tabular\}$").unwrap());
        static PREFIX: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^\s*(?:\\(?:hline|toprule|midrule|bottomrule)\b\s*)*").unwrap()
        });
        static SEP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\.|&").unwrap());
        let spec = BEGIN
            .captures(text)
            .and_then(|c| c.get(1))
            .context("Unsupported table alignment")?;
        let end = END.find(text).context("Missing end of tabular")?.start();
        let mut model = Table::default();
        model.align = spec
            .as_str()
            .chars()
            .filter_map(|c| match c {
                'l' => Some(Align::Left),
                'c' => Some(Align::Center),
                'r' => Some(Align::Right),
                _ => None,
            })
            .collect();
        ensure!(!model.align.is_empty(), "No columns");
        let mut at = spec.end() + 1;
        let mut rows = Vec::new();
        while at < end {
            let head = at + PREFIX.find(&text[at..end]).unwrap().end();
            if head == end {
                break;
            }
            ensure!(
                !text[head..end].starts_with('['),
                "Optional row lengths require source editing"
            );
            let mut raw = Vec::new();
            let mut cell = head;
            let mut next = end;
            let mut terminated = false;
            for mark in SEP.find_iter(&text[head..end]) {
                match mark.as_str() {
                    "&" => {
                        raw.push(text[cell..head + mark.start()].to_string());
                        cell = head + mark.end();
                    }
                    r"\\" => {
                        raw.push(text[cell..head + mark.start()].to_string());
                        terminated = true;
                        next = head + mark.end();
                        break;
                    }
                    _ => {}
                }
            }
            if !terminated {
                raw.push(text[cell..end].to_string());
            }
            ensure!(
                raw.len() == model.align.len(),
                "Uneven row or unsupported span"
            );
            model
                .cells
                .push(raw.iter().map(|s| decode(s)).collect::<Result<Vec<_>>>()?);
            rows.push(Row {
                before: text[at..head].to_string(),
                raw,
                terminated,
            });
            at = next;
        }
        ensure!(!rows.is_empty(), "No editable cells");
        Ok(Self {
            model,
            opening: text[..spec.start()].to_string(),
            spec: spec.as_str().into(),
            rows,
            ending: text[at..].to_string(),
        })
    }

    fn alignment(&self, align: &[Align]) -> String {
        let mut spec = String::new();
        let mut n = 0;
        for ch in self.spec.chars() {
            if matches!(ch, 'l' | 'c' | 'r') {
                if n < align.len() {
                    spec.push(align[n].spec());
                }
                n += 1;
                if n == self.model.align.len() {
                    spec.extend(align.iter().skip(n).map(|a| a.spec()));
                }
            } else if n < align.len() || n == self.model.align.len() {
                spec.push(ch);
            }
        }
        spec
    }

    pub fn update(&self, grid: &Table) -> Result<String> {
        let mut out = self.opening.clone();
        out.push_str(&self.alignment(&grid.align));
        out.push('}');
        for (r, cells) in grid.cells.iter().enumerate() {
            if cells.len() != grid.align.len() {
                bail!("Incomplete row");
            }
            let old = self.rows.get(r);
            out.push_str(old.map_or("\n    ", |row| row.before.as_str()));
            for (i, value) in cells.iter().enumerate() {
                if i > 0 {
                    out.push('&');
                }
                if let Some(raw) = old.and_then(|row| row.raw.get(i)) {
                    if value == &self.model.cells[r][i] {
                        out.push_str(raw);
                    } else {
                        let before = raw.len() - raw.trim_start().len();
                        out.push_str(&raw[..before]);
                        out.push_str(&encoded(value, i, grid.align[i]));
                        out.push_str(&raw[raw.trim_end().len().max(before)..]);
                    }
                } else {
                    if i > 0 {
                        out.push(' ');
                    }
                    out.push_str(&encoded(value, i, grid.align[i]));
                    out.push(' ');
                }
            }
            if r + 1 < grid.cells.len() || old.is_none_or(|row| row.terminated) {
                out.push_str(r"\\");
            }
        }
        out.push_str(&self.ending);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn patch_only_selected_cells_and_alignment() -> Result<()> {
        let doc = "Intro α\n\\begin{table}[t]\\caption{Results}\\label{tab:test}\r\n\\begin{tabular}[t]{|l| r|}\r\n\\hline\n  A \\& B &  10\\% \\\\\r\n  Café & 2\\\\ \\hline\n\\end{tabular}\n\\end{table}\nEnd";
        let range = tabular_at(doc, doc.find("caption").unwrap()).unwrap();
        assert_eq!(
            Some(range.clone()),
            tabular_at(doc, doc.find("Café").unwrap())
        );
        let edit = Existing::parse(&doc[range.clone()])?;
        assert_eq!(edit.model.cells[0], ["A & B", "10%"]);
        assert_eq!(edit.update(&edit.model)?, &doc[range.clone()]);
        let mut model = edit.model.clone();
        model.cells[1][1] = "$4 & 5".into();
        model.align[0] = Align::Center;
        let mut changed = doc.to_string();
        changed.replace_range(range, &edit.update(&model)?);
        assert_eq!(
            changed,
            doc.replace("|l|", "|c|")
                .replace("& 2", &format!("& {}", r"\$4 \& 5"))
        );
        Ok(())
    }

    #[test]
    fn add_and_remove_rows_and_columns_with_unterminated_final_row() -> Result<()> {
        let edit = Existing::parse(r"\begin{tabular}{|ll|} A & B \\ 1 & 2\end{tabular}")?;
        let mut model = edit.model.clone();
        for (r, c) in [(3, 3), (1, 1)] {
            model.resize(r, c);
            let text = edit.update(&model)?;
            assert_eq!(Existing::parse(&text)?.model, model);
        }
        Ok(())
    }

    #[test]
    fn leave_unknown_constructs_in_source() {
        for cell in [
            r"\multicolumn{2}{l}{x}",
            r"\mine{x}",
            r"$y$",
            r"one % note",
            r"\multirow{2}{*}{a}",
        ] {
            assert!(
                Existing::parse(&format!("\\begin{{tabular}}{{l}}{cell}\\end{{tabular}}")).is_err()
            );
        }
        assert!(tabular_at(r"% \begin{tabular}{l}A\end{tabular}", 12).is_none());
    }
}
