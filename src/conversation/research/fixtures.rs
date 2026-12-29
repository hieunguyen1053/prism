//! Controlled synthetic studies for the reader, local provider and native UI.
use anyhow::Result;
use std::{fs, path::Path};

pub fn papers(root: &Path) -> Result<()> {
    let test = tempfile::tempdir()?;
    let (log, _rx) = async_channel::unbounded();
    let papers = [
        (
            "alfa",
            r"\section{Study design}
A randomized trial tested feedback for recall in 120 students. This study used one campus. The one week follow up measured the difference in recall against a control group.
\section{Results}
Recall rose by 12 points. Results may not generalize beyond the campus.",
        ),
        (
            "beta",
            r"\section{Background}
This paper studies feedback for recall in three schools. The sample came from volunteers. The study used an observational design and a delayed test of unaided recall. The next page reports the estimates.
\newpage
\section{Results}
Recall did not change. The observational cohort included 80 students who were tested after six months. Self selection limits causal interpretation. We cannot rule out confounding.",
        ),
    ];
    for (key, text) in papers {
        let source = format!(r"\documentclass{{article}}\begin{{document}}{text}\end{{document}}");
        fs::write(test.path().join("study.tex"), source)?;
        let pdf = crate::compiler::compile(
            test.path(),
            "study.tex",
            &false.into(),
            &log,
            Default::default(),
        )?;
        fs::write(root.join(format!("{key}.pdf")), pdf.data)?;
    }
    fs::write(
        root.join("study-refs.bib"),
        r"@article{trial, title={Trial of recall}, file={alfa.pdf}, year={2022}}
@article{beta, title={Long term recall}, year={2023}}
@article{unrelated, title={Private title}}",
    )?;
    fs::write(root.join("damaged.pdf"), b"%PDF-1.4\ntruncated")?;
    Ok(())
}
