//! Share unfinished speech work across page loads and pace calls to the provider.

use crate::{
    ai::contract::{Speaker, SpeechRequest},
    infra::ai::AiClient,
    media::{MediaStore, store::audio_key},
};
use std::{collections::HashMap, future::Future, sync::Arc, time::Duration};
use tokio::{
    sync::{Mutex, OnceCell, Semaphore},
    time::{Instant, sleep_until},
};

/// One queue per backend process. Files remain the durable cache; completed
/// work stays here briefly so a failed request cannot cause a retry stampede.
#[derive(Clone)]
pub struct SpeechQueue {
    shared: Arc<Shared>,
}
struct Shared {
    jobs: Mutex<HashMap<String, Arc<OnceCell<Instant>>>>,
    slots: Semaphore,
    next_start: Mutex<Instant>,
    spacing: Duration,
    cooldown: Duration,
}
impl Default for SpeechQueue {
    fn default() -> Self {
        // Qwen3-TTS permits 180 RPM and may enforce RPM/60 per second.
        // Two starts/second leave headroom; two active calls bound the queue.
        Self::new(Duration::from_millis(500), Duration::from_secs(30))
    }
}
impl SpeechQueue {
    fn new(spacing: Duration, cooldown: Duration) -> Self {
        Self {
            shared: Arc::new(Shared {
                jobs: Mutex::new(HashMap::new()),
                slots: Semaphore::new(2),
                next_start: Mutex::new(Instant::now()),
                spacing,
                cooldown,
            }),
        }
    }

    async fn run(&self, key: String, work: impl Future<Output = ()>) {
        let job = {
            let mut jobs = self.shared.jobs.lock().await;
            jobs.retain(|_, job| {
                job.get()
                    .is_none_or(|done| done.elapsed() < self.shared.cooldown)
            });
            jobs.entry(key).or_default().clone()
        };
        job.get_or_init(|| async {
            let _slot = self
                .shared
                .slots
                .acquire()
                .await
                .expect("speech queue stays open");
            {
                let mut next = self.shared.next_start.lock().await;
                sleep_until(*next).await;
                *next = Instant::now() + self.shared.spacing;
            }
            work.await;
            Instant::now()
        })
        .await;
    }

    pub async fn read(&self, ai: &AiClient, media: &MediaStore, speaker: Speaker, text: String) {
        if media.has_audio(speaker, &text) {
            return;
        }
        self.run(audio_key(speaker, &text), async {
            // A different job may have filled the file while this one queued.
            if media.has_audio(speaker, &text) {
                return;
            }
            if let Ok(bytes) = ai
                .speech(&SpeechRequest {
                    speaker,
                    text: text.clone(),
                })
                .await
                && let Err(error) = media.put_audio(speaker, &text, &bytes).await
            {
                tracing::warn!(%error, "a line read aloud could not be kept");
            }
        })
        .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn simultaneous_jobs_are_shared_and_failures_get_a_cooldown() {
        let queue = SpeechQueue::new(Duration::ZERO, Duration::from_millis(30));
        let calls = AtomicUsize::new(0);
        let work = || async {
            calls.fetch_add(1, Ordering::SeqCst);
        };
        tokio::join!(
            queue.run("same".into(), work()),
            queue.run("same".into(), work())
        );
        queue.run("same".into(), work()).await;
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        tokio::time::sleep(Duration::from_millis(40)).await;
        queue.run("same".into(), work()).await;
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn unique_lines_are_paced_and_no_more_than_two_run_together() {
        let queue = SpeechQueue::new(Duration::from_millis(30), Duration::from_secs(1));
        let starts = Mutex::new(Vec::new());
        let active = AtomicUsize::new(0);
        let peak = AtomicUsize::new(0);
        let work = || async {
            starts.lock().await.push(Instant::now());
            let n = active.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(n, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(80)).await;
            active.fetch_sub(1, Ordering::SeqCst);
        };
        tokio::join!(
            queue.run("a".into(), work()),
            queue.run("b".into(), work()),
            queue.run("c".into(), work())
        );
        assert_eq!(peak.load(Ordering::SeqCst), 2);
        for pair in starts.lock().await.windows(2) {
            assert!(pair[1].duration_since(pair[0]) >= Duration::from_millis(30));
        }
    }
}
