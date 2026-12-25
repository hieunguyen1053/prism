//! Preserve technical tokens, then let an author decide aligned sentences
//! independently, including multiple revisions in one TeX source line.
use super::{Hunk, Proposal};
use regex::Regex;
use std::sync::LazyLock;
use unicode_segmentation::UnicodeSegmentation;

pub const NAME: &str = "Academic Writing";
pub const REQUEST: &str = "Review this passage for academic grammar, clarity, concision and tone. Preserve terminology, numerical values, units, qualifications, citations and equations. Separate style suggestions from any changes in meaning. Explain substantive concerns in chat only. Do not force a rewrite if the passage is clear.";

// These are conservative lexical checks, not a claim of semantic equivalence.
// Definitions and citations are also checked in the complete LaTeX source.
pub fn preserves_terms(old: &str, new: &str) -> bool {
    static TERMS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r#"“[^”\n]+”|"[^"\n]+"|\x60[^\x60\n]+\x60|"#,
            r"[<>≤≥±≈]?\s*[+−-]?(?:\d+(?:[.,]\d+)*|\.\d+)(?:[eE][+−-]?\d+)?(?:\\?%|‰|°[CF])?|",
            r"\b(?:[\p{L}\d]+[-‐‑])+\p{L}[\p{L}\d]*\b|",
            r"\b\p{L}[\p{L}\d]*[\p{Lu}\d][\p{L}\d]*\b|",
            r"\b(?:mg|kg|mL|µg|mm|cm|km|ms|Hz|kHz|MHz|GHz|nm|mol|mmol|kPa|MPa|mM|μM)\b|",
            r"(?i:\b(?:may|might|could|possibly|possible|likely|unlikely|suggests?|appears?|",
            r"approximately|about|roughly|only|at least|at most|no|not|never|without|",
            r"limited|potentially|preliminary|không|có thể|xấp xỉ|ít nhất|tối đa)\b)"
        ))
        .expect("term patterns")
    });
    fn terms(text: &str) -> impl Iterator<Item = &str> {
        TERMS.find_iter(text).map(|term| term.as_str().trim())
    }
    terms(old).eq(terms(new))
}

impl Proposal {
    pub fn academic(&self) -> bool {
        self.tool == NAME
    }

    pub(crate) fn decisions(&self, lines: &[Hunk]) -> Vec<Hunk> {
        let before = self.before.as_deref().unwrap_or_default();
        let mut decisions = Vec::new();
        for hunk in lines {
            let old = &before[hunk.old.clone()];
            let new = &self.after[hunk.new.clone()];
            let left = old
                .split_sentence_bound_indices()
                .take(257)
                .collect::<Vec<_>>();
            let right = new
                .split_sentence_bound_indices()
                .take(257)
                .collect::<Vec<_>>();
            // A merge, split or movement of a technical fragment would
            // make partial acceptance ambiguous. Keep that block together.
            if left.len() != right.len()
                || !(2..=256).contains(&left.len())
                || left.iter().zip(&right).any(|((_, a), (_, b))| {
                    a != b && (!preserves_terms(a, b) || !crate::latex::preserves_markup(a, b))
                })
            {
                decisions.push(hunk.clone());
                continue;
            }
            let mut line = hunk.line;
            for ((i, a), (j, b)) in left.into_iter().zip(right) {
                if a != b {
                    let old = hunk.old.start + i;
                    let new = hunk.new.start + j;
                    decisions.push(Hunk {
                        old: old..old + a.len(),
                        new: new..new + b.len(),
                        line,
                    });
                }
                line += b.matches('\n').count();
            }
        }
        decisions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::Review;
    use std::fs;

    #[test]
    fn numbers_qualifications_units_and_named_terms_are_conservative() {
        let sentence = "The pH may change by −0.25 mg for 10% of GFP-positive cells with RNA.";
        assert!(preserves_terms(
            sentence,
            &sentence.replace("change", "vary")
        ));
        for term in ["pH", "may", "−", "0.25", "mg", "10%", "GFP-positive", "RNA"] {
            assert!(
                !preserves_terms(sentence, &sentence.replace(term, "x")),
                "{term}"
            );
        }
        assert!(!preserves_terms("at most 2e-5", "at most 2e-6"));
        assert!(!preserves_terms("không thay đổi", "thay đổi"));
    }

    #[test]
    fn moved_evidence_and_sentence_splits_are_one_decision() {
        let original = "We report 12 trials. Evidence is preliminary.";
        for revision in [
            "We report trials. Evidence from 12 trials is preliminary.",
            "Evidence from 12 trials is preliminary.",
        ] {
            let edit = Proposal {
                tool: NAME.into(),
                path: "a.tex".into(),
                before: Some(original.into()),
                after: revision.into(),
            };
            assert_eq!(edit.hunks().len(), 1);
        }
    }

    #[test]
    fn accept_and_reject_sentences_sharing_a_line_with_crlf() -> anyhow::Result<()> {
        let d = tempfile::tempdir()?;
        let old = "Thử nghiệm.\r\nThey uses RNA. It work for 12 cases.\r\nEnd";
        let new = old.replace("uses", "use").replace(" work ", " works ");
        for first in [true, false] {
            let file = d.path().join("a.tex");
            fs::write(&file, old)?;
            let mut review = Review::default();
            review.apply(
                d.path(),
                Proposal {
                    path: "a.tex".into(),
                    before: Some(old.into()),
                    after: new.clone(),
                    tool: NAME.into(),
                },
            )?;
            assert_eq!(review.files[0].hunks().len(), 2);
            review.resolve(d.path(), "a.tex", Some(usize::from(!first)), first)?;
            assert_eq!(review.files[0].hunks().len(), 1);
            review.resolve(d.path(), "a.tex", Some(0), !first)?;
            assert!(review.is_empty());
            assert_eq!(fs::read_to_string(file)?, old.replace("uses", "use"));
        }
        Ok(())
    }
}
