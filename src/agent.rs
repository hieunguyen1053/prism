//! A turn owns its model connection, stateless request history and cancellation.
//! The UI is the sole authority for applying edits, prompting and compiling.
mod actions;
mod build;
mod edit;
mod model;
mod stream;
mod tools;

use crate::{
    auth, compiler,
    conversation::{Conversation, Role},
    history, project,
    reader::{Output, Part},
    review::Proposal,
    storage::{Provider, Settings},
};
use anyhow::{Context, Result, bail, ensure};
use async_channel::{Receiver, Sender};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Arc, mpsc},
    time::Duration,
};
use tokio_util::sync::CancellationToken;
use tools::Tool;

pub struct Turn {
    pub root: PathBuf,
    pub active: String,
    pub settings: Settings,
    pub transcript: Conversation,
    pub extra_dirs: Vec<PathBuf>,
    pub allowed: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestionKind {
    Author,
    Shell,
    Overwrite,
}
pub struct Question {
    pub text: String,
    pub choices: Vec<String>,
    pub kind: QuestionKind,
    pub answer: mpsc::Sender<String>,
}
#[derive(Clone, Copy)]
pub enum BuildMode {
    Compile,
    Diagnostics,
    Current,
}
pub type BuildReply = mpsc::Sender<Result<Option<compiler::Report>>>;
pub enum Event {
    Text(String),
    Usage(u64, u64),
    Action(String, String),
    Question(Question),
    Change(Proposal, mpsc::Sender<Result<()>>),
    Build(BuildMode, BuildReply),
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
const MAX_TURNS: usize = 32;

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
    fn build(&self, mode: BuildMode) -> Result<Option<compiler::Report>> {
        let (tx, rx) = mpsc::channel();
        self.send(Event::Build(mode, tx))?;
        self.reply(rx)?
    }
    fn action(&self, name: &str, label: &str, detail: &str) -> Result<()> {
        self.send(Event::Action(
            format!("{name}  {label}").trim_end().to_owned(),
            detail[..detail.floor_char_boundary(12_000)].into(),
        ))
    }

    fn run(&mut self) -> Result<()> {
        self.check()?;
        let (base, key) = auth::connection(&self.turn.settings)?;
        let mut key = zeroize::Zeroizing::new(key);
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
        history::snapshot(&self.turn.root, "[auto] Before agent edits")?;
        let mut seen = HashSet::new();
        let mut builds = build::Builds::default();
        for step in 0..MAX_TURNS {
            self.check()?;
            // Refresh long-running ChatGPT turns on the worker, outside the
            // asynchronous runtime (OAuth uses reqwest's blocking client).
            if step > 0 && model.plan {
                key = zeroize::Zeroizing::new(auth::connection(&self.turn.settings)?.1);
            }
            let sample = rt.block_on(model.sample(&key, self, builds.stopped))?;
            if sample.calls.is_empty() {
                return Ok(());
            }
            ensure!(
                !builds.stopped,
                "Stopped after repeated compilation errors. See the build log."
            );
            ensure!(
                step + 1 < MAX_TURNS,
                "Reached the 32-step agent limit. Continue in another message."
            );
            for call in &sample.calls {
                ensure!(
                    seen.insert(call.id.clone()),
                    "Repeated tool call ID. No call in the repeated batch was executed."
                );
            }
            let results = self.execute(&sample.calls, &mut builds)?;
            model.append(sample, results)?;
        }
        bail!("Reached the agent step limit")
    }

    fn execute(&self, calls: &[stream::Call], builds: &mut build::Builds) -> Result<Vec<Output>> {
        let tools = calls
            .iter()
            .map(|c| Tool::parse(&c.name, &c.args, &self.turn.allowed))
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
            let batch = if builds.stopped {
                vec![Err(anyhow::anyhow!(
                    "Repair limit reached. This call was skipped."
                ))]
            } else if concurrent > 1 {
                // Drain in call order. A write, a prompt or a build is a barrier.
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
                    Ok(tool) => builds.execute(self, tool),
                }]
            };
            for result in batch {
                self.check()?;
                let index = results.len();
                if result.is_ok() && tools[index].as_ref().is_ok_and(Tool::affects_build) {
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
                self.action(&calls[index].name, &label, &output.summary())?;
                results.push(output);
            }
        }
        if let Some(index) = last_edit
            && builds.changed
            && tools::permits(&self.turn.allowed, "Compile")
            && project::scan(&self.turn.root)?
                .iter()
                .any(|f| f.kind == project::Kind::Tex)
        {
            let status = match builds.compile(self, true) {
                Ok(output) => output.summary(),
                Err(e) => {
                    self.check()?;
                    self.action("Compile", "", &format!("Error: {e:#}"))?;
                    format!("Compilation unavailable: {e:#}")
                }
            };
            results[index].parts.push(Part::Text(format!(
                "Prism build after this batch:\n{status}"
            )));
        }
        Ok(results)
    }
}

pub fn start(turn: Turn) -> (Running, Receiver<Event>) {
    let job = Arc::new(Job::default());
    let (sender, rx) = async_channel::bounded(96);
    let mut worker = Worker {
        job: job.clone(),
        sender,
        turn,
    };
    std::thread::spawn(move || {
        let result = worker.run();
        let _ = worker.sender.send_blocking(Event::End(result));
    });
    (Running { job }, rx)
}

pub fn check_runtime() -> Result<()> {
    let registry = tools::list(&[], true, false);
    // Windows intentionally omits the Bash tool from the public registry.
    let expected_tools = if cfg!(target_os = "windows") { 9 } else { 10 };
    ensure!(
        registry.len() == expected_tools
            && registry.iter().all(|t| t["parameters"]["type"] == "object"),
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
