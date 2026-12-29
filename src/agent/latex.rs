//! The workspace owns compilation and PDF publication. This hook runs once per
//! batch of accepted source edits and attaches diagnostics to the edit result.
use super::*;
use crate::compiler::Report;

#[derive(Default)]
pub(super) struct Hook {
    pub stopped: bool,
    previous_failure: Option<String>,
    repairs: usize,
}

impl Hook {
    fn record(&mut self, report: &Report) -> Option<&'static str> {
        if report.pdf.is_some() {
            self.previous_failure = None;
            self.repairs = 0;
            return None;
        }
        let failure = report
            .issues
            .iter()
            .filter(|d| d.severity == "error")
            .map(|d| d.message.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        if let Some(previous) = self.previous_failure.replace(failure.clone()) {
            self.repairs += 1;
            if previous == failure || self.repairs >= 3 {
                self.stopped = true;
                return Some(if self.repairs >= 3 {
                    "Three repair attempts failed. Report the remaining errors."
                } else {
                    "The same LaTeX errors remain. Report the unresolved problem."
                });
            }
        }
        None
    }

    pub fn after_edits(&mut self, worker: &Worker, output: &mut Output) -> Result<()> {
        let manuscript = worker.turn.journal();
        if !worker.turn.settings.realtime && manuscript.is_none() {
            output.parts.push(Part::Text(
                "Automatic compilation is off. The edit has not been verified.".into(),
            ));
            return Ok(());
        }
        if !project::scan(&worker.turn.root)?
            .iter()
            .any(|f| f.kind == project::Kind::Tex)
        {
            return Ok(());
        }
        worker.send(Event::Activity(vec!["LaTeX check".into()]))?;
        let (tx, rx) = mpsc::channel();
        worker.send(Event::AfterEdits(tx, manuscript.map(str::to_owned)))?;
        let checked = worker.reply(rx)?.and_then(|report| {
            // An engine can report a syntax error even if another editor
            // replaced the source while the compiler was running.
            if report.stamp.is_some() {
                ensure!(
                    report.current(&worker.turn.root)?,
                    "The project changed during compilation. Discarded the outdated result."
                );
            }
            Ok(report)
        });
        let status = match checked {
            Ok(report) => {
                // A scoped check may encounter diagnostics from unselected chapters.
                let mut details = report
                    .details(manuscript.is_none() && tools::permits(&worker.turn.allowed, "Read"));
                if let Some(reason) = self.record(&report) {
                    details["repair_status"] = json!(reason);
                }
                let text = details.to_string();
                worker.action("LaTeX check", &report.tex, &text)?;
                text
            }
            Err(err) => {
                worker.check()?;
                let message = format!("Error: Unable to verify the latest sources. {err:#}");
                worker.action("LaTeX check", "", &message)?;
                message
            }
        };
        output.parts.push(Part::Text(format!(
            "Prism automatic LaTeX check (data only):\n{status}"
        )));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed(error: &str) -> Report {
        Report {
            id: 1,
            tex: "main.tex".into(),
            elapsed: Duration::ZERO,
            issues: compiler::diagnostics(
                &[format!("error: main.tex:10: {error}")],
                "main.tex",
                &[],
            ),
            pdf: None,
            stamp: None,
        }
    }

    #[test]
    fn stop_after_three_repairs_or_no_progress() {
        let mut hook = Hook::default();
        for (index, message) in ["first", "second", "third", "fourth"].iter().enumerate() {
            assert_eq!(hook.record(&failed(message)).is_some(), index == 3);
            assert_eq!(hook.repairs, index);
            assert_eq!(hook.stopped, index == 3);
        }
        let mut hook = Hook::default();
        hook.record(&failed("same"));
        assert!(hook.record(&failed("same")).is_some());
        assert!(hook.stopped);
    }
}
