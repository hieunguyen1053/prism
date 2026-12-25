//! One opt-in grant owned by one project window. The stdio process never
//! receives a path to the checkout, app storage, or a model credential.
mod protocol;
mod scope;
#[cfg(test)]
mod tests;
mod transport;
use crate::{
    project::Entry,
    review::{EditPreview, Proposal, Review},
};
use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use scope::Scope;
use std::{
    net::{Ipv4Addr, TcpListener},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

pub use transport::bridge;
const ENV: &str = "PRISM_MCP_SESSION";

pub struct Offer {
    proposal: Proposal,
    pub preview: Arc<EditPreview>,
}

struct Service {
    scope: Scope,
    stop: CancellationToken,
    pending: Mutex<Option<Arc<Offer>>>,
    changed: async_channel::Sender<()>,
    connected: AtomicBool,
}

impl Service {
    fn change(&self) {
        let _ = self.changed.try_send(());
    }
    fn propose(&self, proposal: Proposal, cancelled: &AtomicBool) -> Result<()> {
        let preview = Arc::new(proposal.preview());
        let mut slot = self.pending.lock().unwrap();
        ensure!(
            !self.stop.is_cancelled() && !cancelled.load(Ordering::Acquire),
            "Session ended"
        );
        ensure!(slot.is_none(), "A proposal already awaits author review.");
        *slot = Some(Arc::new(Offer { proposal, preview }));
        self.change();
        Ok(())
    }
}

pub struct Session {
    port: u16,
    key: Arc<Zeroizing<[u8; 32]>>,
    service: Arc<Service>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.service.stop.cancel();
        self.service.pending.lock().unwrap().take();
    }
}

impl Session {
    pub fn open(
        root: &Path,
        files: &[Entry],
        active: &str,
    ) -> Result<(Self, async_channel::Receiver<()>)> {
        let scope = Scope::capture(root, files, active)?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let key = Arc::new(Zeroizing::new(rand::random::<[u8; 32]>()));
        let (changed, rx) = async_channel::bounded(1);
        let service = Arc::new(Service {
            scope,
            stop: CancellationToken::new(),
            pending: Mutex::new(None),
            changed,
            connected: AtomicBool::new(false),
        });
        let session = Self {
            port,
            key: key.clone(),
            service: service.clone(),
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        std::thread::Builder::new()
            .name("prism-mcp".into())
            .spawn(move || {
                runtime.block_on(async {
                    tokio::select! {
                        _ = service.stop.cancelled()=>(),
                        _ = transport::listen(listener,&key,&service) => {
                            service.stop.cancel();
                            service.change();
                        }
                    }
                });
            })?;
        Ok((session, rx))
    }

    pub fn active(&self) -> bool {
        !self.service.stop.is_cancelled()
    }
    pub fn connected(&self) -> bool {
        self.service.connected.load(Ordering::Acquire)
    }
    pub fn main(&self) -> &str {
        &self.service.scope.main
    }
    pub fn sources(&self) -> impl Iterator<Item = &String> {
        self.service.scope.sources.keys()
    }
    pub fn config(&self) -> Result<String> {
        ensure!(self.active(), "Session closed");
        let executable = std::env::current_exe()?;
        let grant = format!("{}.{}", self.port, URL_SAFE_NO_PAD.encode(&**self.key));
        Ok(serde_json::to_string_pretty(&serde_json::json!({
            "mcpServers":{"prism":{"command":executable,"args":["--mcp"],"env":{(ENV):grant}}}
        }))?)
    }
    pub fn offer(&self) -> Option<Arc<Offer>> {
        self.service.pending.lock().unwrap().clone()
    }
    pub fn decide(
        &self,
        expected: &Arc<Offer>,
        apply: bool,
        root: &Path,
        review: &mut Review,
    ) -> Result<()> {
        ensure!(self.active(), "Session closed");
        let mut slot = self.service.pending.lock().unwrap();
        let current = slot.as_ref().context("No outstanding proposal")?;
        ensure!(
            Arc::ptr_eq(current, expected),
            "Review the latest proposal."
        );
        if apply {
            self.service.scope.current(root, &current.proposal)?;
            ensure!(
                review.for_file(&current.proposal.path).is_none(),
                "Finish reviewing previous changes to this file first."
            );
            review.apply(root, current.proposal.clone())?;
        }
        slot.take();
        Ok(())
    }
}
