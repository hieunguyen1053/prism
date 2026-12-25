//! One approved preamble edit against an explicit manuscript snapshot.
use super::{Attachment, Message};
use anyhow::{Context, Result, ensure};
use regex::Regex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::LazyLock;

pub fn manuscript(rel: String, source: String) -> Result<Attachment> {
    ensure!(
        source.len() <= 4 * 1024 * 1024,
        "Choose a LaTeX manuscript up to 4 MB."
    );
    protected(&source)?;
    let digest = Sha256::digest(&source).into();
    let text = if source.len() > super::super::TEXT_LIMIT {
        format!("Long manuscript. Use Read on {rel} to inspect its preamble.")
    } else {
        source
    };
    Ok(Attachment {
        label: format!("Manuscript · {rel}"),
        evidence: true,
        text,
        project_file: Some(rel),
        journal: Some(digest),
        ..Default::default()
    })
}

pub fn target(pins: &[Attachment]) -> Result<&Attachment> {
    pins.iter()
        .find(|p| p.journal.is_some())
        .context("Select Journal Formatting again to attach the manuscript.")
}

fn guidelines<'a>(
    pins: &'a [Attachment],
    manuscript: &'a Attachment,
) -> impl Iterator<Item = &'a Attachment> {
    pins.iter().filter(move |p| {
        p.source()
            && !p.evidence
            && !p.unavailable
            && p.project_file != manuscript.project_file
            && (!p.text.trim().is_empty() || p.image.is_some() || !p.inline.is_empty())
            && (p.text != manuscript.text || p.text.is_empty())
    })
}

pub fn validate(pins: &[Attachment]) -> Result<()> {
    let file = target(pins)?;
    ensure!(
        guidelines(pins, file).next().is_some(),
        "Which journal template should I use? Attach the template or its guidelines with Add guidelines or @."
    );
    Ok(())
}

pub(super) fn scope(message: &Message) -> Result<Value> {
    validate(&message.context)?;
    let file = target(&message.context)?;
    let guidelines = guidelines(&message.context, file)
        .map(|p| json!({"attachment":p.label, "file_path":p.file_path()}))
        .collect::<Vec<_>>();
    Ok(json!({"manuscript":file.project_file,"guidelines":guidelines}))
}

pub fn current(pin: &Attachment, source: &str) -> Result<()> {
    ensure!(
        pin.journal == Some(Sha256::digest(source).into()),
        "The manuscript has changed. Select Journal Formatting again to review the latest version."
    );
    Ok(())
}

pub fn check(pins: &[Attachment], path: &str, before: &str, after: &str) -> Result<()> {
    validate(pins)?;
    let pin = target(pins)?;
    ensure!(
        pin.project_file.as_deref() == Some(path),
        "Only the attached manuscript can be formatted."
    );
    current(pin, before)?;
    ensure!(
        protected(before)? == protected(after)?,
        "Only standalone class, package and page layout declarations can change. Preserve manuscript content and report other requirements for manual review."
    );
    Ok(())
}

/// Compare the body byte for byte, and retain unknown preamble lines including
/// comments, custom commands, front matter and their original line endings.
/// Arguments deliberately exclude nested TeX, control sequences and paths.
fn protected(source: &str) -> Result<(Vec<&str>, &str)> {
    static BEGIN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\begin\s*\{document\}").unwrap());
    static CLASS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\\documentclass\s*(?:\[[\w., =:+-]+\]\s*)?\{[\w.-]+\}$").unwrap()
    });
    static LAYOUT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"^\\(?:usepackage\s*(?:\[[\w., =:+-]+\]\s*)?\{[\w., -]+\}|(?:geometry|pagestyle|pagenumbering|linespread)\s*\{[\w., =:+-]+\}|setlength\s*\{\\(?:textwidth|textheight|columnsep|parindent|parskip|headheight|headsep|footskip)\}\s*\{[0-9.]+(?:pt|cm|mm|in|em|ex)\})$").unwrap()
    });
    let start = BEGIN
        .find(&crate::latex::code_only(source))
        .context("Open the main LaTeX manuscript with a document environment.")?
        .start();
    let (preamble, body) = source.split_at(start);
    let mut content = vec![];
    let mut classes = 0;
    for line in preamble.split_inclusive('\n') {
        let s = line.trim();
        if CLASS.is_match(s) {
            classes += 1;
        } else if !s.is_empty() && !LAYOUT.is_match(s) {
            content.push(line);
        }
    }
    ensure!(
        classes == 1,
        "Use one standalone document class declaration in the main LaTeX file."
    );
    Ok((content, body))
}

#[cfg(any(test, feature = "visual-tests"))]
pub const SAMPLE: &str = r"\documentclass{article}
\title{Recall in a pilot study}
\author{Author A}
\begin{document}
\maketitle
See \cite{trial} and Figure~\ref{fig:one}.
\begin{figure}\centering\rule{2cm}{1cm}\caption{Recall}\label{fig:one}\end{figure}
\begin{equation}x^2 + y^2 = 5\label{eq:pilot}\end{equation}
\begin{thebibliography}{1}\bibitem{trial}A. Author, Pilot Study, 2020.\end{thebibliography}
\end{document}
";
#[cfg(any(test, feature = "visual-tests"))]
pub const GUIDE: &str = "Pilot Journal. Use the article class with 11pt and two columns.";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::{PermissionMode, research::Builtin};

    #[test]
    fn request_the_template_and_protect_scientific_content() -> Result<()> {
        let skill = Builtin::Journal;
        assert_eq!(
            skill.permission(PermissionMode::ReadOnly),
            PermissionMode::ReadOnly
        );
        assert_eq!(
            skill.permission(PermissionMode::FullAccess),
            PermissionMode::AskForApproval
        );
        let mut pins = vec![skill.pin(), manuscript("pilot.tex".into(), SAMPLE.into())?];
        pins.push(Attachment::unreadable("failed.pdf".into()));
        pins.push(Attachment::text("pilot.tex".into(), SAMPLE.into()));
        assert!(
            validate(&pins)
                .unwrap_err()
                .to_string()
                .contains("Which journal")
        );
        pins.push(Attachment::text("guide.md".into(), GUIDE.into()));
        let after = SAMPLE.replace("{article}", "[11pt,twocolumn]{article}");
        assert_eq!(
            after,
            include_str!("../../../tests/tex-resources/journal.tex")
        );
        check(&pins, "pilot.tex", SAMPLE, &after)?;
        assert!(check(&pins, "other.tex", SAMPLE, &after).is_err());
        assert!(check(&pins, "pilot.tex", &after, SAMPLE).is_err());
        for text in [
            "pilot study",
            "Author A",
            "trial",
            "fig:one",
            "2cm",
            "x^2",
            "= 5",
        ] {
            let changed = after.replace(text, "changed");
            assert!(check(&pins, "pilot.tex", SAMPLE, &changed).is_err());
        }
        for command in [
            r"\input{extra}",
            r"\newcommand{\foo}{Oops}",
            r"\usepackage[\input{extra}]{layout}",
        ] {
            let changed = after.replace(r"\title", &format!("{command}\n\\title"));
            assert!(check(&pins, "pilot.tex", SAMPLE, &changed).is_err());
        }
        Ok(())
    }
}
