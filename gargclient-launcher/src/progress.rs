//! Progress events, shared by the CLI and the GUI.

use std::sync::Arc;

#[derive(Clone, Debug)]
pub enum Event {
    /// A new stage started ("Downloading libraries").
    Stage(String),
    /// Progress inside the current stage.
    Progress { done: u64, total: u64 },
    /// A log line (launcher or game output).
    Log(String),
    /// The Microsoft sign-in needs the user to enter a code.
    DeviceCode { url: String, code: String },
    /// The game (or Garg Rust) started/stopped running.
    Running(bool),
}

pub type Reporter = Arc<dyn Fn(Event) + Send + Sync>;

pub fn stdout_reporter() -> Reporter {
    Arc::new(|e| match e {
        Event::Stage(s) => println!("==> {s}"),
        Event::Progress { done, total } => {
            if total > 0 && (done == total || done % 200 == 0) {
                println!("    {done}/{total}");
            }
        }
        Event::Log(l) => println!("{l}"),
        Event::DeviceCode { url, code } => {
            println!("\nSign in: open {url} and enter the code {code}\n");
        }
        Event::Running(_) => {}
    })
}
