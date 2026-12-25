use super::Syntax;
use gpui_component::input::FoldRange;

// GPUI leaves the first and last row of each range visible. A section's
// closing boundary is the start of the next section, not its final body line.
impl Syntax {
    pub fn folds(&self) -> Vec<FoldRange> {
        let Some(tree) = &self.tree else {
            return Vec::new();
        };
        let mut ranges = Vec::new();
        let mut cursor = tree.walk();
        let last = tree.root_node().end_position().row;
        loop {
            let node = cursor.node();
            let start = node.start_position().row;
            let mut add = |a: usize, b: usize| {
                if b > a + 1 {
                    ranges.push(FoldRange::new(a, b));
                }
            };
            match node.kind() {
                "part" | "chapter" | "section" | "subsection" | "subsubsection" | "paragraph"
                | "subparagraph" => {
                    let end = node.end_position();
                    add(start, (end.row + usize::from(end.column > 0)).min(last));
                }
                "displayed_equation" => add(start, node.end_position().row),
                kind if kind.ends_with("_environment") => {
                    if let (Some(begin), Some(end)) = (
                        node.child_by_field_name("begin"),
                        node.child_by_field_name("end"),
                    ) {
                        let name = |n: tree_sitter::Node<'_>| {
                            n.child_by_field_name("name")
                                .and_then(|field| self.text.get(field.byte_range()))
                        };
                        if name(begin) == Some("{document}") {
                            add(0, start);
                        } else if !end.is_missing() && name(begin) == name(end) {
                            add(start, end.start_position().row);
                        }
                    }
                }
                _ => {}
            }
            if cursor.goto_first_child() {
                continue;
            }
            while !cursor.goto_next_sibling() {
                if !cursor.goto_parent() {
                    ranges.sort_by_key(|r| (r.start_line, std::cmp::Reverse(r.end_line)));
                    ranges.dedup_by_key(|r| r.start_line);
                    return ranges;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Kind;

    #[test]
    fn preamble_sections_and_nested_environments_use_buffer_rows() {
        let text = r"\documentclass{book}
\usepackage{amsmath}
% \section{Fake}
\begin{document}
\section{Intro}
\begin{itemize}
\item One
\begin{equation}
x=y
\end{equation}
\end{itemize}
\section{Next}
Hi
\end{document}";
        let mut syntax = Syntax::new(Kind::Tex, text.into());
        let ranges = syntax.folds();
        for (a, b) in [(0, 3), (4, 11), (5, 10), (7, 9)] {
            assert!(ranges.contains(&FoldRange::new(a, b)), "{ranges:?}");
        }
        assert!(
            ranges
                .iter()
                .all(|r| r.start_line != 2 && r.start_line != 3)
        );
        syntax.update(text.replace("One", "Một\nHai"));
        assert!(syntax.folds().contains(&FoldRange::new(8, 10)));
        assert!(!syntax.folds().contains(&FoldRange::new(7, 9)));
    }
}
