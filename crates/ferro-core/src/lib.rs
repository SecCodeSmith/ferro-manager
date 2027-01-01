//! Safe file jobs for the Ferro file manager.
//!
//! [`Engine::plan`] finds out what a job would do without changing a file. [`Engine::start`] runs
//! the plan on its own thread and returns a [`Job`] to watch, pause, cancel and answer.
//!
//! ```no_run
//! use ferro_core::{Config, Engine, Options, Request};
//!
//! # fn main() -> Result<(), ferro_core::Error> {
//! let engine = Engine::open(Config::from_env()?)?;
//! let plan = engine.plan(Request::Copy {
//!     sources: vec!["/home/me/report.pdf".into()],
//!     target: "/media/usb".into(),
//! })?;
//! let report = engine.start(plan, Options::default())?.wait();
//! println!("{} done, {} failed", report.done(), report.failed());
//! # Ok(())
//! # }
//! ```
//!
//! The behaviour is specified in `openspec/changes/add-file-operations`, and for Windows in
//! `openspec/changes/add-windows`.

#[cfg(not(any(target_os = "linux", windows)))]
compile_error!("ferro-core supports Linux and Windows only for now");

mod copy;
mod engine;
mod error;
mod fsx;
mod job;
mod journal;
mod plan;
mod recover;
mod sys;
mod trash;
mod undo;
mod worker;

pub use copy::Note;
pub use engine::{Config, Engine, Interrupted};
pub use error::{Error, Reason};
pub use fsx::{Kind, Probe, numbered};
pub use job::{
    Answer, Event, ItemReport, Job, Options, Outcome, Phase, Progress, Question, Report,
};
pub use journal::{JobState, JobSummary};
pub use plan::{
    Conflict, FileInfo, JobKind, Plan, Problem, Request, Status, check_name, order_renames,
};
pub use trash::TrashEntry;
