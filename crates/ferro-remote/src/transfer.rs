//! Copying and moving between this computer and a server, and on a server.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use ferro_core::{
    Answer, Error, Event, ItemReport, Kind, Outcome, Phase, Progress, Question, Reason, Report,
    Status,
};

use crate::files::random_name;
use crate::place::Place;
use crate::storage::{Info, SourceStorage, TargetStorage, find_free_path, replace_in_steps};

#[derive(Default)]
pub(crate) struct Control {
    paused: bool,
    cancelled: bool,
    events: VecDeque<Event>,
    answer: Option<(Answer, bool)>,
    report: Option<Report>,
}

#[derive(Default)]
pub(crate) struct Shared {
    control: Mutex<Control>,
    changed: Condvar,
    pub(crate) progress: Mutex<Progress>,
}

impl Shared {
    /// Waits while the job is paused. A cancelled job goes no further.
    pub(crate) fn wait_while_paused(&self) -> Result<(), Reason> {
        let mut control = lock(&self.control);
        while control.paused && !control.cancelled {
            lock(&self.progress).phase = Phase::Paused;
            control = self.changed.wait(control).unwrap_or_else(PoisonError::into_inner);
        }
        if control.cancelled {
            return Err(Reason::Cancelled);
        }
        lock(&self.progress).phase = Phase::Running;
        Ok(())
    }

    /// Hands over the result.
    pub(crate) fn publish_end(&self, items: Vec<ItemReport>) {
        lock(&self.progress).phase = Phase::Ended;
        let mut control = lock(&self.control);
        // A cancel that came after the last item changed nothing.
        let stopped = items.iter().any(|item| item.reason == Some(Reason::Cancelled));
        let outcome = if stopped { Outcome::Cancelled } else { Outcome::Finished };
        control.report = Some(Report { outcome, items });
        control.events.push_back(Event::Ended);
        self.changed.notify_all();
    }
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A running copy, move or delete. Dropping it cancels the job.
pub struct Transfer {
    pub(crate) shared: Arc<Shared>,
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
        Self::start_worker(from, sources, target, on_conflict, None)
    }

    /// Moves the items into the target folder. An original is removed only after its copy is
    /// complete.
    pub fn start_move(
        from: &Place,
        sources: Vec<PathBuf>,
        target: &Place,
        on_conflict: Option<Answer>,
    ) -> Result<Self, Error> {
        let originals = Originals {
            storage: from.target_storage(),
            can_rename: from.is_on_same_machine(target),
        };
        Self::start_worker(from, sources, target, on_conflict, Some(originals))
    }

    fn start_worker(
        from: &Place,
        sources: Vec<PathBuf>,
        target: &Place,
        on_conflict: Option<Answer>,
        originals: Option<Originals>,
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
            originals,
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

/// What only a move needs: the right to change the place where the items come from.
struct Originals {
    storage: Box<dyn TargetStorage>,
    /// Both ends are on the same machine, so most items need only a new path.
    can_rename: bool,
}

struct Worker {
    shared: Arc<Shared>,
    from: Box<dyn SourceStorage>,
    to: Box<dyn TargetStorage>,
    /// Nothing for a copy.
    originals: Option<Originals>,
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

fn make_name(end: &str) -> Result<String, Reason> {
    random_name(end).map_err(|e| Reason::System(e.to_string()))
}

fn size_of_content((info, _): &Info) -> u64 {
    if info.kind == Kind::File { info.size } else { 0 }
}

fn explain_left_original(reason: Reason) -> Reason {
    Reason::System(format!("it was copied, but the original stays: {reason}"))
}

impl Worker {
    fn run(mut self, sources: &[PathBuf], target: &Path) {
        for source in sources {
            if let Err(reason) = self.move_or_list_source(source, target) {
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
        self.remove_moved_folders();
        let items = self.items.into_iter().map(|item| ItemReport {
            source: item.source,
            target: item.target,
            status: item.status,
            reason: item.reason,
            notes: Vec::new(),
        });
        self.shared.publish_end(items.collect());
    }

    /// Moves a whole item with one request, if that is possible. Otherwise lists everything in it.
    fn move_or_list_source(&mut self, source: &Path, folder: &Path) -> Result<(), Reason> {
        if self.can_rename()
            && let Some(name) = source.file_name()
            && !lock(&self.shared.control).cancelled
        {
            let info = self.from.read_info(source)?.ok_or(Reason::NotFound)?;
            let target = folder.join(name);
            if self.to.read_info(&target)?.is_none()
                && self.to.rename_without_replacing(source, &target).is_ok()
            {
                self.add_item(source.to_path_buf(), None, Some(info), None);
                if let Some(item) = self.items.last_mut() {
                    item.status = Status::Done;
                    item.target = Some(target);
                }
                lock(&self.shared.progress).bytes_done += size_of_content(&info);
                return Ok(());
            }
        }
        self.list_source(source)
    }

    fn can_rename(&self) -> bool {
        self.originals.as_ref().is_some_and(|originals| originals.can_rename)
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
        progress.bytes_total += info.as_ref().map_or(0, size_of_content);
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
        self.shared.wait_while_paused()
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
            Kind::Link | Kind::Special if self.can_rename() => {
                self.rename_other(&source, &info, target)
            }
            Kind::Link => Err(Reason::System("links are not copied between computers".into())),
            Kind::Special => Err(Reason::Special),
        }
    }

    /// Moves something that cannot be copied.
    fn rename_other(
        &mut self,
        source: &Path,
        info: &Info,
        target: PathBuf,
    ) -> Result<PathBuf, Reason> {
        let target = match self.to.read_info(&target)? {
            None => target,
            Some(there) => match self.decide_conflict(source, info, &target, &there)? {
                Way::Use(path) => path,
                Way::Replace(_) => return Err(Reason::Exists),
            },
        };
        self.to.rename_without_replacing(source, &target)?;
        Ok(target)
    }

    fn copy_folder(
        &mut self,
        source: &Path,
        info: &Info,
        mut target: PathBuf,
    ) -> Result<PathBuf, Reason> {
        loop {
            match self.to.create_folder(&target, info.1) {
                Ok(()) => {
                    self.flush_name(&target)?;
                    return Ok(target);
                }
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
        if self.can_rename() {
            match self.rename_file(source, &way) {
                Ok(path) => {
                    lock(&self.shared.progress).bytes_done += info.0.size;
                    return Ok(path);
                }
                // Another file system on the server, for example. A copy works there.
                Err(Reason::System(_) | Reason::Exists)
                    if !self.to.is_lost() && self.from.read_info(source)?.is_some() => {}
                Err(reason) => return Err(reason),
            }
        }
        let part = folder.join(make_name("part")?);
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
                        replace_in_steps(&*self.to, &part, path, &folder.join(make_name("old")?))?;
                        return Ok(path.clone());
                    }
                }
            }
        });
        let result = result.map_err(|reason| {
            lock(&self.shared.progress).bytes_done = before + info.0.size;
            // Only a file that this transfer created has this name.
            match self.to.remove_file(&part) {
                Err(_) if self.to.is_lost() => Reason::System(format!(
                    "the connection was lost. The server may still have an unfinished file, {}",
                    part.display()
                )),
                _ => reason,
            }
        });
        let copy = result?;
        if let Some(originals) = &self.originals {
            self.flush_name(&copy)?;
            self.remove_original(&*originals.storage, source, info, &copy)?;
        }
        Ok(copy)
    }

    fn rename_file(&self, source: &Path, way: &Way) -> Result<PathBuf, Reason> {
        match way {
            Way::Use(path) => self.to.rename_without_replacing(source, path).map(|()| path.clone()),
            Way::Replace(path) => {
                let aside = path.with_file_name(make_name("old")?);
                replace_in_steps(&*self.to, source, path, &aside).map(|()| path.clone())
            }
        }
    }

    /// The original of a move may go only when its copy survives a power failure.
    fn flush_name(&self, path: &Path) -> Result<(), Reason> {
        match path.parent().filter(|_| self.originals.is_some()) {
            Some(folder) => self.to.flush_folder(folder),
            None => Ok(()),
        }
    }

    /// Removes the original of a finished copy. It is put aside first. If the copy is then gone as
    /// well, both paths lead to the same file, for example through a connection to this computer.
    fn remove_original(
        &self,
        storage: &dyn TargetStorage,
        source: &Path,
        info: &Info,
        copy: &Path,
    ) -> Result<(), Reason> {
        let aside = source.with_file_name(make_name("old")?);
        storage.rename_without_replacing(source, &aside).map_err(explain_left_original)?;
        let check = || {
            let there = self.to.read_info(copy)?;
            if !there.is_some_and(|(there, _)| there.size == info.0.size) {
                return Err(Reason::System("source and target are the same item".into()));
            }
            match storage.read_info(&aside)? {
                Some((now, _)) if now == info.0 => storage.remove_file(&aside),
                _ => Err(Reason::Changed),
            }
        };
        check().map_err(|reason| match storage.rename_without_replacing(&aside, source) {
            Ok(()) => explain_left_original(reason),
            Err(_) => Reason::System(format!(
                "it was copied, but the original is left as {}: {reason}",
                aside.display()
            )),
        })
    }

    /// Removes the original folders that are empty now, from the inside to the outside.
    fn remove_moved_folders(&mut self) {
        let Some(originals) = &self.originals else { return };
        for index in (0..self.items.len()).rev() {
            let item = &self.items[index];
            let is_folder = item.info.is_some_and(|(info, _)| info.kind == Kind::Folder);
            let Some(target) = item.target.as_ref().filter(|_| is_folder) else { continue };
            // A folder that moved as a whole is not there any more.
            let result = match self.from.read_info(&item.source) {
                Ok(None) => continue,
                Ok(Some(_)) => self.remove_original_folder(&*originals.storage, item, target),
                Err(reason) => Err(reason),
            };
            if let Err(reason) = result {
                let item = &mut self.items[index];
                let is_kept = reason == Reason::NotEmpty;
                item.status = if is_kept { Status::Skipped } else { Status::Failed };
                item.reason = Some(reason);
            }
        }
    }

    fn remove_original_folder(
        &self,
        storage: &dyn TargetStorage,
        item: &Item,
        copy: &Path,
    ) -> Result<(), Reason> {
        if !self.from.list_folder(&item.source)?.is_empty() {
            return Err(Reason::NotEmpty);
        }
        let aside = item.source.with_file_name(make_name("old")?);
        storage.rename_without_replacing(&item.source, &aside).map_err(explain_left_original)?;
        let check = || match self.to.read_info(copy)? {
            Some(_) => storage.remove_folder(&aside),
            None => Err(Reason::System("source and target are the same item".into())),
        };
        check().map_err(|reason| match storage.rename_without_replacing(&aside, &item.source) {
            Ok(()) => reason,
            Err(_) => Reason::System(format!("the folder is now {}: {reason}", aside.display())),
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
            Answer::KeepBoth => {
                find_free_path(&*self.to, target, info.0.kind == Kind::Folder).map(Way::Use)
            }
            Answer::ReplacePermanently if files => Ok(Way::Replace(target.into())),
            _ => Err(Reason::Chosen),
        }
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
