//! One background task writes both logs, in batches.
//!
//! Handing a record over never waits and never fails: a request is not
//! slowed down, or refused, because of its own log line. The task writes
//! what it has every [`FLUSH_INTERVAL`], or as soon as [`MAX_BATCH`] records
//! are waiting, whichever comes first.
//!
//! The trade-off, accepted for v1: if the process dies, the records still
//! waiting are lost, and a batch the database refuses is dropped after an
//! error is logged. The alternative, making the request wait for its log,
//! turns a logging problem into an outage.

use std::time::Duration;

use sqlx::MySqlPool;
use tokio::{
    sync::{mpsc, oneshot},
    time::Instant,
};

use super::{
    domain::{LoginLog, OperationLog},
    repository,
};

/// How long a record waits at most before it is written.
pub const FLUSH_INTERVAL: Duration = Duration::from_millis(500);

/// Records written in one statement.
pub const MAX_BATCH: usize = 50;

/// How many records may wait. Beyond that, new ones are dropped.
const QUEUE_CAPACITY: usize = 4096;

/// A record to write, of either log.
#[derive(Debug)]
pub enum LogRecord {
    Login(LoginLog),
    Operation(OperationLog),
}

// Boxed: a record is a few hundred bytes, and every message would be that
// large otherwise, the eight-byte flush requests included.
enum Message {
    Record(Box<LogRecord>),
    /// Acknowledged once everything handed over before it has been written.
    Flush(oneshot::Sender<()>),
}

/// The handle the request handlers hold. Cheap to clone.
#[derive(Clone)]
pub struct LogWriter {
    sender: mpsc::Sender<Message>,
}

/// The writer is gone: the process is shutting down or the task died.
#[derive(Debug, thiserror::Error)]
#[error("the log writer is not running")]
pub struct WriterClosed;

impl LogWriter {
    /// Start the background task. Needs a Tokio runtime.
    pub fn start(db: MySqlPool) -> Self {
        let (sender, receiver) = mpsc::channel(QUEUE_CAPACITY);
        tokio::spawn(write_in_batches(db, receiver));
        Self { sender }
    }

    /// Hand a record over. Returns at once; the record is written later.
    pub fn write(&self, record: LogRecord) {
        match self.sender.try_send(Message::Record(Box::new(record))) {
            Ok(()) => {}
            Err(mpsc::error::TrySendError::Full(_)) => {
                metrics::counter!("estudy_audit_dropped_total", "reason" => "queue_full")
                    .increment(1);
                tracing::warn!(target: "audit", "the log queue is full; a record was dropped");
            }
            Err(mpsc::error::TrySendError::Closed(_)) => {
                metrics::counter!("estudy_audit_dropped_total", "reason" => "writer_closed")
                    .increment(1);
                tracing::error!(target: "audit", "the log writer is not running; a record was dropped");
            }
        }
    }

    pub fn login(&self, log: LoginLog) {
        self.write(LogRecord::Login(log));
    }

    pub fn operation(&self, log: OperationLog) {
        self.write(LogRecord::Operation(log));
    }

    /// Wait until every record handed over before this call has been written,
    /// or has failed in the attempt.
    pub async fn flush(&self) -> Result<(), WriterClosed> {
        let (ack, done) = oneshot::channel();
        self.sender
            .send(Message::Flush(ack))
            .await
            .map_err(|_| WriterClosed)?;
        done.await.map_err(|_| WriterClosed)
    }
}

/// Write what has accumulated: each log in one statement.
async fn flush(db: &MySqlPool, records: &mut Vec<LogRecord>, acks: &mut Vec<oneshot::Sender<()>>) {
    let taken = std::mem::take(records);
    if !taken.is_empty() {
        let mut logins = Vec::with_capacity(taken.len());
        let mut operations = Vec::with_capacity(taken.len());
        for record in taken {
            match record {
                LogRecord::Login(log) => logins.push(log),
                LogRecord::Operation(log) => operations.push(log),
            }
        }
        if !logins.is_empty() {
            match repository::insert_login_logs(db, &logins).await {
                Ok(written) => {
                    metrics::counter!("estudy_audit_written_total", "log" => "login")
                        .increment(written);
                }
                Err(error) => {
                    metrics::counter!("estudy_audit_dropped_total", "reason" => "write_failed", "log" => "login")
                        .increment(logins.len() as u64);
                    // The rows are not repeated here: they hold what the
                    // request carried. The error says what the database said.
                    tracing::error!(target: "audit", count = logins.len(), %error, "login logs were dropped");
                }
            }
        }
        if !operations.is_empty() {
            match repository::insert_operation_logs(db, &operations).await {
                Ok(written) => {
                    metrics::counter!("estudy_audit_written_total", "log" => "operation")
                        .increment(written);
                }
                Err(error) => {
                    metrics::counter!("estudy_audit_dropped_total", "reason" => "write_failed", "log" => "operation")
                        .increment(operations.len() as u64);
                    tracing::error!(target: "audit", count = operations.len(), %error, "operation logs were dropped");
                }
            }
        }
    }
    *records = Vec::with_capacity(MAX_BATCH);
    for ack in acks.drain(..) {
        // The caller may have given up waiting; that is fine.
        let _ = ack.send(());
    }
}

async fn write_in_batches(db: MySqlPool, mut receiver: mpsc::Receiver<Message>) {
    let mut records: Vec<LogRecord> = Vec::with_capacity(MAX_BATCH);
    let mut acks: Vec<oneshot::Sender<()>> = Vec::new();
    // Set when the first record arrives, cleared on every write: the batch
    // is written a fixed time after its first record, not after its latest.
    let mut deadline: Option<Instant> = None;

    loop {
        let timer = async {
            match deadline {
                Some(at) => tokio::time::sleep_until(at).await,
                None => std::future::pending::<()>().await,
            }
        };
        tokio::select! {
            message = receiver.recv() => match message {
                None => break,
                Some(Message::Record(record)) => {
                    deadline.get_or_insert_with(|| Instant::now() + FLUSH_INTERVAL);
                    records.push(*record);
                    if records.len() >= MAX_BATCH {
                        flush(&db, &mut records, &mut acks).await;
                        deadline = None;
                    }
                }
                Some(Message::Flush(ack)) => {
                    acks.push(ack);
                    flush(&db, &mut records, &mut acks).await;
                    deadline = None;
                }
            },
            _ = timer, if deadline.is_some() => {
                flush(&db, &mut records, &mut acks).await;
                deadline = None;
            }
        }
    }

    // Every handle was dropped: the last records go out before the task ends.
    flush(&db, &mut records, &mut acks).await;
}
