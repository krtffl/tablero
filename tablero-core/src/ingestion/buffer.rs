use std::time::Duration;

use tokio::sync::mpsc;
use tracing::{debug, error, info};

use crate::db::duckdb::DuckDbPool;
use crate::error::TableroError;
use crate::event::ProcessedEvent;

/// Default batch size for flushing events to DuckDB.
const DEFAULT_BATCH_SIZE: usize = 500;

/// Default flush interval.
const DEFAULT_FLUSH_INTERVAL: Duration = Duration::from_secs(5);

/// Channel capacity: allow some backpressure before blocking senders.
const CHANNEL_CAPACITY: usize = 10_000;

/// Asynchronous event buffer that batches `ProcessedEvent`s and
/// flushes them to DuckDB either when the batch is full or after a
/// timeout, whichever comes first.
pub struct EventBuffer {
    tx: mpsc::Sender<ProcessedEvent>,
}

impl EventBuffer {
    /// Create a new event buffer and spawn the background flush task.
    ///
    /// * `duck` -- DuckDB connection pool for batch inserts.
    /// * `batch_size` -- Maximum events per batch (default 500).
    /// * `flush_interval` -- Maximum time before a partial batch is flushed (default 5s).
    #[must_use]
    pub fn new(
        duck: DuckDbPool,
        batch_size: Option<usize>,
        flush_interval: Option<Duration>,
    ) -> Self {
        let (tx, rx) = mpsc::channel(CHANNEL_CAPACITY);
        let batch_size = batch_size.unwrap_or(DEFAULT_BATCH_SIZE);
        let flush_interval = flush_interval.unwrap_or(DEFAULT_FLUSH_INTERVAL);

        tokio::spawn(flush_loop(rx, duck, batch_size, flush_interval));

        Self { tx }
    }

    /// Submit an event to the buffer for eventual storage.
    ///
    /// # Errors
    ///
    /// Returns [`TableroError::Internal`] if the background task has
    /// been dropped (channel closed).
    pub async fn submit(&self, event: ProcessedEvent) -> Result<(), TableroError> {
        self.tx
            .send(event)
            .await
            .map_err(|_| TableroError::Internal("event buffer channel closed".into()))
    }
}

/// Background task that collects events from the channel and batch-inserts
/// them into DuckDB.
async fn flush_loop(
    mut rx: mpsc::Receiver<ProcessedEvent>,
    duck: DuckDbPool,
    batch_size: usize,
    flush_interval: Duration,
) {
    let mut buffer: Vec<ProcessedEvent> = Vec::with_capacity(batch_size);

    loop {
        let deadline = tokio::time::sleep(flush_interval);
        tokio::pin!(deadline);

        // Collect events until batch is full or the timer fires.
        loop {
            tokio::select! {
                event = rx.recv() => {
                    match event {
                        Some(e) => {
                            buffer.push(e);
                            if buffer.len() >= batch_size {
                                break;
                            }
                        }
                        None => {
                            // Channel closed — flush remaining and exit.
                            if !buffer.is_empty() {
                                flush_batch(&duck, &mut buffer);
                            }
                            info!("event buffer shutting down");
                            return;
                        }
                    }
                }
                () = &mut deadline => {
                    break;
                }
            }
        }

        if !buffer.is_empty() {
            flush_batch(&duck, &mut buffer);
        }
    }
}

/// Flush the current batch to DuckDB and clear the buffer.
fn flush_batch(duck: &DuckDbPool, buffer: &mut Vec<ProcessedEvent>) {
    let count = buffer.len();
    debug!(count, "flushing event batch to DuckDB");

    if let Err(e) = duck.insert_events_batch(buffer) {
        error!(error = %e, count, "failed to flush event batch");
        // Events are lost on error. In production you might want a
        // dead-letter queue or retry logic here.
    }

    buffer.clear();
}
