//! UID-scoped inbox operations and their results. All folder/detail actions are serialized.
use crate::mail::{Account, Item};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Folder {
    Trash,
    #[default]
    Inbox,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Action {
    Load,
    ReadAll,
    Move { uid: u32 },
    Read { uid: u32, seen: bool },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub action: Action,
    pub account: Account,
    pub validity: Option<u32>,
    pub folder: Folder,
    pub extra: Vec<(u32, u32)>,
    pub known: Vec<u32>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub entries: Vec<(u32, bool)>,
    pub items: Vec<Item>,
    pub validity: u32,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completed {
    pub result: Result<Snapshot, String>,
    pub request: Request,
}
#[cfg(windows)]
mod protocol;
#[cfg(windows)]
use std::{
    collections::VecDeque,
    sync::{
        mpsc::{self, Receiver, Sender},
        Arc, Mutex,
    },
};
#[cfg(windows)]
#[derive(Default)]
struct Queue {
    pending: VecDeque<Request>,
    running: bool,
}
#[cfg(windows)]
pub struct Dispatcher {
    queue: Arc<Mutex<Queue>>,
    out: Sender<Completed>,
}
#[cfg(windows)]
impl Dispatcher {
    pub fn send(&self, request: Request) {
        let mut gate = self.queue.lock().unwrap_or_else(|p| p.into_inner());
        gate.pending.push_back(request);
        if gate.running {
            return;
        }
        gate.running = true;
        let queue = Arc::clone(&self.queue);
        let responses = self.out.clone();
        let worker = std::thread::Builder::new()
            .name("capsule-mail-actions".into())
            .stack_size(512 * 1024)
            .spawn(move || loop {
                let request = {
                    let mut jobs = queue.lock().unwrap_or_else(|p| p.into_inner());
                    match jobs.pending.pop_front() {
                        Some(r) => r,
                        None => {
                            jobs.running = false;
                            break;
                        }
                    }
                };
                let result = protocol::run(&request);
                let _ = responses.send(Completed { request, result });
            });
        if worker.is_err() {
            gate.running = false;
            for request in gate.pending.drain(..) {
                let _ = self.out.send(Completed {
                    request,
                    result: Err(crate::tr!(
                        "暂时无法启动邮箱任务，请重试",
                        "Could not start the mail operation. Try again."
                    )
                    .into()),
                });
            }
        }
    }
}
#[cfg(windows)]
pub fn start() -> (Dispatcher, Receiver<Completed>) {
    let (out, inbox) = mpsc::channel();
    (
        Dispatcher {
            queue: Arc::default(),
            out,
        },
        inbox,
    )
}
