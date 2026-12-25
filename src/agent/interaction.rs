//! Conversation tools have no file or shell privileges. A reply only
//! completes the pending question, independently of permission requests.
use super::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum StepStatus {
    Pending,
    InProgress,
    Completed,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct PlanStep {
    pub step: String,
    pub status: StepStatus,
}

impl UpdatePlan {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            (1..=32).contains(&self.plan.len()),
            "Provide 1–32 plan steps."
        );
        ensure!(
            self.plan.iter().all(|p| !p.step.trim().is_empty()),
            "Every step needs a description."
        );
        ensure!(
            self.plan
                .iter()
                .filter(|s| s.status == StepStatus::InProgress)
                .count()
                <= 1,
            "Only one step can be in progress."
        );
        ensure!(
            serde_json::to_string(self)?.len() <= 12_000,
            "Use shorter plan descriptions."
        );
        Ok(())
    }

    pub fn active(&self) -> Option<usize> {
        self.plan
            .iter()
            .position(|s| s.status == StepStatus::InProgress)
            .or_else(|| {
                self.plan
                    .iter()
                    .position(|s| s.status == StepStatus::Pending)
            })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct InputOption {
    pub label: String,
    #[serde(default)]
    pub description: String,
}

impl InputOption {
    pub fn title(&self) -> (&str, bool) {
        let label = self.label.trim();
        match label.strip_suffix("(Recommended)") {
            Some(text) => (text.trim_end(), true),
            None => (label, false),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct InputQuestion {
    pub id: String,
    pub header: String,
    pub question: String,
    pub options: Option<Vec<InputOption>>,
}

impl InputQuestion {
    pub fn choices(&self) -> &[InputOption] {
        self.options.as_deref().unwrap_or_default()
    }
}

pub(crate) struct InputRequest {
    pub questions: Vec<InputQuestion>,
    pub reply: mpsc::Sender<Vec<Option<String>>>,
}

impl Worker {
    fn request_input(&self, questions: &[InputQuestion]) -> Result<Vec<Option<String>>> {
        ensure!(
            (1..=3).contains(&questions.len()),
            "Ask 1–3 related questions at a time."
        );
        let mut ids = HashSet::new();
        for q in questions {
            ensure!(
                !q.id.trim().is_empty() && ids.insert(q.id.trim()),
                "Provide distinct question ids."
            );
            ensure!(
                !q.question.trim().is_empty() && q.choices().len() <= 8,
                "Ask a question with at most 8 choices."
            );
            ensure!(
                q.choices().iter().all(|o| !o.title().0.is_empty()),
                "Provide a label for each choice."
            );
        }
        let (reply, rx) = mpsc::channel();
        self.send(Event::Input(InputRequest {
            questions: questions.to_vec(),
            reply,
        }))?;
        let answers = self.reply(rx)?;
        ensure!(
            answers.len() == questions.len(),
            "Missing question response."
        );
        Ok(answers)
    }

    pub(super) fn collect_answers(&self, request: &tools::RequestUserInput) -> Result<String> {
        let answers = self.request_input(&request.questions)?;
        let mut response = serde_json::Map::new();
        for (q, answer) in request.questions.iter().zip(answers) {
            response.insert(
                q.id.clone(),
                json!({"answers":answer.into_iter().collect::<Vec<_>>()}),
            );
        }
        Ok(json!({"answers":response}).to_string())
    }
}
