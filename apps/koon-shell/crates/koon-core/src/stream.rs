//! Streams made by a function that sends their items.

use futures::channel::mpsc::{Receiver, Sender, channel as pair};
use futures::{Stream, StreamExt, stream};

/// The items that `run` sends. It runs only while the stream is polled, and
/// dropping the stream ends it. The channel holds `size` items, then sending
/// waits.
pub fn channel<T>(size: usize, run: impl AsyncFnOnce(Sender<T>)) -> impl Stream<Item = T> {
    let (sender, items): (_, Receiver<T>) = pair(size);
    let runner = stream::once(run(sender)).filter_map(async |()| None);
    stream::select(items, runner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::SinkExt;

    #[test]
    fn ends_with_the_function() {
        let items = channel(1, async |mut output| {
            for n in 0..5 {
                let _ = output.send(n).await;
            }
        });
        let items: Vec<_> = futures::executor::block_on(items.collect());
        assert_eq!(items, [0, 1, 2, 3, 4]);
    }
}
