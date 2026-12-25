use super::Table;
use anyhow::{Result, ensure};

/// Spreadsheet applications quote a cell to include a tab, newline or literal quote.
/// Retain all empty cells, including the final one before a record separator.
pub fn spreadsheet(text: &str) -> Result<(Table, Option<String>)> {
    const MAX_CELLS: usize = 50_000;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    ensure!(!text.is_empty(), "Copy a spreadsheet range first.");
    ensure!(
        text.len() <= 2 * 1024 * 1024,
        "Copy a smaller range (up to 2 MiB)."
    );
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut chars = text.chars().peekable();
    let mut table = Table::default();
    let mut row = Vec::new();
    let mut width = 0;
    let mut cells = 0;
    loop {
        let mut cell = String::new();
        if chars.next_if_eq(&'"').is_some() {
            loop {
                match chars.next() {
                    Some('"') if chars.next_if_eq(&'"').is_some() => cell.push('"'),
                    Some('"') => break,
                    Some(c) => cell.push(c),
                    None => anyhow::bail!("Unclosed quoted cell in row {}.", table.cells.len() + 1),
                }
            }
            ensure!(
                matches!(chars.peek(), None | Some('\t' | '\n')),
                "Unexpected text after quoted cell in row {}.",
                table.cells.len() + 1
            );
        } else {
            while let Some(ch) = chars.next_if(|c| !matches!(c, '\t' | '\n')) {
                cell.push(ch);
            }
        }
        row.push(cell);
        cells += 1;
        ensure!(
            cells <= MAX_CELLS,
            "Copy a smaller range (up to {MAX_CELLS} cells)."
        );
        if chars.next() == Some('\t') {
            continue;
        }
        width = width.max(row.len());
        table.cells.push(std::mem::take(&mut row));
        if chars.peek().is_none() {
            break;
        }
    }
    // Check the padded size before allocating. A single very wide row may be
    // followed by thousands of one-cell rows.
    let height = table.cells.len();
    ensure!(
        height <= MAX_CELLS / width,
        "Uneven rows would exceed {MAX_CELLS} cells."
    );
    let short: Vec<_> = table
        .cells
        .iter()
        .enumerate()
        .filter(|(_, r)| r.len() < width)
        .map(|(i, _)| (i + 1).to_string())
        .collect();
    let notice = (!short.is_empty()).then(|| {
        let list = short[..short.len().min(8)].join(", ");
        let rest = if short.len() > 8 {
            format!(" and {} more", short.len() - 8)
        } else {
            String::new()
        };
        let unit = if short.len() == 1 { "row" } else { "rows" };
        format!("Uneven rows. Added empty cells to {unit} {list}{rest}.")
    });
    table.resize(height, width);
    Ok((table, notice))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spreadsheet_layout_and_pdf() -> Result<()> {
        let (table, notice) = spreadsheet(
            "\u{feff}Café\t\tR&D\t50%\r\n\"[a]\tb\"\t\"\"\"yes\"\"\"\t\"first\r\nsecond\"\t\r\n",
        )?;
        assert_eq!(table.cells[0], ["Café", "", "R&D", "50%"]);
        assert_eq!(table.cells[1], ["[a]\tb", "\"yes\"", "first\nsecond", ""]);
        assert_eq!(table.cells.len(), 2);
        assert!(notice.is_none());
        let source = table.latex()?;
        assert!(source.contains(r"Café &  & R\&D & 50\%"));
        assert!(source.contains(r"\shortstack[l]{{first} \\ {second}}"));
        super::super::tests::compile(&table)
    }

    #[test]
    fn ragged_ranges_are_padded_and_reported() -> Result<()> {
        for newline in ["\n", "\r\n", "\r"] {
            let (t, warning) = spreadsheet(&["\tb\t", "", "😀", "e\tf\tg"].join(newline))?;
            assert_eq!(t.cells[0], ["", "b", ""]);
            assert_eq!(t.cells[1], ["", "", ""]);
            assert_eq!(t.cells[2], ["😀", "", ""]);
            assert_eq!(t.cells[3], ["e", "f", "g"]);
            assert!(warning.unwrap().contains("2, 3"));
        }
        assert_eq!(spreadsheet("a\t")?.0.cells[0], ["a", ""]);
        assert_eq!(spreadsheet("a\n\n")?.0.cells.len(), 2);
        Ok(())
    }

    #[test]
    fn no_silent_truncation_on_invalid_or_sparse_ranges() {
        for bad in ["", "\"open", "a\t\"b\"tail"] {
            assert!(spreadsheet(bad).is_err());
        }
        assert!(spreadsheet(&format!("{}\n{}", "\t".repeat(300), "\n".repeat(300))).is_err());
    }
}
