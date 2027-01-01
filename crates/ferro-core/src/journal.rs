//! The record of every job, in one private SQLite file.

use std::ffi::OsStr;
use std::fs::{DirBuilder, File, OpenOptions};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, Row, params};
use rustix::fs::{FlockOperation, flock};

use crate::error::Error;
use crate::fsx::{Ident, Probe};
use crate::plan::{Action, Item, JobKind, Status};

const KEEP: Duration = Duration::from_secs(30 * 24 * 60 * 60);

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS jobs (
    id INTEGER PRIMARY KEY, kind INTEGER NOT NULL, state INTEGER NOT NULL,
    created INTEGER NOT NULL, finished INTEGER, verify INTEGER NOT NULL,
    target BLOB, total INTEGER NOT NULL, undoes INTEGER, undone INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE TABLE IF NOT EXISTS items (
    job INTEGER NOT NULL REFERENCES jobs(id) ON DELETE CASCADE, idx INTEGER NOT NULL,
    action INTEGER NOT NULL, source BLOB NOT NULL, target BLOB, final BLOB,
    parent INTEGER, end INTEGER NOT NULL, remove_source INTEGER NOT NULL, undoes INTEGER,
    ino INTEGER NOT NULL, mode INTEGER NOT NULL, size INTEGER NOT NULL,
    mtime_s INTEGER NOT NULL, mtime_ns INTEGER NOT NULL, links INTEGER NOT NULL,
    status INTEGER NOT NULL DEFAULT 0, reason TEXT,
    PRIMARY KEY (job, idx)
) STRICT, WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS steps (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    job INTEGER NOT NULL REFERENCES jobs(id) ON DELETE CASCADE, idx INTEGER NOT NULL,
    op INTEGER NOT NULL, a BLOB NOT NULL, b BLOB,
    ino INTEGER, mode INTEGER, size INTEGER, mtime_s INTEGER, mtime_ns INTEGER,
    state INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX IF NOT EXISTS steps_by_job ON steps (job, idx, id);
PRAGMA user_version = 1;
";

/// One change to the file system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Op {
    /// Create the temporary item `a`.
    Temp = 1,
    /// Rename the complete temporary item `a` to `b`.
    Place = 2,
    /// Rename the item `a` to `b`.
    Rename = 3,
    /// Move `a` to the trash place `b`.
    Trash = 4,
    /// Move `a` from trash to `b`.
    Restore = 5,
    /// Create the folder `a`.
    Folder = 6,
    /// Remove the source `a` after its copy is in place, or for a permanent delete.
    Remove = 7,
}

impl Op {
    fn from_number(n: i64) -> Option<Self> {
        use Op::{Folder, Place, Remove, Rename, Restore, Temp, Trash};
        [Temp, Place, Rename, Trash, Restore, Folder, Remove].into_iter().find(|op| *op as i64 == n)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StepState {
    Intended = 0,
    Done = 1,
    /// It did not happen, or recovery reversed it.
    Reversed = 2,
}

#[derive(Debug, Clone)]
pub(crate) struct Step {
    pub id: i64,
    pub item: usize,
    pub op: Op,
    pub a: PathBuf,
    pub b: Option<PathBuf>,
    pub ident: Option<Ident>,
    pub state: StepState,
}

/// What a recorded job is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobState {
    /// It runs, or its process died and it was not recovered yet.
    Running = 0,
    /// It ended normally.
    Finished = 1,
    /// The caller cancelled it.
    Cancelled = 2,
    /// It was stopped by a crash or an error, and can be continued.
    Interrupted = 3,
}

impl JobState {
    fn from_number(n: i64) -> Self {
        match n {
            1 => Self::Finished,
            2 => Self::Cancelled,
            3 => Self::Interrupted,
            _ => Self::Running,
        }
    }
}

/// A job in the history.
#[derive(Debug, Clone)]
pub struct JobSummary {
    /// The job's number.
    pub id: i64,
    /// What it does.
    pub kind: JobKind,
    /// How it ended.
    pub state: JobState,
    /// When it started.
    pub started: SystemTime,
    /// The top items the caller chose.
    pub sources: Vec<PathBuf>,
    /// The target folder, for copy and move, or the new path, for rename.
    pub target: Option<PathBuf>,
    /// All planned items.
    pub total: usize,
    /// Items that were done.
    pub done: usize,
    /// Items that were skipped.
    pub skipped: usize,
    /// Items that failed.
    pub failed: usize,
    /// Whether it was undone.
    pub undone: bool,
    /// Whether undo can reverse something.
    pub can_undo: bool,
}

/// Holds the job for this process. The kernel releases it when the process dies.
#[derive(Debug)]
pub(crate) struct JobLock {
    file: File,
    path: PathBuf,
}

impl JobLock {
    /// `None` if another process holds the job.
    pub fn try_acquire(state_dir: &Path, id: i64) -> Result<Option<Self>, Error> {
        let path = state_dir.join("locks").join(format!("{id:x}"));
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(&path)
            .map_err(|e| Error::Journal(e.to_string()))?;
        match flock(&file, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => Ok(Some(Self { file, path })),
            Err(rustix::io::Errno::WOULDBLOCK) => Ok(None),
            Err(e) => Err(Error::Journal(std::io::Error::from(e).to_string())),
        }
    }

    /// Removes the lock file too. Only for jobs that can never run again.
    pub fn release_and_remove(self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

impl Drop for JobLock {
    /// Closing the file is not enough: a program that is being started right now by another
    /// thread has a copy of it for a moment, and would keep the lock.
    fn drop(&mut self) {
        let _ = flock(&self.file, FlockOperation::Unlock);
    }
}

/// The new facts that are written together with the next intended step.
enum Fact {
    Step(i64, StepState),
    Made(i64, Ident),
    Final(usize, PathBuf),
    Item(usize, Status, Option<String>),
}

/// A job as the journal stores it before the work begins.
#[derive(Clone, Copy)]
pub(crate) struct NewJob<'a> {
    pub id: i64,
    pub kind: JobKind,
    pub verify: bool,
    pub target: Option<&'a Path>,
    /// The job that this one reverses.
    pub undoes: Option<i64>,
    pub items: &'a [Item],
}

pub(crate) struct Journal {
    db: Connection,
    probe: Probe,
    waiting: Vec<Fact>,
}

fn path_to_blob(path: &Path) -> &[u8] {
    path.as_os_str().as_bytes()
}

fn path(bytes: Vec<u8>) -> PathBuf {
    std::ffi::OsString::from_vec(bytes).into()
}

fn to_unix_millis(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

impl Journal {
    pub fn open(state_dir: &Path, probe: &Probe) -> Result<Self, Error> {
        let io = |e: std::io::Error| Error::Journal(e.to_string());
        let mut builder = DirBuilder::new();
        builder.recursive(true).mode(0o700).create(state_dir.join("locks")).map_err(io)?;
        let file = state_dir.join("journal.db");
        // SQLite gives its helper files the permissions of the main file, so that comes first.
        let handle = OpenOptions::new().create(true).append(true).mode(0o600).open(&file);
        let handle = handle.map_err(io)?;
        if handle.metadata().map_err(io)?.permissions().mode() & 0o077 != 0 {
            handle.set_permissions(PermissionsExt::from_mode(0o600)).map_err(io)?;
        }
        let db = Connection::open(&file)?;
        db.busy_timeout(Duration::from_secs(10))?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "FULL")?;
        db.pragma_update(None, "foreign_keys", true)?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        match version {
            0 => db.execute_batch(&format!("BEGIN IMMEDIATE; {SCHEMA} COMMIT;"))?,
            1 => {}
            _ => return Err(Error::Journal("it was written by a newer Ferro".into())),
        }
        Ok(Self { db, probe: probe.clone(), waiting: Vec::new() })
    }

    /// Local time as the trash specification wants it. SQLite knows the time zone rules.
    pub fn local_time(&self) -> Result<String, Error> {
        let sql = "SELECT strftime('%Y-%m-%dT%H:%M:%S', 'now', 'localtime')";
        Ok(self.db.query_row(sql, [], |r| r.get(0))?)
    }

    pub fn remove_old(&self, now: SystemTime) -> Result<(), Error> {
        let limit = to_unix_millis(now) - i64::try_from(KEEP.as_millis()).unwrap_or(i64::MAX);
        self.db
            .execute("DELETE FROM jobs WHERE state IN (1, 2) AND finished < ?1", params![limit])?;
        Ok(())
    }

    /// Stores a job with all its items, before its first step.
    pub fn store_job(&mut self, job: &NewJob) -> Result<(), Error> {
        let NewJob { id, kind, verify, target, undoes, items } = *job;
        self.hit_write_probe()?;
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO jobs (id, kind, state, created, verify, target, total, undoes)
             VALUES (?1, ?2, 0, ?3, ?4, ?5, ?6, ?7)",
            params![
                id,
                kind as i64,
                to_unix_millis(SystemTime::now()),
                verify,
                target.map(path_to_blob),
                items.len(),
                undoes
            ],
        )?;
        {
            let mut insert = tx.prepare(
                "INSERT INTO items (job, idx, action, source, target, parent, end, remove_source,
                 undoes, ino, mode, size, mtime_s, mtime_ns, links)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            )?;
            for (index, item) in items.iter().enumerate() {
                let i = &item.ident;
                insert.execute(params![
                    id,
                    index,
                    item.action as i64,
                    path_to_blob(&item.source),
                    item.target.as_deref().map(path_to_blob),
                    item.parent,
                    item.end,
                    item.remove_source,
                    item.undoes,
                    i.ino.cast_signed(),
                    i.mode,
                    i.size.cast_signed(),
                    i.mtime_s,
                    i.mtime_ns,
                    i.links.cast_signed(),
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    fn hit_write_probe(&self) -> Result<(), Error> {
        self.probe
            .hit("journal.write", Path::new(""))
            .map_err(|e| Error::Journal(std::io::Error::from(e).to_string()))
    }

    /// Stores an intended step on disk, together with all results since the last one.
    pub fn store_intended_step(
        &mut self,
        job: i64,
        item: usize,
        op: Op,
        a: &Path,
        b: Option<&Path>,
        ident: Option<&Ident>,
    ) -> Result<i64, Error> {
        self.hit_write_probe()?;
        let waiting = std::mem::take(&mut self.waiting);
        let tx = self.db.transaction()?;
        write_facts(&tx, job, waiting)?;
        tx.prepare_cached(
            "INSERT INTO steps (job, idx, op, a, b, ino, mode, size, mtime_s, mtime_ns)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        )?
        .execute(params![
            job,
            item,
            op as i64,
            path_to_blob(a),
            b.map(path_to_blob),
            ident.map(|i| i.ino.cast_signed()),
            ident.map(|i| i.mode),
            ident.map(|i| i.size.cast_signed()),
            ident.map(|i| i.mtime_s),
            ident.map(|i| i.mtime_ns),
        ])?;
        let id = tx.last_insert_rowid();
        tx.commit()?;
        Ok(id)
    }

    /// Results wait for the next intended step. If the process dies first, recovery finds the
    /// truth in the file system, so nothing is lost and the disk is flushed half as often.
    pub fn set_step_state(&mut self, id: i64, state: StepState) {
        self.waiting.push(Fact::Step(id, state));
    }

    /// A folder was created, and this is what it looks like.
    pub fn set_created_folder(&mut self, id: i64, ident: Ident) {
        self.waiting.push(Fact::Made(id, ident));
    }

    pub fn set_final_path(&mut self, item: usize, path: &Path) {
        self.waiting.push(Fact::Final(item, path.to_path_buf()));
    }

    pub fn set_item_status(&mut self, item: usize, status: Status, reason: Option<String>) {
        self.waiting.push(Fact::Item(item, status, reason));
    }

    pub fn write_waiting_facts(&mut self, job: i64) -> Result<(), Error> {
        self.hit_write_probe()?;
        let waiting = std::mem::take(&mut self.waiting);
        let tx = self.db.transaction()?;
        write_facts(&tx, job, waiting)?;
        tx.commit()?;
        Ok(())
    }

    pub fn finish_job(&mut self, job: i64, state: JobState) -> Result<(), Error> {
        self.write_waiting_facts(job)?;
        self.db.execute(
            "UPDATE jobs SET state = ?2, finished = ?3 WHERE id = ?1",
            params![job, state as i64, to_unix_millis(SystemTime::now())],
        )?;
        if state == JobState::Finished {
            self.db.execute(
                "UPDATE jobs SET undone = 1 WHERE id = (SELECT undoes FROM jobs WHERE id = ?1)",
                params![job],
            )?;
        }
        Ok(())
    }

    pub fn set_job_state(&self, job: i64, state: JobState) -> Result<(), Error> {
        self.db.execute("UPDATE jobs SET state = ?2 WHERE id = ?1", params![job, state as i64])?;
        Ok(())
    }

    pub fn read_job_state(&self, job: i64) -> Result<Option<JobState>, Error> {
        let sql = "SELECT state FROM jobs WHERE id = ?1";
        let state: Option<i64> = self.db.query_row(sql, [job], |r| r.get(0)).optional()?;
        Ok(state.map(JobState::from_number))
    }

    pub fn list_jobs_in_state(&self, state: JobState) -> Result<Vec<i64>, Error> {
        let mut query = self.db.prepare("SELECT id FROM jobs WHERE state = ?1 ORDER BY id")?;
        let ids = query.query_map([state as i64], |r| r.get(0))?.collect::<Result<_, _>>()?;
        Ok(ids)
    }

    /// What is needed to continue a job: its kind, checking, and target folder.
    pub fn read_job_header(&self, job: i64) -> Result<(JobKind, bool, Option<PathBuf>), Error> {
        let sql = "SELECT kind, verify, target FROM jobs WHERE id = ?1";
        let row = self.db.query_row(sql, [job], |r| {
            Ok((r.get::<_, i64>(0)?, r.get(1)?, r.get::<_, Option<Vec<u8>>>(2)?))
        });
        let (kind, verify, target) = row.optional()?.ok_or(Error::NoSuchJob)?;
        let kind = JobKind::from_number(kind).ok_or(Error::NoSuchJob)?;
        Ok((kind, verify, target.map(path)))
    }

    pub fn read_items(&self, job: i64) -> Result<Vec<Item>, Error> {
        let mut query = self.db.prepare(
            "SELECT action, source, target, final, parent, end, remove_source, undoes, ino, mode,
             size, mtime_s, mtime_ns, links, status, reason FROM items WHERE job = ?1 ORDER BY idx",
        )?;
        let rows = query.query_map([job], |r| {
            Ok(Item {
                action: Action::from_number(r.get(0)?).unwrap_or(Action::Special),
                source: path(r.get(1)?),
                target: r.get::<_, Option<Vec<u8>>>(2)?.map(path),
                placed: r.get::<_, Option<Vec<u8>>>(3)?.map(path),
                parent: r.get(4)?,
                end: r.get(5)?,
                remove_source: r.get(6)?,
                undoes: r.get(7)?,
                ident: row_ident(r, 8)?.unwrap_or_else(empty_ident),
                status: Status::from_number(r.get(14)?),
                reason: r.get(15)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn read_steps(&self, job: i64) -> Result<Vec<Step>, Error> {
        let mut query = self.db.prepare(
            "SELECT id, idx, op, a, b, state, ino, mode, size, mtime_s, mtime_ns
             FROM steps WHERE job = ?1 ORDER BY id",
        )?;
        let rows = query.query_map([job], |r| {
            let state = match r.get::<_, i64>(5)? {
                0 => StepState::Intended,
                1 => StepState::Done,
                _ => StepState::Reversed,
            };
            Ok(Step {
                id: r.get(0)?,
                item: r.get(1)?,
                op: Op::from_number(r.get(2)?).ok_or(rusqlite::Error::InvalidQuery)?,
                a: path(r.get(3)?),
                b: r.get::<_, Option<Vec<u8>>>(4)?.map(path),
                ident: row_ident(r, 6)?,
                state,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn read_history(&self, limit: usize) -> Result<Vec<JobSummary>, Error> {
        let mut query = self.db.prepare(
            "SELECT id, kind, state, created, target, total, undone,
               (SELECT count(*) FROM items WHERE job = jobs.id AND status = 1),
               (SELECT count(*) FROM items WHERE job = jobs.id AND status = 2),
               (SELECT count(*) FROM items WHERE job = jobs.id AND status = 3),
               EXISTS (SELECT 1 FROM steps WHERE job = jobs.id AND state = 1 AND op IN (2, 3, 4, 6))
             FROM jobs ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = query.query_map([limit], |r| {
            let kind = JobKind::from_number(r.get(1)?).ok_or(rusqlite::Error::InvalidQuery)?;
            let state = JobState::from_number(r.get(2)?);
            let created: i64 = r.get(3)?;
            let (undone, changed): (bool, bool) = (r.get(6)?, r.get(10)?);
            Ok(JobSummary {
                id: r.get(0)?,
                kind,
                state,
                started: UNIX_EPOCH + Duration::from_millis(created.unsigned_abs()),
                sources: Vec::new(),
                target: r.get::<_, Option<Vec<u8>>>(4)?.map(path),
                total: r.get(5)?,
                done: r.get(7)?,
                skipped: r.get(8)?,
                failed: r.get(9)?,
                undone,
                can_undo: kind.can_undo() && state != JobState::Running && !undone && changed,
            })
        })?;
        let mut jobs = rows.collect::<Result<Vec<_>, _>>()?;
        let mut tops = self.db.prepare(
            "SELECT source FROM items WHERE job = ?1 AND parent IS NULL ORDER BY idx LIMIT 1000",
        )?;
        for job in &mut jobs {
            job.sources =
                tops.query_map([job.id], |r| r.get(0).map(path))?.collect::<Result<_, _>>()?;
        }
        Ok(jobs)
    }
}

fn write_facts(tx: &Connection, job: i64, facts: Vec<Fact>) -> Result<(), Error> {
    for fact in facts {
        match fact {
            Fact::Step(id, state) => tx
                .prepare_cached("UPDATE steps SET state = ?2 WHERE id = ?1")?
                .execute(params![id, state as i64])?,
            Fact::Made(id, ident) => tx
                .prepare_cached("UPDATE steps SET state = 1, ino = ?2, mode = ?3 WHERE id = ?1")?
                .execute(params![id, ident.ino.cast_signed(), ident.mode])?,
            Fact::Final(item, path) => tx
                .prepare_cached("UPDATE items SET final = ?3 WHERE job = ?1 AND idx = ?2")?
                .execute(params![job, item, path_to_blob(&path)])?,
            Fact::Item(item, status, reason) => {
                tx.prepare_cached(
                    "UPDATE items SET status = ?3, reason = ?4 WHERE job = ?1 AND idx = ?2",
                )?
                .execute(params![job, item, status as i64, reason])?;
                if status == Status::Done {
                    tx.prepare_cached(
                        "UPDATE steps SET state = 2 WHERE id =
                         (SELECT undoes FROM items WHERE job = ?1 AND idx = ?2)",
                    )?
                    .execute(params![job, item])?;
                }
                0
            }
        };
    }
    Ok(())
}

fn empty_ident() -> Ident {
    Ident { dev: 0, ino: 0, mode: 0, size: 0, mtime_s: 0, mtime_ns: 0, links: 1, weak: false }
}

fn row_ident(row: &Row<'_>, at: usize) -> rusqlite::Result<Option<Ident>> {
    let Some(ino) = row.get::<_, Option<i64>>(at)? else { return Ok(None) };
    Ok(Some(Ident {
        ino: ino.cast_unsigned(),
        mode: row.get(at + 1)?,
        size: row.get::<_, Option<i64>>(at + 2)?.unwrap_or(0).cast_unsigned(),
        mtime_s: row.get::<_, Option<i64>>(at + 3)?.unwrap_or(0),
        mtime_ns: row.get::<_, Option<i64>>(at + 4)?.unwrap_or(0),
        ..empty_ident()
    }))
}

/// The state folder from the environment, following the XDG rules.
pub(crate) fn xdg(variable: &str, fallback: &str) -> Option<PathBuf> {
    let usable = |value: &OsStr| Path::new(value).is_absolute();
    std::env::var_os(variable)
        .filter(|value| usable(value))
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(fallback)))
        .filter(|path| path.is_absolute())
}
