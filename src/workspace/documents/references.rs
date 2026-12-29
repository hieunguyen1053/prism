use super::*;
use crate::references::Project;
use gpui_component::input::{CompletionProvider, Rope, RopeExt};
use lsp_types::{CompletionContext, CompletionItem, CompletionResponse, TextEdit};
use std::rc::Rc;

impl Workspace {
    pub(in crate::workspace) fn reference_project(&self) -> Project {
        Project {
            root: self.root.clone(),
            selected: self.compiler_options.main.clone(),
            active: self.active_tab().map(|t| t.rel.clone()).unwrap_or_default(),
            files: self.files.clone(),
            buffers: self
                .tabs
                .iter()
                .filter(|t| matches!(t.kind, Kind::Tex | Kind::Style) && !t.large)
                .map(|t| (t.rel.clone(), t.syntax.text.clone()))
                .collect(),
        }
    }

    pub(super) fn label_completions(&self, editor: &Entity<EditorState>, cx: &mut Context<Self>) {
        let workspace = cx.weak_entity();
        editor.update(cx, |s, _| {
            s.lsp_mut().completion_menu.max_width = px(448.);
            let provider = &mut s.lsp_mut().completion_provider;
            *provider = Some(Rc::new(Labels {
                workspace,
                fallback: provider.take(),
            }));
        })
    }
}

struct Labels {
    workspace: WeakEntity<Workspace>,
    fallback: Option<Rc<dyn CompletionProvider>>,
}

fn key_char(c: char) -> bool {
    c.is_alphanumeric() || ":_.-/+".contains(c)
}

fn prefix(line: &str) -> Option<&str> {
    let (left, tail) = line.rsplit_once('\\')?;
    if left.bytes().rev().take_while(|b| *b == b'\\').count() % 2 != 0 {
        return None;
    }
    let (command, rest) = tail.split_once('{')?;
    if !matches!(
        command.trim_end().trim_end_matches('*'),
        "ref" | "eqref" | "autoref" | "pageref" | "cref" | "Cref"
    ) {
        return None;
    }
    let word = rest.rsplit(',').next()?.trim_start();
    word.chars().all(key_char).then_some(word)
}

impl CompletionProvider for Labels {
    fn is_completion_trigger(&self, offset: usize, text: &str, cx: &mut App) -> bool {
        (text.chars().count() == 1 && text.chars().all(|c| key_char(c) || matches!(c, '{' | ',')))
            || self
                .fallback
                .as_ref()
                .is_some_and(|provider| provider.is_completion_trigger(offset, text, cx))
    }

    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        context: CompletionContext,
        w: &mut Window,
        cx: &mut App,
    ) -> Task<Result<CompletionResponse>> {
        let line_start = text.line_start_offset(text.offset_to_point(offset).row);
        let line = text.slice(line_start..offset).to_string();
        let Some(word) = prefix(&line) else {
            if let Some(provider) = &self.fallback {
                return provider.completions(text, offset, context, w, cx);
            }
            return Task::ready(Ok(CompletionResponse::Array(vec![])));
        };
        let start = offset - word.len();
        let end = offset
            + text
                .chars_at(offset)
                .take_while(|c| key_char(*c))
                .map(char::len_utf8)
                .sum::<usize>();
        let range =
            lsp_types::Range::new(text.offset_to_position(start), text.offset_to_position(end));
        let word = word.to_lowercase();
        let view = self.workspace.clone();
        let text = text.clone();
        cx.spawn(async move |cx| {
            // Snapshot after the edit notification. GPUI drops results if the caret,
            // document revision or input focus changes before the response arrives.
            cx.background_executor()
                .timer(Duration::from_millis(55))
                .await;
            let mut project = view.read_with(cx, |s, _| s.reference_project())?;
            cx.background_spawn(async move {
                let source = text.to_string();
                let code = latex::code_only(&source[..offset]);
                if prefix(&code[line_start..]).is_none() {
                    return Ok(CompletionResponse::Array(vec![]));
                }
                project.buffers.insert(project.active.clone(), source);
                let items = project
                    .graph()
                    .labels
                    .into_iter()
                    .filter(|item| item.key.to_lowercase().starts_with(&word))
                    .take(200)
                    .map(|item| CompletionItem {
                        detail: Some(format!("{} · {}:{}", item.kind, item.path, item.line)),
                        documentation: (!item.context.is_empty() || item.path.len() > 26).then(
                            || {
                                // GPUI renders documentation as Markdown. Keep all project text literal.
                                let mut literal = String::new();
                                for c in item.detail().chars() {
                                    if c.is_ascii_punctuation() {
                                        literal.push('\\')
                                    }
                                    literal.push(c)
                                }
                                lsp_types::Documentation::String(literal)
                            },
                        ),
                        text_edit: Some(TextEdit::new(range, item.key.clone()).into()),
                        label: item.key,
                        ..Default::default()
                    })
                    .collect();
                Ok(CompletionResponse::Array(items))
            })
            .await
        })
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(in crate::workspace) async fn exercise_labels(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        let root = crate::exercise::sandbox()?.join("projects/sample");
        let chapter = root.join("chapter.tex");
        fs::write(
            &chapter,
            r"\section{History}\begin{figure}\caption{An engine}\label{fig:one}\end{figure}",
        )?;
        let source = "\\documentclass{article}\n\\input{chapter}\nĐồ thị 📄 \\autoref{old} after";
        let at = source.find("old").unwrap();
        let (original, realtime) = d.change(|s, w, cx| {
            let original = s.active_tab().unwrap().syntax.text.clone();
            let realtime = std::mem::replace(&mut s.settings.realtime, false);
            s.load_files(cx);
            s.replace(0..original.len(), source.into(), Some(at..at), w, cx);
            (original, realtime)
        })?;
        d.type_text("fig").await?;
        d.until("Label from chapter", |s, cx| {
            s.active_editor()
                .unwrap()
                .read(cx)
                .completion_menu_state()
                .items
                .iter()
                .any(|item| {
                    item.label == "fig:one"
                        && item
                            .detail
                            .as_deref()
                            .is_some_and(|d| d.contains("chapter.tex")) && matches!(&item.documentation, Some(lsp_types::Documentation::String(desc)) if desc.contains("An engine"))
                })
        })
        .await?;
        d.shot("smart-references")?;
        d.key("enter").await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().syntax.text == source.replace("old", "fig:one"))?,
            "Keep command and suffix"
        );
        d.key("cmd-z").await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().syntax.text == source.replace("old", "figold"))?
        );
        fs::remove_file(chapter)?;
        d.change(|s, w, cx| {
            s.load_files(cx);
            s.replace(
                0..s.active_tab().unwrap().syntax.text.len(),
                original,
                Some(0..0),
                w,
                cx,
            );
            s.settings.realtime = realtime;
        })?;
        d.frame().await?;
        eprintln!("✓ cross-chapter label completion and undo");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::prefix;
    #[test]
    fn recognize_reference_commands_only() {
        for input in [
            r"\ref{a",
            r"Đọc \eqref*{a",
            r"\autoref {a",
            r"\cref{other, a",
        ] {
            assert_eq!(prefix(input), Some("a"))
        }
        for input in [
            r"\\ref{a",
            r"\ref{a} text",
            r"\label{a",
            r"\foo{",
            r"\ref{a b",
        ] {
            assert_eq!(prefix(input), None)
        }
    }
}
