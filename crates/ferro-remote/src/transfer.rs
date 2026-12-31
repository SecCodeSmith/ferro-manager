//! Copying between this computer and a server.

use std::collections::VecDeque;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use ferro_core::{
    Answer, Error, Event, ItemReport, Kind, Outcome, Phase, Progress, Question, Reason, Report,
    Status,
};

use crate::files::random_name;
use crate::place::Place;
use crate::storage::{Info, SourceStorage, TargetStorage};

#[derive(Default)]
struct Control {
    paused: bool,
    cancelled: bool,
    events: VecDeque<Event>,
    answer: Option<(Answer, bool)>,
    report: Option<Report>,
}

#[derive(Default)]
struct Shared {
    control: Mutex<Control>,
    changed: Condvar,
    progress: Mutex<Progress>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A running copy. Dropping it cancels the copy.
pub struct Transfer {
    shared: Arc<Shared>,
}

impl Drop for Transfer {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl Transfer {
    /// Copies the items into the target folder. With `on_conflict` it does not ask about names
    /// that are in use.
    pub fn start(
        from: &Place,
        sources: Vec<PathBuf>,
        target: &Place,
        on_conflict: Option<Answer>,
    ) -> Result<Self, Error> {
        if from.is_on_same_machine(target) {
            for source in &sources {
                if source.parent() == Some(&target.path) {
                    return Err(Error::SameItem(source.clone()));
                }
                if target.path.starts_with(source) {
                    return Err(Error::IntoItself(source.clone()));
                }
            }
        }
        let shared = Arc::new(Shared::default());
        let worker = Worker {
            shared: Arc::clone(&shared),
            from: from.source_storage(),
            to: target.target_storage(),
            always: on_conflict,
            items: Vec::new(),
        };
        let target = target.path.clone();
        std::thread::spawn(move || worker.run(&sources, &target));
        Ok(Self { shared })
    }

    /// The newest progress.
    pub fn progress(&self) -> Progress {
        lock(&self.shared.progress).clone()
    }

    /// Stops after the current block.
    pub fn pause(&self) {
        lock(&self.shared.control).paused = true;
    }

    /// Goes on after a pause.
    pub fn resume(&self) {
        lock(&self.shared.control).paused = false;
        self.shared.changed.notify_all();
    }

    /// Stops and removes the unfinished file. Finished items stay.
    pub fn cancel(&self) {
        lock(&self.shared.control).cancelled = true;
        self.shared.changed.notify_all();
    }

    /// Answers the open question, or this one and all that follow.
    pub fn answer(&self, answer: Answer, for_all: bool) {
        lock(&self.shared.control).answer = Some((answer, for_all));
        self.shared.changed.notify_all();
    }

    /// The next event, if there is one.
    pub fn try_event(&self) -> Option<Event> {
        lock(&self.shared.control).events.pop_front()
    }

    /// Waits for the next event.
    pub fn event(&self) -> Event {
        let mut control = lock(&self.shared.control);
        loop {
            if let Some(event) = control.events.pop_front() {
                return event;
            }
            control = self.shared.changed.wait(control).unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// The result, after it ended.
    pub fn report(&self) -> Option<Report> {
        lock(&self.shared.control).report.clone()
    }
}

struct Item {
    source: PathBuf,
    /// The position of its folder in the list.
    parent: Option<usize>,
    info: Option<Info>,
    target: Option<PathBuf>,
    status: Status,
    reason: Option<Reason>,
}

struct Worker {
    shared: Arc<Shared>,
    from: Box<dyn SourceStorage>,
    to: Box<dyn TargetStorage>,
    /// The answer for all conflicts.
    always: Option<Answer>,
    items: Vec<Item>,
}

/// What to do with a target name that is in use.
enum Way {
    Use(PathBuf),
    Replace(PathBuf),
}

const BLOCK: usize = 256 * 1024;

impl Worker {
    fn run(mut self, sources: &[PathBuf], target: &Path) {
        for source in sources {
            if let Err(reason) = self.list_source(source) {
                self.add_item(source.clone(), None, None, Some(reason));
            }
        }
        for index in 0..self.items.len() {
            if self.items[index].status == Status::Pending {
                let result = self.wait_while_paused().and_then(|()| self.copy_item(index, target));
                let item = &mut self.items[index];
                match result {
                    Ok(path) => {
                        item.target = Some(path);
                        item.status = Status::Done;
                    }
                    Err(reason) => {
                        let left_out = matches!(reason, Reason::Chosen | Reason::Cancelled);
                        item.status = if left_out { Status::Skipped } else { Status::Failed };
                        item.reason = Some(reason);
                    }
                }
            }
            lock(&self.shared.progress).items_done = index + 1;
        }
        let items = self.items.into_iter().map(|item| ItemReport {
            source: item.source,
            target: item.target,
            status: item.status,
            reason: item.reason,
            notes: Vec::new(),
        });
        let items: Vec<ItemReport> = items.collect();
        lock(&self.shared.progress).phase = Phase::Ended;
        let mut control = lock(&self.shared.control);
        // A cancel that came after the last item changed nothing.
        let stopped = items.iter().any(|item| item.reason == Some(Reason::Cancelled));
        let outcome = if stopped { Outcome::Cancelled } else { Outcome::Finished };
        control.report = Some(Report { outcome, items });
        control.events.push_back(Event::Ended);
        self.shared.changed.notify_all();
    }

    fn add_item(
        &mut self,
        source: PathBuf,
        parent: Option<usize>,
        info: Option<Info>,
        reason: Option<Reason>,
    ) {
        let mut progress = lock(&self.shared.progress);
        progress.items_total += 1;
        if let Some((info, _)) = &info
            && info.kind == Kind::File
        {
            progress.bytes_total += info.size;
        }
        drop(progress);
        let status = if reason.is_some() { Status::Failed } else { Status::Pending };
        self.items.push(Item { source, parent, info, target: None, status, reason });
    }

    /// Lists everything first, so that the progress is right and a copy never sees its own files.
    fn list_source(&mut self, source: &Path) -> Result<(), Reason> {
        let info = self.from.read_info(source)?.ok_or(Reason::NotFound)?;
        let mut open = vec![(source.to_path_buf(), None, info)];
        while let Some((path, parent, info)) = open.pop() {
            if lock(&self.shared.control).cancelled {
                self.add_item(path, parent, None, None);
                return Ok(());
            }
            let index = self.items.len();
            self.add_item(path.clone(), parent, Some(info), None);
            if info.0.kind != Kind::Folder {
                continue;
            }
            match self.from.list_folder(&path) {
                Ok(mut children) => {
                    children.sort_by(|a, b| b.0.cmp(&a.0));
                    let children = children.into_iter();
                    open.extend(children.map(|(path, info)| (path, Some(index), info)));
                }
                Err(reason) => {
                    self.items[index].status = Status::Failed;
                    self.items[index].reason = Some(reason);
                }
            }
        }
        Ok(())
    }

    /// Waits while the transfer is paused.
    fn wait_while_paused(&self) -> Result<(), Reason> {
        if self.from.is_lost() || self.to.is_lost() {
            return Err(Reason::System(crate::Error::Lost.to_string()));
        }
        let mut control = lock(&self.shared.control);
        while control.paused && !control.cancelled {
            lock(&self.shared.progress).phase = Phase::Paused;
            control = self.shared.changed.wait(control).unwrap_or_else(PoisonError::into_inner);
        }
        if control.cancelled {
            return Err(Reason::Cancelled);
        }
        lock(&self.shared.progress).phase = Phase::Running;
        Ok(())
    }

    fn copy_item(&mut self, index: usize, root: &Path) -> Result<PathBuf, Reason> {
        let item = &self.items[index];
        let source = item.source.clone();
        let info = item.info.ok_or(Reason::Cancelled)?;
        lock(&self.shared.progress).current.clone_from(&source);
        let folder = match item.parent {
            None => root.to_path_buf(),
            Some(parent) => {
                let parent = &self.items[parent];
                match (&parent.target, &parent.reason) {
                    (Some(path), _) => path.clone(),
                    // Leaving out a folder leaves out everything in it.
                    (None, Some(Reason::Chosen)) => return Err(Reason::Chosen),
                    (None, _) => return Err(Reason::Parent),
                }
            }
        };
        let target = folder.join(source.file_name().ok_or(Reason::NotFound)?);
        match info.0.kind {
            Kind::Folder => self.copy_folder(&source, &info, target),
            Kind::File => self.copy_file(&source, &info, &folder, target),
            Kind::Link => Err(Reason::System("links are not copied between computers".into())),
            Kind::Special => Err(Reason::Special),
        }
    }

    fn copy_folder(
        &mut self,
        source: &Path,
        info: &Info,
        mut target: PathBuf,
    ) -> Result<PathBuf, Reason> {
        loop {
            match self.to.create_folder(&target, info.1) {
                Ok(()) => return Ok(target),
                Err(Reason::Exists) => {}
                Err(reason) => return Err(reason),
            }
            match self.to.read_info(&target)? {
                Some((there, _)) if there.kind == Kind::Folder => return Ok(target),
                Some(there) => match self.decide_conflict(source, info, &target, &there)? {
                    Way::Use(path) => target = path,
                    Way::Replace(_) => return Err(Reason::Exists),
                },
                None => {}
            }
        }
    }

    fn copy_file(
        &mut self,
        source: &Path,
        info: &Info,
        folder: &Path,
        target: PathBuf,
    ) -> Result<PathBuf, Reason> {
        // Ask before the slow part.
        let mut way = match self.to.read_info(&target)? {
            Some(there) => self.decide_conflict(source, info, &target, &there)?,
            None => Way::Use(target),
        };
        let name = |end| random_name(end).map_err(|e| Reason::System(e.to_string()));
        let part = folder.join(name("part")?);
        let before = lock(&self.shared.progress).bytes_done;
        let result = self.copy_content(source, info, &part).and_then(|()| {
            loop {
                match &way {
                    Way::Use(path) => match self.to.rename_without_replacing(&part, path) {
                        Ok(()) => return Ok(path.clone()),
                        // Somebody was faster and took the name.
                        Err(Reason::Exists) => {
                            if let Some(there) = self.to.read_info(path)? {
                                way = self.decide_conflict(source, info, path, &there)?;
                            }
                        }
                        Err(reason) => return Err(reason),
                    },
                    Way::Replace(path) => {
                        self.replace_file(&part, path, &folder.join(name("old")?))?;
                        return Ok(path.clone());
                    }
                }
            }
        });
        result.map_err(|reason| {
            lock(&self.shared.progress).bytes_done = before + info.0.size;
            // Only a file that this transfer created has this name.
            match self.to.remove_file(&part) {
                Err(_) if self.to.is_lost() => Reason::System(format!(
                    "the connection was lost. The server may still have an unfinished file, {}",
                    part.display()
                )),
                _ => reason,
            }
        })
    }

    /// Copies the content into a new file, checks it and gives it permissions and time.
    fn copy_content(&self, source: &Path, info: &Info, part: &Path) -> Result<(), Reason> {
        let same = |now: &Option<Info>| now.as_ref().is_some_and(|now| now.0 == info.0);
        if !same(&self.from.read_info(source)?) {
            return Err(Reason::Changed);
        }
        let mut input = self.from.open_file(source)?;
        let mut output = self.to.create_file(part)?;
        let mut buffer = vec![0; BLOCK];
        let mut size = 0;
        loop {
            self.wait_while_paused()?;
            let count = input.read_block(&mut buffer)?;
            if count == 0 {
                break;
            }
            output.write_block(&buffer[..count])?;
            size += count as u64;
            if size > info.0.size {
                return Err(Reason::Changed);
            }
            lock(&self.shared.progress).bytes_done += count as u64;
        }
        output.finish()?;
        if size != info.0.size || !same(&self.from.read_info(source)?) {
            return Err(Reason::Changed);
        }
        match self.to.read_info(part)? {
            Some((arrived, _)) if arrived.size == size => {}
            _ => return Err(Reason::Checksum),
        }
        self.to.apply_info(part, info);
        Ok(())
    }

    /// Puts the old file aside before the new one gets its name, so one of them always exists.
    fn replace_file(&self, part: &Path, target: &Path, aside: &Path) -> Result<(), Reason> {
        self.to.rename_without_replacing(target, aside)?;
        if let Err(reason) = self.to.rename_without_replacing(part, target) {
            return match self.to.rename_without_replacing(aside, target) {
                Ok(()) => Err(reason),
                Err(_) => Err(Reason::System(format!(
                    "{reason}. The old file is now named {}",
                    aside.display()
                ))),
            };
        }
        self.to.remove_file(aside).map_err(|reason| {
            Reason::System(format!(
                "the new file is there, but the old one is left as {}: {reason}",
                aside.display()
            ))
        })
    }

    fn decide_conflict(
        &mut self,
        source: &Path,
        info: &Info,
        target: &Path,
        there: &Info,
    ) -> Result<Way, Reason> {
        let files = info.0.kind == Kind::File && there.0.kind == Kind::File;
        let answer = match self.always {
            Some(answer) if files || answer != Answer::ReplacePermanently => answer,
            _ => self.ask(Question::Conflict {
                source: source.into(),
                target: target.into(),
                source_info: info.0,
                target_info: there.0,
            })?,
        };
        match answer {
            Answer::KeepBoth => self.find_free_name(target, info.0.kind == Kind::Folder),
            Answer::ReplacePermanently if files => Ok(Way::Replace(target.into())),
            _ => Err(Reason::Chosen),
        }
    }

    fn find_free_name(&self, target: &Path, folder: bool) -> Result<Way, Reason> {
        let name = target.file_name().unwrap_or(OsStr::new("file"));
        for number in 2..10_000 {
            let path = target.with_file_name(ferro_core::numbered(name, number, folder, 0));
            if self.to.read_info(&path)?.is_none() {
                return Ok(Way::Use(path));
            }
        }
        Err(Reason::Exists)
    }

    fn ask(&mut self, question: Question) -> Result<Answer, Reason> {
        let mut control = lock(&self.shared.control);
        control.answer = None;
        control.events.push_back(Event::Question(question));
        lock(&self.shared.progress).phase = Phase::Waiting;
        self.shared.changed.notify_all();
        loop {
            if control.cancelled {
                return Err(Reason::Cancelled);
            }
            if let Some((answer, for_all)) = control.answer.take() {
                lock(&self.shared.progress).phase = Phase::Running;
                if for_all {
                    self.always = Some(answer);
                }
                return Ok(answer);
            }
            control = self.shared.changed.wait(control).unwrap_or_else(PoisonError::into_inner);
        }
    }
}
