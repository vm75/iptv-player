use iptv_library::Library;
use std::{fmt::Display, sync::mpsc, thread};
use tokio::sync::oneshot;

type Job = Box<dyn FnOnce(&mut Library) + Send>;

#[derive(Clone)]
pub struct Store(mpsc::Sender<Job>);

impl Store {
    pub fn new(mut library: Library) -> Self {
        let (jobs, pending) = mpsc::channel::<Job>();
        thread::spawn(move || {
            for job in pending {
                job(&mut library);
            }
        });
        Self(jobs)
    }

    pub async fn run<T, E>(
        &self,
        job: impl FnOnce(&mut Library) -> Result<T, E> + Send + 'static,
    ) -> Result<T, String>
    where
        T: Send + 'static,
        E: Display,
    {
        let (reply, result) = oneshot::channel();
        self.post(move |db| {
            if !reply.is_closed() {
                let _ = reply.send(job(db).map_err(|error| error.to_string()));
            }
        })?;
        result
            .await
            .map_err(|_| "Library worker is unavailable".to_owned())?
    }

    pub fn post(&self, job: impl FnOnce(&mut Library) + Send + 'static) -> Result<(), String> {
        self.0
            .send(Box::new(job))
            .map_err(|_| "Library worker is unavailable".into())
    }

    pub fn flush(&self) {
        let (ready, flushed) = mpsc::channel();
        if self
            .post(move |_| {
                let _ = ready.send(());
            })
            .is_ok()
        {
            let _ = flushed.recv();
        }
    }
}
