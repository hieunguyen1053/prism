//! All windows enqueue history operations in disk-save order. Keep the queue
//! independent of GPUI and its foreground-only SQLite connection.
use anyhow::{Result, anyhow};
use std::sync::{LazyLock, mpsc};

type Job = Box<dyn FnOnce() + Send>;
static WORKER: LazyLock<std::io::Result<mpsc::Sender<Job>>> = LazyLock::new(|| {
    let (tx, rx) = mpsc::channel::<Job>();
    std::thread::Builder::new()
        .name("prism-local-history".into())
        .spawn(move || {
            for job in rx {
                job();
            }
        })?;
    Ok(tx)
});

pub struct Pending<T>(async_channel::Receiver<Result<T>>);

pub fn submit<T: Send + 'static>(job: impl FnOnce() -> Result<T> + Send + 'static) -> Pending<T> {
    let (tx, rx) = async_channel::bounded(1);
    if let Ok(queue) = &*WORKER {
        let _ = queue.send(Box::new(move || {
            let result = job();
            if let Err(error) = &result {
                eprintln!("Local History: {error:#}");
            }
            let _ = tx.try_send(result);
        }));
    }
    Pending(rx)
}

impl<T> Pending<T> {
    pub async fn result(self) -> Result<T> {
        self.0
            .recv()
            .await
            .map_err(|_| anyhow!("Local History worker unavailable."))?
    }

    pub fn wait(self) -> Result<T> {
        self.0
            .recv_blocking()
            .map_err(|_| anyhow!("Local History worker unavailable."))?
    }
}

pub fn flush() -> Result<()> {
    if LazyLock::get(&WORKER).is_some() {
        submit(|| Ok(())).wait()?;
    }
    Ok(())
}
