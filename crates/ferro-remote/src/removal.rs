//! Deleting on a server. There is no trash, so nothing comes back.

use std::path::PathBuf;
use std::sync::Arc;

use ferro_core::{Error, ItemReport, Kind, Reason, Status};

use crate::place::Place;
use crate::storage::TargetStorage;
use crate::transfer::{Shared, Transfer, lock};

/// Everything that a delete will remove, for asking the person first. Nothing else is removed.
#[derive(Clone)]
pub struct Removal {
    place: Place,
    /// Folders come before their content.
    items: Vec<Found>,
}

#[derive(Clone)]
struct Found {
    path: PathBuf,
    is_folder: bool,
    /// The position of its folder in the list.
    parent: Option<usize>,
    /// Why the content of a folder is not known.
    problem: Option<Reason>,
}

impl Removal {
    /// Lists the items with everything inside. A link is listed, but never followed.
    pub fn plan(place: &Place, sources: &[PathBuf]) -> Result<Self, Error> {
        let storage = place.source_storage();
        let mut items: Vec<Found> = Vec::new();
        for source in sources {
            let fail = |reason| Error::Path { path: source.clone(), reason };
            let info = storage.read_info(source).map_err(fail)?;
            let (info, _) = info.ok_or_else(|| fail(Reason::NotFound))?;
            let mut open = vec![(source.clone(), None, info.kind)];
            while let Some((path, parent, kind)) = open.pop() {
                let index = items.len();
                let is_folder = kind == Kind::Folder;
                let content = if is_folder { storage.list_folder(&path) } else { Ok(Vec::new()) };
                if storage.is_lost() {
                    return Err(fail(Reason::System(crate::Error::Lost.to_string())));
                }
                let problem = content.as_ref().err().cloned();
                items.push(Found { path, is_folder, parent, problem });
                let content = content.unwrap_or_default().into_iter();
                open.extend(content.map(|(path, (info, _))| (path, Some(index), info.kind)));
            }
        }
        Ok(Self { place: place.clone(), items })
    }

    /// The number of items, with everything inside the folders.
    pub fn item_count(&self) -> usize {
        self.items.len()
    }

    /// Whether this path is a folder that will be removed.
    pub fn is_folder(&self, path: &std::path::Path) -> bool {
        self.items.iter().any(|item| item.parent.is_none() && item.is_folder && item.path == path)
    }

    /// Removes the items for ever.
    pub fn start(self) -> Transfer {
        let shared = Arc::new(Shared::default());
        lock(&shared.progress).items_total = self.items.len();
        let (worker, storage) = (Arc::clone(&shared), self.place.target_storage());
        std::thread::spawn(move || {
            let items = remove_items(&self.items, &*storage, &worker);
            worker.publish_end(items);
        });
        Transfer { shared }
    }
}

fn remove_items(items: &[Found], storage: &dyn TargetStorage, shared: &Shared) -> Vec<ItemReport> {
    let mut reasons: Vec<Option<Reason>> = vec![None; items.len()];
    let mut keeps_content = vec![false; items.len()];
    // The content goes before its folder.
    for (index, item) in items.iter().enumerate().rev() {
        lock(&shared.progress).current.clone_from(&item.path);
        let result = shared.wait_while_paused().and_then(|()| match &item.problem {
            _ if storage.is_lost() => Err(Reason::System(crate::Error::Lost.to_string())),
            Some(problem) => Err(problem.clone()),
            None if keeps_content[index] => Err(Reason::NotEmpty),
            None if item.is_folder => storage.remove_folder(&item.path),
            None => storage.remove_file(&item.path),
        });
        if let Err(reason) = result {
            reasons[index] = Some(reason);
            if let Some(parent) = item.parent {
                keeps_content[parent] = true;
            }
        }
        lock(&shared.progress).items_done += 1;
    }
    let report = |(item, reason): (&Found, Option<Reason>)| ItemReport {
        source: item.path.clone(),
        target: None,
        status: match &reason {
            None => Status::Done,
            // The item inside that could not be removed is the one to report.
            Some(Reason::Cancelled | Reason::NotEmpty) => Status::Skipped,
            Some(_) => Status::Failed,
        },
        reason,
        notes: Vec::new(),
    };
    items.iter().zip(reasons).map(report).collect()
}
