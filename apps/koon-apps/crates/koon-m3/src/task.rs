//! Background work started by an app's `update`.

use std::time::Duration;

use futures::future::BoxFuture;
use futures::stream::{AbortHandle, BoxStream};
use futures::{FutureExt, Stream, StreamExt};
use tokio::time::MissedTickBehavior;

/// Something only the window can do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowCommand {
    /// Ends the program.
    Exit,
    Minimize,
    /// Asks the compositor to show the window to the user.
    Attention,
}

pub(crate) enum Effect<M> {
    Future(BoxFuture<'static, M>),
    Stream(BoxStream<'static, M>),
    Message(M),
    Window(WindowCommand),
}

/// What to do after a message: futures and streams whose results come back as
/// messages, and window commands. Dropping a task does nothing.
#[must_use = "a task does nothing unless it is returned to the runtime"]
pub struct Task<M>(pub(crate) Vec<Effect<M>>);

impl<M> Task<M> {
    pub fn none() -> Self {
        Self(Vec::new())
    }

    pub fn done(message: M) -> Self {
        Self(vec![Effect::Message(message)])
    }

    pub fn batch(tasks: impl IntoIterator<Item = Self>) -> Self {
        Self(tasks.into_iter().flat_map(|t| t.0).collect())
    }

    pub fn window(command: WindowCommand) -> Self {
        Self(vec![Effect::Window(command)])
    }

    pub fn exit() -> Self {
        Self::window(WindowCommand::Exit)
    }

    /// The window commands in this task, for tests.
    pub fn window_commands(&self) -> Vec<WindowCommand> {
        let command = |e: &Effect<M>| if let Effect::Window(c) = e { Some(c.clone()) } else { None };
        self.0.iter().filter_map(command).collect()
    }
}

impl<M: Send + 'static> Task<M> {
    /// Runs `future` on the tokio runtime and maps its result to a message.
    pub fn perform<T: 'static>(
        future: impl Future<Output = T> + Send + 'static,
        map: impl FnOnce(T) -> M + Send + 'static,
    ) -> Self {
        Self(vec![Effect::Future(future.map(map).boxed())])
    }

    /// Sends `message` after `delay`.
    pub fn after(delay: Duration, message: M) -> Self {
        // The timer has to be made on the runtime, not where the task is made.
        Self::perform(async move { tokio::time::sleep(delay).await }, |()| message)
    }

    /// Sends `message` every `period`, see [`ticks`].
    pub fn every(period: Duration, message: M) -> Self
    where
        M: Clone + Sync,
    {
        Self::run(ticks(period), move |()| message.clone())
    }

    /// Maps each item of `stream` to a message.
    pub fn run<T: 'static>(
        stream: impl Stream<Item = T> + Send + 'static,
        map: impl FnMut(T) -> M + Send + 'static,
    ) -> Self {
        Self(vec![Effect::Stream(stream.map(map).boxed())])
    }
}

/// An item every `period`, the first after one period. A computer that slept
/// does not make up for what it missed.
pub fn ticks(period: Duration) -> impl Stream<Item = ()> + Send + 'static {
    futures::stream::unfold(None, move |timer| async move {
        // Made here, on the runtime, and not where the stream is made.
        let mut timer = timer.unwrap_or_else(|| {
            let mut timer = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
            timer.set_missed_tick_behavior(MissedTickBehavior::Delay);
            timer
        });
        timer.tick().await;
        Some(((), Some(timer)))
    })
}

/// Background work that ends when this is dropped. A message that it has sent
/// already still arrives.
#[derive(Debug)]
pub struct Job(AbortHandle);

impl Drop for Job {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl<M: Send + 'static> Task<M> {
    /// [`Task::run`] until the job is dropped, which drops `stream`.
    pub fn job<T: 'static>(
        stream: impl Stream<Item = T> + Send + 'static,
        map: impl FnMut(T) -> M + Send + 'static,
    ) -> (Self, Job) {
        let (stream, handle) = futures::stream::abortable(stream);
        (Self::run(stream, map), Job(handle))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dropped_job_ends_its_stream() {
        let (mut task, job) = Task::job(futures::stream::repeat(1), |n| n);
        let Some(Effect::Stream(mut stream)) = task.0.pop() else { panic!("a job is a stream") };
        assert_eq!(stream.next().now_or_never(), Some(Some(1)));
        drop(job);
        assert_eq!(stream.next().now_or_never(), Some(None));
    }

    /// `update` runs on the thread of the window, where no runtime is entered.
    #[test]
    fn timers_can_be_made_outside_the_runtime() {
        let start = std::time::Instant::now();
        let period = Duration::from_millis(20);
        let after = Task::after(period, "after").0.pop();
        let every = Task::every(period, "tick").0.pop();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        runtime.block_on(async {
            let Some(Effect::Future(after)) = after else { panic!("a delay is one message") };
            assert_eq!(after.await, "after");
            let Some(Effect::Stream(every)) = every else { panic!("a period is a stream") };
            assert_eq!(every.take(2).collect::<Vec<_>>().await, ["tick"; 2]);
        });
        assert!(start.elapsed() >= 3 * period, "the first tick comes after one period");
    }
}
