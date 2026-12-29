//! A turn owns its model connection, stateless request history and cancellation.
//! The UI is the sole authority for applying edits, prompting and compiling.
mod actions;
mod context;
mod edit;
mod interaction;
mod latex;
mod model;
mod stream;
mod tools;
mod web;
mod zotero;

use crate::{
    auth, compiler,
    conversation::{Conversation, PermissionMode, Role, SharedFolders},
    project,
    reader::{Output, Part},
    review::{EditPreview, Proposal},
    storage::{Provider, Settings},
};
use anyhow::{Context, Result, bail, ensure};
use async_channel::{Receiver, Sender};
pub(crate) use interaction::{InputRequest, StepStatus};
pub(crate) use model::LIMIT as PLAN_LIMIT;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Arc, mpsc},
    time::Duration,
};
use tokio_util::sync::CancellationToken;
use tools::Tool;
pub(crate) use tools::UpdatePlan;

// Keep the permission prompt and the set of tools available to a turn in sync.
pub(crate) const SHELL_SUPPORTED: bool = !cfg!(target_os = "windows");

pub struct Turn {
    pub root: PathBuf,
    pub active: String,
    pub settings: Settings,
    pub latex: Option<compiler::Report>,
    pub transcript: Conversation,
    pub permission_mode: PermissionMode,
    pub extra_dirs: SharedFolders,
    pub allowed: Vec<String>,
    pub zotero: Option<crate::zotero::Scope>,
    pub main_bib: Option<String>,
    pub compiler: compiler::Options,
    pub links: crate::zotero::Links,
}

impl Turn {
    fn web_search(&self) -> bool {
        self.settings.web_search
            && self.selected_material().is_none()
            && tools::permits(&self.allowed, "web_search")
    }

    fn journal(&self) -> Option<&str> {
        use crate::conversation::research::{Builtin, journal};
        let user = self
            .selected_material()
            .filter(|m| m.builtin() == Some(Builtin::Journal))?;
        journal::target(&user.context).ok()?.project_file.as_deref()
    }

    fn selected_material(&self) -> Option<&crate::conversation::Message> {
        self.transcript
            .messages
            .last()
            .filter(|m| m.builtin().is_some())
    }
}

/// Only explicit permission buttons can satisfy a write or shell request.
#[derive(Clone)]
pub enum ApprovalAction {
    Edit(Arc<EditPreview>),
    Shell(String),
}
pub struct Approval {
    pub action: ApprovalAction,
    pub reply: mpsc::Sender<bool>,
}
pub type LatexReply = mpsc::Sender<Result<compiler::Report>>;
pub enum Event {
    Text(String),
    /// Add provider-supplied links to already streamed text in the same reply.
    Citations {
        original: String,
        linked: String,
    },
    Usage(u64, u64),
    /// Live tool calls. Only completed results go into the conversation.
    Activity(Vec<String>),
    Action(String, String),
    Approval(Approval),
    Input(InputRequest),
    Change(Proposal, Arc<EditPreview>, mpsc::Sender<Result<()>>),
    AfterEdits(LatexReply, Option<String>),
    End(Result<()>),
}

#[derive(Default)]
struct Job {
    cancel: CancellationToken,
}
pub struct Running {
    job: Arc<Job>,
}
impl Running {
    pub fn cancel(&self) {
        self.job.cancel.cancel();
    }
    pub fn cancelled(&self) -> bool {
        self.job.cancel.is_cancelled()
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        self.cancel();
    }
}

struct Worker {
    job: Arc<Job>,
    sender: Sender<Event>,
    turn: Turn,
}

impl Worker {
    fn check(&self) -> Result<()> {
        ensure!(
            !self.job.cancel.is_cancelled() && !self.sender.is_closed(),
            "Stopped"
        );
        Ok(())
    }
    fn send(&self, event: Event) -> Result<()> {
        self.check()?;
        self.sender
            .send_blocking(event)
            .map_err(|_| anyhow::anyhow!("Window closed"))
    }
    fn reply<T>(&self, rx: mpsc::Receiver<T>) -> Result<T> {
        loop {
            self.check()?;
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(value) => return Ok(value),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => bail!("Request dismissed"),
            }
        }
    }
    fn action(&self, name: &str, label: &str, detail: &str) -> Result<()> {
        let mut output = detail[..detail.floor_char_boundary(12_000)].to_owned();
        if output.len() < detail.len() {
            output.push_str("\n[Output truncated]");
        }
        self.send(Event::Action(
            format!("{name}  {label}").trim_end().to_owned(),
            output,
        ))
    }

    fn run(&mut self, pending: Option<mpsc::Receiver<Result<compiler::Report>>>) -> Result<()> {
        self.check()?;
        let (base, key) = auth::connection(&self.turn.settings)?;
        let mut key = zeroize::Zeroizing::new(key);
        if let Some(rx) = pending {
            // Don't stall an unrelated conversation on a long build or
            // package download. The post-edit hook always waits for its job.
            for _ in 0..20 {
                self.check()?;
                match rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(result) => {
                        self.turn.latex = result.ok();
                        break;
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        }
        let mut model = model::Model::new(&self.turn, &base)?;
        // Model owns the wire representation. Keep only attachment capabilities
        // in the worker's copy of the transcript for later Read calls.
        for pin in self
            .turn
            .transcript
            .messages
            .iter_mut()
            .flat_map(|m| &mut m.context)
        {
            pin.image = None;
            pin.inline = Default::default();
        }
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        self.check()?;
        let mut seen = HashSet::new();
        let mut hook = latex::Hook::default();
        loop {
            self.check()?;
            // Refresh long-running ChatGPT turns on the worker, outside the
            // asynchronous runtime (OAuth uses reqwest's blocking client).
            if model.plan && !seen.is_empty() {
                key = zeroize::Zeroizing::new(auth::connection(&self.turn.settings)?.1);
            }
            let sample = rt.block_on(model.sample(&key, self, hook.stopped))?;
            if sample.calls.is_empty() {
                return Ok(());
            }
            ensure!(
                !hook.stopped,
                "Stopped after repeated compilation errors. See the build log."
            );
            for call in &sample.calls {
                ensure!(
                    seen.insert(call.id.clone()),
                    "Repeated tool call ID. No call in the repeated batch was executed."
                );
            }
            let results = self.execute(&sample.calls, &mut hook, |query| {
                rt.block_on(model.chat_search(&key, self, query))
            })?;
            model.append(sample, results)?;
        }
    }

    fn execute(
        &self,
        calls: &[stream::Call],
        hook: &mut latex::Hook,
        search: impl Fn(&str) -> Result<Output>,
    ) -> Result<Vec<Output>> {
        let permission_mode = self.turn.permission_mode;
        let tools = calls
            .iter()
            .map(|c| {
                let tool = Tool::parse(&c.name, &c.args, &self.turn.allowed)?;
                ensure!(
                    tool.allowed_in(permission_mode),
                    "This action is unavailable in Read only mode."
                );
                if matches!(tool, Tool::WebSearch(_)) {
                    ensure!(
                        self.turn.web_search()
                            && self.turn.settings.provider == Provider::Compatible
                            && !self.turn.settings.use_responses,
                        "web_search is unavailable as a local function for this request."
                    );
                }
                Ok(tool)
            })
            .collect::<Vec<_>>();
        let mut results = Vec::with_capacity(calls.len());
        let mut last_edit = None;
        let mut image_bytes = 0;
        while results.len() < calls.len() {
            self.check()?;
            let i = results.len();
            let concurrent = tools[i..]
                .iter()
                .take(4)
                .take_while(|t| t.as_ref().is_ok_and(Tool::concurrent))
                .count();
            let live = (i..i + concurrent.max(1))
                .filter_map(|n| {
                    let tool = tools[n].as_ref().ok()?;
                    let label = match tool {
                        Tool::Bash(b) => b.command.clone(),
                        _ => tool.label(),
                    };
                    Some(format!("{}  {label}", calls[n].name).trim_end().to_owned())
                })
                .collect::<Vec<_>>();
            if !live.is_empty() {
                self.send(Event::Activity(live))?;
            }
            let batch = if concurrent > 1 {
                // Drain in call order. Writes and interactive prompts are barriers.
                std::thread::scope(|scope| {
                    let jobs = tools[i..i + concurrent]
                        .iter()
                        .map(|t| scope.spawn(move || self.invoke(t.as_ref().unwrap())))
                        .collect::<Vec<_>>();
                    jobs.into_iter()
                        .map(|j| {
                            j.join()
                                .unwrap_or_else(|_| Err(anyhow::anyhow!("Reader failed")))
                        })
                        .collect()
                })
            } else {
                vec![match &tools[i] {
                    Err(e) => Err(anyhow::anyhow!("{e:#}")),
                    Ok(Tool::WebSearch(args)) => search(&args.query),
                    Ok(tool) => self.invoke(tool),
                }]
            };
            for result in batch {
                self.check()?;
                let index = results.len();
                let succeeded = result.is_ok();
                if succeeded && tools[index].as_ref().is_ok_and(Tool::affects_build) {
                    last_edit = Some(index);
                }
                let mut output = result.unwrap_or_else(|e| Output::text(format!("Error: {e:#}")));
                let bytes = output.image_bytes();
                if image_bytes + bytes > crate::reader::MAX_IMAGES {
                    output = Output::text(
                        "Error: Too many images in this batch. Read fewer pages in separate calls.",
                    );
                } else {
                    image_bytes += bytes;
                }
                let label = tools[index].as_ref().map(Tool::label).unwrap_or_default();
                let detail = match &tools[index] {
                    Ok(Tool::UpdatePlan(plan)) if succeeded => serde_json::to_string(plan)?,
                    _ => output.summary(),
                };
                self.action(&calls[index].name, &label, &detail)?;
                results.push(output);
            }
        }
        if let Some(index) = last_edit {
            hook.after_edits(self, &mut results[index])?;
        }
        Ok(results)
    }
}

pub fn start(
    turn: Turn,
    pending: Option<mpsc::Receiver<Result<compiler::Report>>>,
) -> (Running, Receiver<Event>) {
    let job = Arc::new(Job::default());
    let (sender, rx) = async_channel::bounded(96);
    let mut worker = Worker {
        job: job.clone(),
        sender,
        turn,
    };
    std::thread::spawn(move || {
        let result = worker.run(pending);
        let _ = worker.sender.send_blocking(Event::End(result));
    });
    (Running { job }, rx)
}

pub fn check_runtime() -> Result<()> {
    let registry = tools::list(
        &[],
        true,
        false,
        PermissionMode::AskForApproval,
        false,
        true,
    );
    // Windows intentionally omits the Bash tool from the public registry.
    let expected_tools = if cfg!(target_os = "windows") { 7 } else { 8 };
    ensure!(
        registry.len() == expected_tools + 1
            && registry[expected_tools]["type"] == "web_search"
            && registry[..expected_tools]
                .iter()
                .all(|t| t["parameters"]["type"] == "object"),
        "Invalid tool registry"
    );
    let mut frames = stream::Frames::default();
    let mut stream = stream::Stream::default();
    let ready = concat!(
        "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Ready\"}\n\n",
        "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\"}}\n\n"
    );
    for (event, data) in frames.push(ready.as_bytes())? {
        stream.accept(&event, &data, true, false)?;
    }
    stream.finish(true)?;
    println!("Native agent ready ({} tools)", registry.len());
    Ok(())
}

#[cfg(test)]
mod tests;
