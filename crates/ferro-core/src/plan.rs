//! Planning: everything a job will do, found out without changing a file.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::error::{Error, Reason};
use crate::fsx::{self, Ident, Kind};
use crate::sys::{self, Errno};
use crate::trash::TrashEntry;

/// What a job does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobKind {
    /// Copy items into a folder.
    Copy = 1,
    /// Move items into a folder.
    Move = 2,
    /// Move items to trash.
    Trash = 3,
    /// Delete items permanently. This cannot be undone.
    Delete = 4,
    /// Move items from trash to their original places.
    Restore = 5,
    /// Reverse an earlier job.
    Undo = 6,
    /// Give items other names in the same folder.
    Rename = 7,
    /// Create an empty folder.
    NewFolder = 8,
}

impl JobKind {
    pub(crate) fn from_number(n: i64) -> Option<Self> {
        use JobKind::{Copy, Delete, Move, NewFolder, Rename, Restore, Trash, Undo};
        [Copy, Move, Trash, Delete, Restore, Undo, Rename, NewFolder]
            .into_iter()
            .find(|kind| *kind as i64 == n)
    }

    /// Whether a job of this kind can be undone. The answer is known before the job starts.
    pub fn can_undo(self) -> bool {
        !matches!(self, Self::Delete | Self::Restore | Self::Undo)
    }
}

/// What the caller wants to do.
#[derive(Debug, Clone)]
pub enum Request {
    /// Copy items into a folder.
    Copy {
        /// The items to copy.
        sources: Vec<PathBuf>,
        /// The folder that receives them.
        target: PathBuf,
    },
    /// Move items into a folder.
    Move {
        /// The items to move.
        sources: Vec<PathBuf>,
        /// The folder that receives them.
        target: PathBuf,
    },
    /// Move items to trash.
    Trash(Vec<PathBuf>),
    /// Delete items permanently.
    Delete(Vec<PathBuf>),
    /// Restore items from trash.
    Restore(Vec<TrashEntry>),
    /// Give an item another name in the same folder. A name in use is an error.
    Rename {
        /// The item.
        source: PathBuf,
        /// The new name.
        name: OsString,
    },
    /// Give several items of one folder other names, in one job. A name in use is an error, and
    /// so are names that [`order_renames`] refuses.
    RenameMany {
        /// The folder of the items.
        folder: PathBuf,
        /// The old and the new names.
        names: Vec<(OsString, OsString)>,
    },
    /// Create an empty folder. A name in use is an error.
    NewFolder {
        /// The folder that receives it.
        parent: PathBuf,
        /// The name.
        name: OsString,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    /// Copy a file or link, then remove the source if `remove_source` is set.
    Copy = 1,
    /// Create or merge a folder; its items follow.
    Folder = 2,
    /// Rename inside one file system.
    Rename = 3,
    Trash = 4,
    Restore = 5,
    /// Permanent delete.
    Delete = 6,
    /// Skipped and reported.
    Special = 7,
    /// Undo of a created folder: remove it if nothing is left inside.
    Tidy = 8,
    /// Create an empty folder. Its `ident` is the one of the folder around it.
    NewFolder = 9,
}

impl Action {
    pub fn from_number(n: i64) -> Option<Self> {
        use Action::{Copy, Delete, Folder, NewFolder, Rename, Restore, Special, Tidy, Trash};
        [Copy, Folder, Rename, Trash, Restore, Delete, Special, Tidy, NewFolder]
            .into_iter()
            .find(|action| *action as i64 == n)
    }
}

/// How an item ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Not processed yet. A finished job has none of these.
    Pending = 0,
    /// Completely processed.
    Done = 1,
    /// Left out, with a reason.
    Skipped = 2,
    /// Not possible, with a reason.
    Failed = 3,
}

impl Status {
    pub(crate) fn from_number(n: i64) -> Self {
        [Self::Done, Self::Skipped, Self::Failed]
            .into_iter()
            .find(|status| *status as i64 == n)
            .unwrap_or(Self::Pending)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Item {
    pub action: Action,
    pub source: PathBuf,
    pub target: Option<PathBuf>,
    /// The real target after decisions such as keep both.
    pub placed: Option<PathBuf>,
    pub parent: Option<usize>,
    /// One past the last item inside this folder.
    pub end: usize,
    pub remove_source: bool,
    /// The step of an earlier job that this item reverses.
    pub undoes: Option<i64>,
    pub ident: Ident,
    pub status: Status,
    pub reason: Option<String>,
}

impl Item {
    pub fn new(action: Action, source: PathBuf, target: Option<PathBuf>, ident: Ident) -> Self {
        Self {
            action,
            source,
            target,
            placed: None,
            parent: None,
            end: 0,
            remove_source: false,
            undoes: None,
            ident,
            status: Status::Pending,
            reason: None,
        }
    }

    pub fn bytes(&self) -> u64 {
        if self.action == Action::Copy { self.ident.size } else { 0 }
    }
}

/// Details of an item, for showing a conflict to a person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileInfo {
    /// What it is.
    pub kind: Kind,
    /// The size in bytes.
    pub size: u64,
    /// The modification time.
    pub modified: SystemTime,
}

impl From<&Ident> for FileInfo {
    fn from(ident: &Ident) -> Self {
        let offset = Duration::from_secs(ident.mtime_s.unsigned_abs());
        let modified = if ident.mtime_s < 0 {
            UNIX_EPOCH.checked_sub(offset)
        } else {
            UNIX_EPOCH.checked_add(offset)
        };
        Self { kind: ident.kind(), size: ident.size, modified: modified.unwrap_or(UNIX_EPOCH) }
    }
}

/// A target name that is already in use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    /// The item to copy or move.
    pub source: PathBuf,
    /// The path that is in use.
    pub target: PathBuf,
}

/// A problem that was found while planning. The job can start, but these items will fail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// The item.
    pub path: PathBuf,
    /// What is wrong.
    pub reason: Reason,
}

/// Everything a job will do.
#[derive(Debug, Clone)]
pub struct Plan {
    pub(crate) kind: JobKind,
    pub(crate) target: Option<PathBuf>,
    pub(crate) items: Vec<Item>,
    pub(crate) undoes: Option<i64>,
    /// Names that are already in use.
    pub conflicts: Vec<Conflict>,
    /// Items that will fail.
    pub problems: Vec<Problem>,
    /// Bytes to copy.
    pub total_bytes: u64,
    /// Free bytes in the target.
    pub free_bytes: Option<u64>,
}

impl Plan {
    /// What the job does.
    pub fn kind(&self) -> JobKind {
        self.kind
    }

    /// All items, with folders. This is the number that a permanent delete must confirm.
    pub fn item_count(&self) -> usize {
        self.items.len()
    }

    /// The files and links, without folders.
    pub fn file_count(&self) -> usize {
        self.items.iter().filter(|item| !item.ident.is_dir()).count()
    }

    /// Whether the target has less free space than the job needs.
    pub fn lacks_space(&self) -> bool {
        self.free_bytes.is_some_and(|free| free < self.total_bytes)
    }
}

fn path_error(path: &Path, reason: impl Into<Reason>) -> Error {
    Error::Path { path: path.to_path_buf(), reason: reason.into() }
}

/// An absolute path without links in its folders. The last part may be a link.
fn to_absolute(path: &Path) -> Result<PathBuf, Error> {
    let name = path.file_name().ok_or_else(|| path_error(path, Errno::INVAL))?;
    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    Ok(check_target_folder(parent)?.join(name))
}

fn check_target_folder(path: &Path) -> Result<PathBuf, Error> {
    sys::find_real_folder(path).map_err(|e| path_error(path, e))
}

#[derive(Default)]
struct Builder {
    items: Vec<Item>,
    conflicts: Vec<Conflict>,
    problems: Vec<Problem>,
}

impl Builder {
    fn add_item(&mut self, item: Item, parent: Option<usize>) -> usize {
        let index = self.items.len();
        self.items.push(Item { parent, end: index + 1, ..item });
        index
    }

    fn add_problem(&mut self, path: &Path, reason: impl Into<Reason>) {
        self.problems.push(Problem { path: path.to_path_buf(), reason: reason.into() });
    }

    fn add_children(&mut self, path: &Path) -> Vec<PathBuf> {
        match sys::list_names(path) {
            Ok(names) => names.into_iter().map(|name| path.join(name)).collect(),
            Err(e) => {
                self.add_problem(path, e);
                Vec::new()
            }
        }
    }

    /// `place` is the mount of the target folder, or `None` if that folder does not exist yet.
    fn add_transfer(
        &mut self,
        source: PathBuf,
        target: PathBuf,
        parent: Option<usize>,
        moving: bool,
        place: Option<(u64, Option<u64>)>,
    ) -> Result<(), Error> {
        let ident = match fsx::read_ident_of_path(&source) {
            Ok(ident) => ident,
            Err(e) if parent.is_none() => return Err(path_error(&source, e)),
            Err(e) => {
                self.add_problem(&source, e);
                return Ok(());
            }
        };
        let existing = match place {
            Some(_) => fsx::find_ident(&target).map_err(|e| path_error(&target, e))?,
            None => None,
        };
        if existing.is_some_and(|existing| existing.same_object(&ident))
            || sys::is_same_path(&source, &target)
        {
            return Err(Error::SameItem(source));
        }
        let merge = ident.is_dir() && existing.is_some_and(|e| e.is_dir());
        if existing.is_some() && !merge {
            self.conflicts.push(Conflict { source: source.clone(), target: target.clone() });
        }

        let (folder, _) =
            fsx::split_parent_and_name(&source).map_err(|e| path_error(&source, e))?;
        let one_mount = moving
            && place.is_some()
            && sys::find_mount(folder).ok() == place
            && place.is_some_and(|(device, _)| device == ident.dev);
        if one_mount && !merge {
            self.add_item(Item::new(Action::Rename, source, Some(target), ident), parent);
            return Ok(());
        }

        let action = match ident.kind() {
            Kind::Folder => Action::Folder,
            Kind::File | Kind::Link => Action::Copy,
            // A pipe or socket cannot be copied, so it cannot change its file system either.
            Kind::Special => Action::Special,
        };
        if ident.kind() == Kind::File
            && let Err(e) = sys::check_readable(&source)
        {
            self.add_problem(&source, e);
        }
        let mut item = Item::new(action, source.clone(), Some(target.clone()), ident);
        item.remove_source = moving;
        let index = self.add_item(item, parent);
        if action == Action::Folder {
            let inner = if merge { sys::find_mount(&target).ok() } else { None };
            for child in self.add_children(&source) {
                let to = target.join(child.file_name().unwrap_or_default());
                self.add_transfer(child, to, Some(index), moving, inner)?;
            }
            self.items[index].end = self.items.len();
        }
        Ok(())
    }

    fn add_delete(&mut self, path: PathBuf, parent: Option<usize>) -> Result<(), Error> {
        let ident = match fsx::read_ident_of_path(&path) {
            Ok(ident) => ident,
            Err(e) if parent.is_none() => return Err(path_error(&path, e)),
            Err(_) => return Ok(()),
        };
        let index = self.add_item(Item::new(Action::Delete, path.clone(), None, ident), parent);
        if ident.is_dir() {
            for child in self.add_children(&path) {
                self.add_delete(child, Some(index))?;
            }
            self.items[index].end = self.items.len();
        }
        Ok(())
    }

    fn finish(self, kind: JobKind) -> Plan {
        Plan {
            kind,
            target: None,
            total_bytes: self.items.iter().map(Item::bytes).sum(),
            items: self.items,
            undoes: None,
            conflicts: self.conflicts,
            problems: self.problems,
            free_bytes: None,
        }
    }
}

/// Counts what a permanent delete would remove now.
pub(crate) fn count_items_again(items: &[Item]) -> usize {
    let mut builder = Builder::default();
    for item in items.iter().filter(|item| item.parent.is_none()) {
        let _ = builder.add_delete(item.source.clone(), None);
    }
    builder.items.len()
}

pub(crate) fn plan(request: Request) -> Result<Plan, Error> {
    let mut builder = Builder::default();
    match request {
        Request::Copy { sources, target } => transfer(builder, sources, &target, false),
        Request::Move { sources, target } => transfer(builder, sources, &target, true),
        Request::Trash(paths) => {
            for path in paths {
                let path = to_absolute(&path)?;
                let ident = fsx::read_ident_of_path(&path).map_err(|e| path_error(&path, e))?;
                check_removable(&mut builder, &path);
                builder.add_item(Item::new(Action::Trash, path, None, ident), None);
            }
            Ok(builder.finish(JobKind::Trash))
        }
        Request::Delete(paths) => {
            for path in paths {
                let path = to_absolute(&path)?;
                check_removable(&mut builder, &path);
                builder.add_delete(path, None)?;
            }
            Ok(builder.finish(JobKind::Delete))
        }
        Request::Restore(entries) => {
            for entry in entries {
                let stored = to_absolute(&entry.stored)?;
                let ident = fsx::read_ident_of_path(&stored).map_err(|e| path_error(&stored, e))?;
                let original = sys::find_place_to_restore(entry.original);
                if let Ok(Some(_)) = fsx::find_ident(&original) {
                    let (source, target) = (stored.clone(), original.clone());
                    builder.conflicts.push(Conflict { source, target });
                }
                let item = Item::new(Action::Restore, stored, Some(original), ident);
                builder.add_item(item, None);
            }
            Ok(builder.finish(JobKind::Restore))
        }
        Request::Rename { source, name } => plan_rename(builder, &source, &name),
        Request::RenameMany { folder, names } => plan_rename_many(builder, &folder, &names),
        Request::NewFolder { parent, name } => plan_new_folder(builder, &parent, &name),
    }
}

/// Refuses a name that no item can have.
pub fn check_name(name: &OsStr) -> Result<(), Error> {
    if sys::is_possible_name(name) { Ok(()) } else { Err(Error::BadName(name.to_os_string())) }
}

/// The path of a name in a folder, if the name is possible and nothing has it.
fn find_unused_path(folder: &Path, name: &OsStr) -> Result<PathBuf, Error> {
    check_name(name)?;
    let path = folder.join(name);
    match fsx::find_ident(&path) {
        Ok(None) => Ok(path),
        Ok(Some(_)) => Err(Error::NameInUse(name.to_os_string())),
        Err(e) => Err(path_error(&path, e)),
    }
}

fn plan_rename(mut builder: Builder, source: &Path, name: &OsStr) -> Result<Plan, Error> {
    let source = to_absolute(source)?;
    let ident = fsx::read_ident_of_path(&source).map_err(|e| path_error(&source, e))?;
    check_name(name)?;
    let other_case = source.with_file_name(name);
    let target = if sys::is_case_change(&source, &other_case) {
        other_case
    } else {
        find_unused_path(source.parent().unwrap_or(Path::new("/")), name)?
    };
    check_removable(&mut builder, &source);
    builder.add_item(Item::new(Action::Rename, source, Some(target.clone()), ident), None);
    Ok(Plan { target: Some(target), ..builder.finish(JobKind::Rename) })
}

/// Checks new names for items of one folder, and returns the order of the work: an item leaves its
/// name before another one takes it. Items that keep their name are left out. `others` are the
/// known names in the folder. Nothing is read from the disk.
pub fn order_renames(
    names: &[(OsString, OsString)],
    others: &mut dyn Iterator<Item = &OsStr>,
) -> Result<Vec<usize>, Error> {
    let changed = || names.iter().enumerate().filter(|(_, (old, new))| old != new);
    let (mut leaving, mut taken) = (HashMap::new(), HashMap::new());
    for (index, (old, new)) in changed() {
        check_name(new)?;
        // An old name that is a path would lead out of the folder.
        if Path::new(old).file_name() != Some(old) {
            return Err(Error::BadName(old.clone()));
        }
        leaving.insert(sys::fold_name(old), index);
        if taken.insert(sys::fold_name(new), index).is_some() {
            return Err(Error::SameNewName(new.clone()));
        }
    }
    for other in others {
        let other = sys::fold_name(other);
        if let Some(index) = taken.get(&other).filter(|_| !leaving.contains_key(&other)) {
            return Err(Error::NameInUse(names[*index].1.clone()));
        }
    }

    // Every name is taken only once, so a way along the names is a line or a full circle.
    let mut order = Vec::with_capacity(taken.len());
    let mut seen = vec![false; names.len()];
    for (first, _) in changed() {
        let (start, mut at) = (order.len(), Some(first));
        while let Some(index) = at.filter(|index| !seen[*index]) {
            seen[index] = true;
            order.push(index);
            let next = leaving.get(&sys::fold_name(&names[index].1)).copied();
            // Only the case of its own name changes.
            at = next.filter(|next| *next != index);
        }
        if at == Some(first) && order.len() > start {
            return Err(Error::NamesInCircle(names[first].0.clone()));
        }
        order[start..].reverse();
    }
    Ok(order)
}

fn plan_rename_many(
    mut builder: Builder,
    folder: &Path,
    names: &[(OsString, OsString)],
) -> Result<Plan, Error> {
    let folder = check_target_folder(folder)?;
    let order = order_renames(names, &mut std::iter::empty())?;
    let leaving: HashSet<_> = order.iter().map(|index| sys::fold_name(&names[*index].0)).collect();
    for index in order {
        let (old, new) = &names[index];
        let source = folder.join(old);
        let ident = fsx::read_ident_of_path(&source).map_err(|e| path_error(&source, e))?;
        let target = if leaving.contains(&sys::fold_name(new)) {
            folder.join(new)
        } else {
            find_unused_path(&folder, new)?
        };
        check_removable(&mut builder, &source);
        builder.add_item(Item::new(Action::Rename, source, Some(target), ident), None);
    }
    Ok(builder.finish(JobKind::Rename))
}

fn plan_new_folder(mut builder: Builder, parent: &Path, name: &OsStr) -> Result<Plan, Error> {
    let parent = check_target_folder(parent)?;
    let around = sys::open_dir(&parent).and_then(|dir| sys::read_dir_ident(&dir));
    let around = around.map_err(|e| path_error(&parent, e))?;
    let path = find_unused_path(&parent, name)?;
    if sys::check_writable(&parent).is_err() {
        return Err(Error::TargetNotWritable(parent));
    }
    builder.add_item(Item::new(Action::NewFolder, path.clone(), Some(path), around), None);
    Ok(builder.finish(JobKind::NewFolder))
}

fn check_removable(builder: &mut Builder, path: &Path) {
    if let Err(e) = sys::check_removable(path) {
        builder.add_problem(path, e);
    }
}

fn transfer(
    mut builder: Builder,
    sources: Vec<PathBuf>,
    target: &Path,
    moving: bool,
) -> Result<Plan, Error> {
    let target = check_target_folder(target)?;
    if !target.is_dir() {
        return Err(Error::TargetNotFolder(target));
    }
    if sys::check_writable(&target).is_err() {
        return Err(Error::TargetNotWritable(target));
    }
    let above = sys::read_idents_above(&target).map_err(|(path, e)| path_error(&path, e))?;
    let place = sys::find_mount(&target).ok();
    for source in sources {
        let source = to_absolute(&source)?;
        let ident = fsx::read_ident_of_path(&source).map_err(|e| path_error(&source, e))?;
        let is_above = above.iter().any(|folder| folder.same_object(&ident))
            || sys::is_at_or_below(&target, &source);
        if ident.is_dir() && is_above {
            return Err(Error::IntoItself(source));
        }
        if moving {
            check_removable(&mut builder, &source);
        }
        let name = source.file_name().unwrap_or_default().to_os_string();
        builder.add_transfer(source, target.join(name), None, moving, place)?;
    }
    let kind = if moving { JobKind::Move } else { JobKind::Copy };
    let free = sys::read_free_space(&target).ok();
    Ok(Plan { free_bytes: free, target: Some(target), ..builder.finish(kind) })
}
