mod paste;
pub use paste::spreadsheet;

use crate::latex::plain::{escape, valid_label};
use anyhow::{Result, ensure};
use std::fmt::Write as _;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

impl Align {
    pub fn next(self) -> Self {
        match self {
            Self::Left => Self::Center,
            Self::Center => Self::Right,
            Self::Right => Self::Left,
        }
    }

    fn spec(self) -> char {
        match self {
            Self::Left => 'l',
            Self::Center => 'c',
            Self::Right => 'r',
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    pub cells: Vec<Vec<String>>,
    pub align: Vec<Align>,
    pub caption: String,
    pub label: String,
}

impl Table {
    pub fn resize(&mut self, rows: usize, columns: usize) {
        self.cells.resize_with(rows, Vec::new);
        self.align.resize(columns, Align::default());
        for row in &mut self.cells {
            row.resize(columns, String::new());
        }
    }

    pub fn latex(&self) -> Result<String> {
        ensure!(
            !self.cells.is_empty()
                && !self.align.is_empty()
                && self.cells.iter().all(|r| r.len() == self.align.len()),
            "Check the size of the grid."
        );
        let label = self.label.trim();
        ensure!(
            valid_label(label),
            "Label may contain letters, digits and : . _ - /"
        );
        let mut out = String::from("\\begin{table}[htbp]\n  \\centering\n");
        if !self.caption.trim().is_empty() {
            writeln!(out, "  \\caption{{{}}}", escape(&self.caption))?;
        } else if !label.is_empty() {
            out.push_str("  \\refstepcounter{table}\n");
        }
        if !label.is_empty() {
            writeln!(out, "  \\label{{{label}}}")?;
        }
        let spec: String = self.align.iter().map(|a| a.spec()).collect();
        writeln!(out, "  \\begin{{tabular}}{{{spec}}}")?;
        for row in &self.cells {
            out.push_str("    ");
            for (i, cell) in row.iter().enumerate() {
                if i > 0 {
                    out.push_str(" & ");
                }
                if cell.contains('\n') {
                    let lines = cell
                        .split('\n')
                        .map(|s| format!("{{{}}}", escape(s)))
                        .collect::<Vec<_>>();
                    write!(
                        out,
                        "\\shortstack[{}]{{{}}}",
                        self.align[i].spec(),
                        lines.join(r" \\ ")
                    )?;
                } else {
                    // A leading bracket after a row break would be read as an optional length.
                    if i == 0 && cell.trim_start().starts_with('[') {
                        write!(out, "{{{}}}", escape(cell))?;
                    } else {
                        out.push_str(&escape(cell));
                    }
                }
            }
            out.push_str(" \\\\\n");
        }
        out.push_str("  \\end{tabular}\n\\end{table}\n");
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn compile(table: &Table) -> Result<()> {
        let root = tempfile::tempdir()?;
        let doc = format!(
            "\\documentclass{{article}}\n\\begin{{document}}\n{}\\end{{document}}\n",
            table.latex()?
        );
        std::fs::write(root.path().join("main.tex"), doc)?;
        let (tx, _rx) = async_channel::unbounded();
        let built = crate::compiler::compile(
            &root.path().canonicalize()?,
            "main.tex",
            &std::sync::atomic::AtomicBool::new(false),
            &tx,
            false,
        )?;
        assert!(built.data.starts_with(b"%PDF"));
        Ok(())
    }

    #[test]
    fn mixed_table_escapes_plain_text_and_compiles() -> Result<()> {
        let t = Table {
            align: vec![Align::Left, Align::Center, Align::Right],
            caption: "A & B ~ 50%".into(),
            label: "tab:prices_2026".into(),
            cells: vec![
                vec!["Café".into(), "R&D".into(), "$15".into()],
                vec![r"\demo{#1}".into(), "^x_a".into(), "15%".into()],
            ],
        };
        let source = t.latex()?;
        assert!(source.contains(r"\caption{A \& B \textasciitilde{} 50\%}"));
        assert!(source.contains(r"\label{tab:prices_2026}"));
        assert!(source.contains(r"\begin{tabular}{lcr}"));
        assert!(source.contains(r"Café & R\&D & \$15 \\"));
        assert!(source.contains(r"\textbackslash{}demo\{\#1\} & \textasciicircum{}x\_a & 15\% \\"));
        compile(&t)
    }

    #[test]
    fn resize_preserves_overlap_and_prevents_label_injection() {
        let mut t = Table::default();
        t.resize(3, 2);
        t.cells[0][0] = "one".into();
        t.align[1] = Align::Right;
        t.resize(1, 3);
        assert_eq!(t.cells[0], ["one", "", ""]);
        assert_eq!(t.align, [Align::Left, Align::Right, Align::Left]);
        t.label = "tab:x".into();
        assert!(t.latex().unwrap().contains(r"\refstepcounter{table}"));
        t.label = r"x}\input{other".into();
        assert!(t.latex().is_err());
    }
}
