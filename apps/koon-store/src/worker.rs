//! Turns a piece of background work that reports as it goes into a stream.
//!
//! The work gets a sender for its reports. Dropping the stream drops the
//! work, and with it any child process it holds (they are spawned with
//! `kill_on_drop`): this is how a running install is cancelled.

use futures::Stream;
use futures::future::BoxFuture;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

/// The reports of `work`, in order, ending when it finishes.
pub fn stream<T, F>(work: F) -> impl Stream<Item = T> + Send + 'static
where
    T: Send + 'static,
    F: FnOnce(UnboundedSender<T>) -> BoxFuture<'static, ()>,
{
    let (tx, rx) = unbounded_channel();
    let job = work(tx);
    futures::stream::unfold((rx, Some(job)), |(mut rx, mut job)| async move {
        loop {
            let Some(running) = job.as_mut() else {
                return rx.recv().await.map(|item| (item, (rx, None)));
            };
            let step = tokio::select! {
                () = running => None,
                item = rx.recv() => Some(item),
            };
            match step {
                None => job = None,
                Some(item) => return item.map(|item| (item, (rx, job))),
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use futures::{FutureExt, StreamExt};

    use super::*;

    #[tokio::test]
    async fn reports_arrive_in_order_and_the_stream_ends_with_the_work() {
        let stream = stream(|tx| {
            async move {
                for i in 0..3 {
                    let _ = tx.send(i);
                    tokio::task::yield_now().await;
                }
            }
            .boxed()
        });
        assert_eq!(stream.collect::<Vec<_>>().await, [0, 1, 2]);
    }

    struct Flag(Arc<AtomicBool>);
    impl Drop for Flag {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    #[tokio::test]
    async fn dropping_the_stream_drops_the_work() {
        let dropped = Arc::new(AtomicBool::new(false));
        let guard = Flag(dropped.clone());
        let mut stream = Box::pin(stream(move |tx| {
            async move {
                let _guard = guard;
                let _ = tx.send(1);
                tokio::time::sleep(Duration::from_secs(3600)).await;
            }
            .boxed()
        }));
        assert_eq!(stream.next().await, Some(1));
        assert!(!dropped.load(Ordering::SeqCst));
        drop(stream);
        assert!(dropped.load(Ordering::SeqCst));
    }
}
