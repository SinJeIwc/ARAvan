//! The journal on its own thread. Everything that touches the database goes
//! through here, so there is one order of actions and slow disks do not hold
//! up the network.

use std::sync::{Mutex, mpsc};
use std::thread::JoinHandle;

use tokio::sync::oneshot;

use crate::journal::{Journal, JournalError};

type Job = Box<dyn FnOnce(&mut Journal) -> Flow + Send>;

/// Whether the thread takes the next job.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Flow {
    Continue,
    Stop,
}

pub(crate) struct Desk {
    jobs: Mutex<Option<mpsc::Sender<Job>>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
#[error("the core has stopped")]
pub struct Stopped;

impl Desk {
    pub fn new(mut journal: Journal) -> Desk {
        let (jobs, queue) = mpsc::channel::<Job>();
        let work = move || {
            for job in queue {
                if job(&mut journal) == Flow::Stop {
                    return;
                }
            }
        };
        let thread = std::thread::Builder::new()
            .name("aravan-journal".into())
            .spawn(work)
            .expect("the system can start a thread");
        Desk {
            jobs: Mutex::new(Some(jobs)),
            thread: Mutex::new(Some(thread)),
        }
    }

    pub async fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Journal) -> T + Send + 'static,
    ) -> Result<T, Stopped> {
        self.submit(f, |_| Flow::Continue).await
    }

    /// For jobs that write. If the database fails, nothing that waits behind
    /// this job is done: the memory of the journal may be ahead of the disk.
    pub async fn attempt<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Journal) -> Result<T, JournalError> + Send + 'static,
    ) -> Result<Result<T, JournalError>, Stopped> {
        self.submit(f, |result| match result {
            Err(JournalError::Store(_)) => Flow::Stop,
            _ => Flow::Continue,
        })
        .await
    }

    async fn submit<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Journal) -> T + Send + 'static,
        flow: fn(&T) -> Flow,
    ) -> Result<T, Stopped> {
        let (done, result) = oneshot::channel();
        let job = Box::new(move |journal: &mut Journal| {
            let value = f(journal);
            let next = flow(&value);
            let _ = done.send(value);
            next
        });
        match &*self.jobs.lock().unwrap() {
            Some(jobs) => jobs.send(job).map_err(|_| Stopped)?,
            None => return Err(Stopped),
        }
        result.await.map_err(|_| Stopped)
    }

    /// Takes no more jobs. Those already accepted are still done.
    pub fn close(&self) {
        self.jobs.lock().unwrap().take();
    }

    /// Closes and waits until the database is released.
    pub async fn stop(&self) {
        self.close();
        let thread = self.thread.lock().unwrap().take();
        if let Some(thread) = thread {
            let _ = tokio::task::spawn_blocking(move || thread.join()).await;
        }
    }
}
