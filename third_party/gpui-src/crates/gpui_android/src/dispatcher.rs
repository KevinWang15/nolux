//! Dispatch foreground tasks and timers from the render looper. Waking the
//! looper is thread-safe, and running a task never holds a queue lock.

use gpui::{
    PlatformDispatcher, Priority, PriorityQueueReceiver, PriorityQueueSender, RunnableVariant,
};
use parking_lot::Mutex;
use std::{
    sync::Arc,
    thread::{self, ThreadId},
    time::{Duration, Instant},
};

pub(crate) struct AndroidDispatcher {
    owner: ThreadId,
    foreground: PriorityQueueSender<RunnableVariant>,
    ready: PriorityQueueReceiver<RunnableVariant>,
    background: PriorityQueueSender<RunnableVariant>,
    timers: Mutex<Vec<(Instant, RunnableVariant)>>,
}

impl AndroidDispatcher {
    pub fn new() -> Arc<Self> {
        let (foreground, ready) = PriorityQueueReceiver::new();
        let (background, workers) = PriorityQueueReceiver::<RunnableVariant>::new();
        for i in 0..thread::available_parallelism().map_or(2, |n| n.get().max(2)) {
            let worker = workers.clone();
            thread::Builder::new()
                .name(format!("gpui-worker-{i}"))
                .spawn(move || {
                    for runnable in worker.iter() {
                        runnable.run();
                    }
                })
                .expect("start GPUI background worker");
        }
        Arc::new(Self {
            owner: thread::current().id(),
            foreground,
            ready,
            background,
            timers: Mutex::default(),
        })
    }

    pub fn next_delayed_due(&self) -> Option<Instant> {
        self.timers.lock().last().map(|(due, _)| *due)
    }

    pub fn poll(&self) {
        let now = Instant::now();
        {
            let mut tasks = self.timers.lock();
            while tasks.last().is_some_and(|(due, _)| *due <= now) {
                let (_, task) = tasks.pop().unwrap();
                self.dispatch(task, Priority::Medium);
            }
        }
        for runnable in self.ready.clone().try_iter().flatten() {
            runnable.run();
        }
    }
}

impl PlatformDispatcher for AndroidDispatcher {
    fn is_main_thread(&self) -> bool {
        self.owner == thread::current().id()
    }

    fn dispatch(&self, task: RunnableVariant, priority: Priority) {
        let _ = self.background.send(priority, task);
    }

    fn dispatch_on_main_thread(&self, task: RunnableVariant, priority: Priority) {
        // Local work can only be dropped on the owning thread.
        if let Err(task) = self.foreground.send(priority, task) {
            std::mem::forget(task);
        }
        super::frame_source::wake();
    }

    fn dispatch_after(&self, delay: Duration, task: RunnableVariant) {
        let due = Instant::now() + delay;
        let mut tasks = self.timers.lock();
        let i = tasks.partition_point(|(at, _)| *at > due);
        tasks.insert(i, (due, task));
        drop(tasks);
        super::frame_source::wake();
    }

    fn spawn_realtime(&self, run: Box<dyn FnOnce() + Send>) {
        thread::Builder::new()
            .name("gpui-realtime".into())
            .spawn(run)
            .expect("start GPUI realtime worker");
    }
}
