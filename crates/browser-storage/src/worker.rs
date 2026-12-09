// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use crate::db::Database;
use browser_common::error::BrowserError;
use std::path::Path;
use std::sync::mpsc::{self, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

enum WorkerCommand {
    Run(Box<dyn FnOnce(&mut Database) + Send + 'static>),
    Shutdown(SyncSender<()>),
}

struct WorkerInner {
    tx: Sender<WorkerCommand>,
    join_handle: Mutex<Option<JoinHandle<()>>>,
}

#[derive(Clone)]
pub struct StorageWorker {
    inner: Arc<WorkerInner>,
}

impl StorageWorker {
    pub fn spawn(db_path: &Path) -> Result<Self, BrowserError> {
        let path_owned = db_path.to_path_buf();
        let (tx, rx) = mpsc::channel::<WorkerCommand>();
        let (init_tx, init_rx) = mpsc::sync_channel::<Result<(), BrowserError>>(1);

        let handle = thread::Builder::new()
            .name("banyux-sqlite-worker".to_string())
            .spawn(move || {
                let mut db = match Database::open(&path_owned) {
                    Ok(db) => {
                        let _ = init_tx.send(Ok(()));
                        db
                    }
                    Err(err) => {
                        let _ = init_tx.send(Err(err));
                        return;
                    }
                };

                while let Ok(cmd) = rx.recv() {
                    match cmd {
                        WorkerCommand::Run(job) => job(&mut db),
                        WorkerCommand::Shutdown(done_tx) => {
                            let _ = db.conn().execute_batch("PRAGMA wal_checkpoint(PASSIVE);");
                            let _ = done_tx.send(());
                            break;
                        }
                    }
                }
            })
            .map_err(|e| BrowserError::Storage(format!("Failed spawning SQLite worker: {e}")))?;

        match init_rx.recv() {
            Ok(Ok(())) => Ok(Self {
                inner: Arc::new(WorkerInner {
                    tx,
                    join_handle: Mutex::new(Some(handle)),
                }),
            }),
            Ok(Err(err)) => {
                let _ = handle.join();
                Err(err)
            }
            Err(e) => {
                let _ = handle.join();
                Err(BrowserError::Storage(format!(
                    "SQLite worker terminated during initialization: {e}"
                )))
            }
        }
    }

    pub fn call<T, F>(&self, job: F) -> Result<T, BrowserError>
    where
        T: Send + 'static,
        F: FnOnce(&mut Database) -> Result<T, BrowserError> + Send + 'static,
    {
        let (reply_tx, reply_rx) = mpsc::sync_channel::<Result<T, BrowserError>>(1);
        self.inner
            .tx
            .send(WorkerCommand::Run(Box::new(move |db| {
                let res = job(db);
                let _ = reply_tx.send(res);
            })))
            .map_err(|_| BrowserError::Storage("SQLite worker channel is closed".to_string()))?;

        reply_rx
            .recv()
            .map_err(|_| BrowserError::Storage("SQLite worker dropped reply channel".to_string()))?
    }

    pub fn execute_async<F>(&self, job: F) -> Result<(), BrowserError>
    where
        F: FnOnce(&mut Database) -> Result<(), BrowserError> + Send + 'static,
    {
        self.inner
            .tx
            .send(WorkerCommand::Run(Box::new(move |db| {
                let _ = job(db);
            })))
            .map_err(|_| BrowserError::Storage("SQLite worker channel is closed".to_string()))
    }

    pub fn shutdown(&self) {
        let (done_tx, done_rx) = mpsc::sync_channel::<()>(1);
        if self.inner.tx.send(WorkerCommand::Shutdown(done_tx)).is_ok() {
            let _ = done_rx.recv();
        }
        let mut guard = self
            .inner
            .join_handle
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(handle) = guard.take() {
            let _ = handle.join();
        }
    }
}
