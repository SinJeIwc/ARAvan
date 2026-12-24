//! The journal on its own thread. Everything that touches the database goes
//! through here, so there is one order of actions and slow disks do not hold
//! up the network.

use std::sync::{Mutex, mpsc};
use std::thread::JoinHandle;

use tokio::sync::oneshot;

use crate::journal::Journal;

type Job = Box<dyn FnOnce(&mut Journal) + Send>;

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
                job(&mut journal);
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
        let (done, result) = oneshot::channel();
        let job = Box::new(move |journal: &mut Journal| {
            let _ = done.send(f(journal));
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
