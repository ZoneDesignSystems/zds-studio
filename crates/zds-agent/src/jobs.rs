//! Tools run beside the conversation, because some take minutes and many
//! programs give up on a call after one.

use crate::{Answer, Workshop, input};
use serde_json::{Map, Value, json};
use std::{
    collections::HashMap,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, Mutex, atomic::{AtomicU64, Ordering}},
    time::Instant,
};
use zds_core::Control;

#[derive(Default)]
pub(crate) struct Jobs {
    last: AtomicU64,
    /// Those that were handed over as "running".
    running: Mutex<HashMap<u64, Arc<Job>>>,
}

/// One call of a tool.
pub struct Job {
    pub number: u64,
    pub tool: String,
    control: Control,
    started: Instant,
    answer: Mutex<Option<Result<Value, String>>>,
}

impl Job {
    /// The answer, once there is one. It is given only once.
    pub fn take(&self) -> Option<Result<Value, String>> {
        self.answer.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    pub fn cancel(&self) {
        self.control.cancel();
    }

    /// Steps finished and expected so far.
    pub fn progress(&self) -> (usize, usize) {
        (self.control.finished(), self.control.planned())
    }

    fn state(&self) -> Value {
        let (done, all) = self.progress();
        let mut state = json!({
            "status": "running", "job": self.number, "tool": self.tool, "seconds": self.started.elapsed().as_secs(),
            "next": "call check_job with this job number to wait for the result",
        });
        if all > 0 {
            state["percent"] = (100 * done.min(all) / all).into();
        }
        state
    }
}

impl Workshop {
    /// Starts a tool. For `check_job`, gives the job that it asks about.
    pub fn start(self: &Arc<Self>, tool: &str, arguments: Map<String, Value>) -> Result<Arc<Job>, String> {
        if tool == "check_job" {
            return self.running_job(arguments);
        }
        let Some(at) = self.tools().iter().position(|t| t.name == tool) else {
            return Err(format!("there is no tool called {tool}"));
        };
        let job = Arc::new(Job {
            number: self.jobs.last.fetch_add(1, Ordering::Relaxed) + 1,
            tool: tool.to_owned(),
            control: Control::new(self.watcher),
            started: Instant::now(),
            answer: Mutex::new(None),
        });
        let (workshop, own) = (self.clone(), job.clone());
        let work = move || {
            let run = || workshop.tools()[at].run(&workshop, arguments, &own.control);
            // A fault in one tool must not end the whole conversation.
            let answer: Answer = catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|_| input("ZDS Studio had an internal fault in this tool"));
            *own.answer.lock().unwrap_or_else(|e| e.into_inner()) = Some(answer.map_err(|e| e.to_string()));
        };
        // A browser gives the engine one thread, so there it is done before this returns.
        if cfg!(target_family = "wasm") { work() } else { drop(std::thread::spawn(work)) }
        Ok(job)
    }

    /// Keeps a job whose answer is not there yet, and says how to ask for it.
    pub fn keep(&self, job: &Arc<Job>) -> Value {
        self.jobs.running.lock().unwrap_or_else(|e| e.into_inner()).insert(job.number, job.clone());
        job.state()
    }

    fn running_job(&self, arguments: Map<String, Value>) -> Result<Arc<Job>, String> {
        // Some models write numbers as text.
        let number = arguments.get("job").and_then(|v| v.as_u64().or_else(|| v.as_str()?.trim().parse().ok()));
        let Some(number) = number else { return Err("give the number of the job".into()) };
        let job = self.jobs.running.lock().unwrap_or_else(|e| e.into_inner()).remove(&number);
        let job = job.ok_or_else(|| format!("there is no running job {number}; its result was already given, or it never ran"))?;
        if arguments.get("cancel").is_some_and(|v| v == true || v == "true") {
            job.cancel();
        }
        Ok(job)
    }
}
