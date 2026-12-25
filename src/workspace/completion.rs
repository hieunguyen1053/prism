//! Local TeX completion. The editor owns the popup, revision checks and undo.
use super::*;
use gpui_component::input::{CompletionProvider, Rope, RopeExt};
use lsp_types::{CompletionContext, CompletionItem, CompletionResponse, TextEdit};
use regex::Regex;
use std::{collections::BTreeMap, sync::LazyLock};

const COMMANDS: &str = r"\begin{environment} \end{environment} \documentclass[options]{class}
\usepackage[options]{packages} \input{file} \include{file} \includeonly{files}
\title{title} \author{name} \date{date} \maketitle \today \tableofcontents
\part{title} \chapter{title} \section{title} \subsection{title} \subsubsection{title}
\paragraph{title} \subparagraph{title} \label{key} \ref{key} \pageref{key}
\eqref{key} \autoref{key} \cref{keys} \cite{keys} \citep{keys} \citet{keys}
\textcite{keys} \parencite{keys} \nocite{keys} \bibliography{files}
\bibliographystyle{style} \addbibresource{file} \printbibliography
\item \emph{text} \textbf{text} \textit{text} \texttt{text} \textrm{text}
\textsc{text} \underline{text} \footnote{text} \url{url} \href{url}{text}
\textcolor{color}{text} \color{color} \includegraphics[options]{file}
\graphicspath{paths} \caption{text} \centering \linewidth \textwidth \textheight
\hline \toprule \midrule \bottomrule \multicolumn{columns}{format}{text}
\newcommand{command}[n]{body} \renewcommand{command}[n]{body} \providecommand{command}{body}
\newenvironment{name}{begin}{end} \newtheorem{name}{title} \def \DeclareMathOperator{name}{text}
\left \right \frac{numerator}{denominator} \dfrac{numerator}{denominator} \sqrt[root]{value}
\sum \prod \int \iint \lim \infty \partial \nabla \times \cdot \pm \leq \geq \neq
\approx \equiv \subset \subseteq \in \notin \cup \cap \to \rightarrow \Rightarrow
\forall \exists \ldots \cdots \dots \sin \cos \tan \exp \log \ln \min \max
\alpha \beta \gamma \delta \epsilon \varepsilon \zeta \eta \theta \iota \kappa
\lambda \mu \nu \xi \pi \rho \sigma \tau \upsilon \phi \varphi \chi \psi \omega
\Gamma \Delta \Theta \Lambda \Xi \Pi \Sigma \Upsilon \Phi \Psi \Omega
\text{text} \mathrm{text} \mathbf{text} \mathbb{text} \mathcal{text} \operatorname{name}
\overline{value} \hat{value} \vec{value} \boxed{value} \tag{number}
\newpage \clearpage \noindent \par \hspace{length} \vspace{length} \hfill \vfill";
const ENVIRONMENTS: &str = "document abstract titlepage itemize enumerate description
figure figure* table table* tabular tabular* tabularx longtable minipage center flushleft
flushright quote quotation theorem lemma definition proof example equation equation* align align*
aligned gather gather* multline multline* split cases matrix pmatrix bmatrix array
verbatim lstlisting tikzpicture frame columns thebibliography";
const PACKAGES: &str = "amsmath amssymb amsthm amsfonts babel biblatex bm booktabs
caption cleveref color enumitem fancyhdr float fontenc fontspec geometry graphicx hyperref
inputenc listings longtable mathtools microtype minted multicol multirow natbib polyglossia
siunitx subcaption tabularx tikz url xcolor xparse";

#[derive(Clone, Copy, Debug, PartialEq)]
enum KindOfName {
    Command,
    Environment,
    Package,
}

fn prefix(line: &str) -> Option<(KindOfName, &str)> {
    use KindOfName::*;
    let (head, tail) = line.rsplit_once('\\')?;
    if head.bytes().rev().take_while(|&b| b == b'\\').count() % 2 == 1 {
        return None;
    }
    if tail.bytes().all(|c| c.is_ascii_alphabetic() || c == b'@') {
        return Some((Command, &line[head.len()..]));
    }
    let (cmd, arg) = tail.split_once('{')?;
    let (kind, word) = match cmd.trim_end() {
        "begin" | "end" => (Environment, arg),
        c if matches!(c.split('[').next()?.trim(), "usepackage" | "RequirePackage") => {
            (Package, arg.rsplit(',').next()?.trim_start())
        }
        _ => return None,
    };
    word.bytes()
        .all(|c| c.is_ascii_alphanumeric() || b"@.*_-".contains(&c))
        .then_some((kind, word))
}

// The names are indexed once per disk revision. Open buffers shadow those
// entries, even when a declaration has been removed but not yet saved.
type Names = BTreeMap<String, String>;
type Index = BTreeMap<String, (Entry, Arc<Names>)>;
#[derive(Default)]
pub(super) struct Catalog {
    disk: Arc<Index>,
    refresh: Option<Task<()>>,
}

fn declarations(source: &str) -> Names {
    static DEFINITION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"\\((?:re)?newcommand|providecommand|DeclareRobustCommand|DeclareMathOperator|",
            r"(?:New|Renew|Provide|Declare)DocumentCommand|[egx]?def)\*?\s*",
            r"(?:\{\s*)?(\\[a-zA-Z@]+)\s*\}?\s*(?:\[(\d)\]|((?:#\d)+)|\{([^{}\n]{1,40})\})?"
        ))
        .unwrap()
    });
    let source = latex::code_only(source);
    DEFINITION
        .captures_iter(&source)
        .map(|caps| {
            let name = caps[2].to_owned();
            let count = caps
                .get(3)
                .and_then(|n| n.as_str().parse().ok())
                .or_else(|| caps.get(4).map(|s| s.len() / 2))
                .unwrap_or(0);
            let mut signature = name.clone();
            if let Some(spec) = caps.get(5).filter(|_| caps[1].ends_with("DocumentCommand")) {
                signature.push_str(&format!(" [{}]", spec.as_str()));
            } else {
                for i in 1..=count {
                    signature.push_str(&format!("{{#{i}}}"));
                }
            }
            (name, signature)
        })
        .collect()
}

impl Workspace {
    pub(super) fn index_commands(&mut self, cx: &mut Context<Self>) {
        let files = self
            .files
            .iter()
            .filter(|e| matches!(e.kind, Kind::Tex | Kind::Style) && e.size <= 4 * 1024 * 1024)
            .cloned()
            .collect::<Vec<_>>();
        let root = self.root.clone();
        let old = self.macros.disk.clone();
        self.macros.refresh = Some(cx.spawn(async move |view, cx| {
            let next = cx
                .background_spawn(async move {
                    files
                        .into_iter()
                        .filter_map(|entry| {
                            let names = if let Some((_, names)) =
                                old.get(&entry.rel).filter(|(e, _)| e == &entry)
                            {
                                names.clone()
                            } else {
                                Arc::new(declarations(&project::read(&root, &entry.rel).ok()?))
                            };
                            Some((entry.rel.clone(), (entry, names)))
                        })
                        .collect()
                })
                .await;
            let _ = view.update(cx, |s, _| s.macros.disk = Arc::new(next));
        }));
    }
}

pub(super) struct Provider(pub WeakEntity<Workspace>);
impl CompletionProvider for Provider {
    fn is_completion_trigger(&self, _: usize, text: &str, _: &mut App) -> bool {
        text.len() == 1
            && (text.as_bytes()[0].is_ascii_alphanumeric() || r"\{@.*_-,".contains(text))
    }

    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        _: CompletionContext,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<Result<CompletionResponse>> {
        let row = text.offset_to_point(offset).row;
        let line = text.slice(text.line_start_offset(row)..offset).to_string();
        let Some((kind, word)) = prefix(&line) else {
            return Task::ready(Ok(CompletionResponse::Array(vec![])));
        };
        let range = lsp_types::Range::new(
            text.offset_to_position(offset - word.len()),
            text.offset_to_position(offset),
        );
        let word = word.to_owned();
        let text = text.clone();
        let view = self.0.clone();
        cx.spawn(async move |cx| {
            let (disk, open) = view.read_with(cx, |s, cx| {
                let open = s
                    .tabs
                    .iter()
                    .filter(|t| !t.large && matches!(t.kind, Kind::Tex | Kind::Style))
                    .filter_map(|t| {
                        Some((t.rel.clone(), t.editor.as_ref()?.read(cx).text().clone()))
                    })
                    .collect::<BTreeMap<_, _>>();
                (s.macros.disk.clone(), open)
            })?;
            cx.background_spawn(async move {
                let before = text.slice(..offset).to_string();
                if latex::code_only(&before).ends_with(' ') {
                    return Ok(CompletionResponse::Array(vec![]));
                }
                Ok(CompletionResponse::Array(items(
                    kind, &word, range, &disk, &open,
                )))
            })
            .await
        })
    }
}

fn items(
    kind: KindOfName,
    word: &str,
    range: lsp_types::Range,
    disk: &Index,
    open: &BTreeMap<String, Rope>,
) -> Vec<CompletionItem> {
    use KindOfName::*;
    let mut names = Names::new();
    let catalog = match kind {
        Command => COMMANDS,
        Environment => ENVIRONMENTS,
        Package => PACKAGES,
    };
    for signature in catalog.split_ascii_whitespace() {
        let name = signature.split(['[', '{']).next().unwrap();
        let detail = match kind {
            Command => signature.to_owned(),
            Environment => format!(r"\begin{{{name}}} … \end{{{name}}}"),
            Package => format!(r"\usepackage{{{name}}}"),
        };
        names.insert(name.to_owned(), detail);
    }
    for (path, (_, macros)) in disk {
        if kind == Package && Path::new(path).extension().is_some_and(|e| e == "sty") {
            let name = path.trim_end_matches(".sty");
            names.insert(name.into(), format!(r"\usepackage{{{name}}}"));
        }
        if kind == Command && !open.contains_key(path) {
            for (name, signature) in macros.iter() {
                names.insert(name.clone(), format!("{signature} · {path}"));
            }
        }
    }
    if kind == Command {
        for (path, text) in open {
            for (name, signature) in declarations(&text.to_string()) {
                names.insert(name, format!("{signature} · {path}"));
            }
        }
    }
    let mut matches = names
        .into_iter()
        .filter(|(n, _)| n.starts_with(word))
        .collect::<Vec<_>>();
    matches.sort_by_key(|(n, _)| n.len());
    matches
        .into_iter()
        .map(|(label, detail)| CompletionItem {
            text_edit: Some(TextEdit::new(range, label.clone()).into()),
            detail: (detail != label).then_some(detail),
            label,
            ..Default::default()
        })
        .collect()
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(super) async fn exercise_completions(
        d: &mut crate::exercise::Driver<'_, Self>,
        original: &str,
    ) -> Result<()> {
        let sample = "Việt 📄 : {tail}\n";
        let at = sample.find('{').unwrap();
        d.change(|s, w, cx| s.replace(0..original.len(), sample.into(), Some(at..at), w, cx))?;
        let menu = |s: &Workspace, cx: &App| {
            s.active_editor()
                .unwrap()
                .read(cx)
                .completion_menu_state()
                .open
        };
        d.type_text(r"\sect").await?;
        d.until("TeX completions", menu).await?;
        d.shot("latex-autocomplete")?;
        d.key("escape").await?;
        ensure!(
            d.read(|s, cx| !menu(s, cx)
                && s.active_tab().unwrap().syntax.text == "Việt 📄 : \\sect{tail}\n")?,
            "Escape must only dismiss"
        );
        d.type_text("i").await?;
        d.until("refined TeX completions", menu).await?;
        d.key("enter").await?;
        d.until("accept prefix", |s, _| {
            s.active_tab().unwrap().syntax.text == "Việt 📄 : \\section{tail}\n"
        })
        .await?;
        d.key("cmd-z").await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().syntax.text == "Việt 📄 : \\secti{tail}\n")?,
            "Undo accepted suggestion"
        );
        d.change(|s, w, cx| {
            s.replace(
                0..s.active_tab().unwrap().syntax.text.len(),
                original.into(),
                Some(0..0),
                w,
                cx,
            )
        })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Arc, BTreeMap, Entry, Index, Kind, KindOfName, Rope, declarations, items, latex, prefix,
    };
    use KindOfName::*;

    #[test]
    fn completion_context_limits_the_replacement() {
        assert_eq!(prefix(r"Việt 📚 \sec"), Some((Command, r"\sec")));
        assert_eq!(prefix(r"\begin{equ"), Some((Environment, "equ")));
        assert_eq!(prefix(r"\end{align*"), Some((Environment, "align*")));
        assert_eq!(
            prefix(r"\usepackage[utf8]{amsmath, grap"),
            Some((Package, "grap"))
        );
        assert_eq!(prefix(r"\\sec"), None);
        assert_eq!(prefix(r"\textbf{ordinary text"), None);
        assert_eq!(prefix(r"\begin{proof}text"), None);
    }

    #[test]
    fn respects_escaped_percent_inline_verb_and_unfinished_blocks() {
        let text = "\\% \\alpha % Việt \\section\n\\verb|\\abc| \\beta\n\\begin{verbatim}\n\\gamma";
        let code = latex::code_only(text);
        assert_eq!(code.len(), text.len());
        assert!(code.contains(r"\alpha") && code.contains(r"\beta"));
        for hidden in ["Việt", r"\section", r"\abc", r"\gamma"] {
            assert!(!code.contains(hidden));
        }
        assert!(
            latex::code_only(&format!("{text}\n\\end{{verbatim}}\n\\delta")).ends_with(r"\delta")
        );
    }

    #[test]
    fn included_and_unsaved_declarations_shadow_disk_without_hiding_builtins() {
        let path = "sections/intro.tex".to_string();
        let names = declarations(
            r"\newcommand{\sectionMark}[2]{#1#2}
\def\sectOther#1{#1}
% \newcommand{\sectHidden}{}
\begin{verbatim}\def\sectExample{}\end{verbatim}",
        );
        assert_eq!(names.len(), 2);
        assert_eq!(names[r"\sectionMark"], r"\sectionMark{#1}{#2}");
        assert_eq!(names[r"\sectOther"], r"\sectOther{#1}");
        let disk = Index::from([(
            path.clone(),
            (
                Entry {
                    rel: path.clone(),
                    size: 1,
                    modified: None,
                    kind: Kind::Tex,
                },
                Arc::new(names),
            ),
        )]);
        let query = |open| {
            items(Command, r"\sect", Default::default(), &disk, &open)
                .into_iter()
                .map(|item| item.label)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            query(Default::default()),
            [r"\section", r"\sectOther", r"\sectionMark"]
        );
        assert_eq!(
            query(BTreeMap::from([(
                path,
                Rope::from(r"\newcommand{\sectDraft}{hello}")
            )])),
            [r"\section", r"\sectDraft"]
        );
    }
}
