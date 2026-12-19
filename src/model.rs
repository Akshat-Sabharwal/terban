use serde::{Deserialize, Deserializer, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    env,
    ffi::OsString,
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, BufWriter, Write},
    os::{
        fd::AsRawFd,
        unix::fs::{DirBuilderExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

pub type Id = u64;
pub const MIN_WIDTH: u16 = 19;
pub const MAX_TAGS: usize = 3;
pub const DEFAULT_BOARD_TITLE: &str = "My board";
const OLD_DEFAULT_WIDTH: u64 = 32;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum Status {
    #[default]
    #[serde(rename = "to-do", alias = "")]
    Todo,
    #[serde(rename = "in-progress")]
    Doing,
    #[serde(rename = "done")]
    Done,
    #[serde(rename = "halted")]
    Halted,
    #[serde(rename = "cancelled", alias = "canceled")]
    Cancelled,
}

impl Status {
    pub const ALL: [Self; 5] = [
        Self::Todo,
        Self::Doing,
        Self::Done,
        Self::Halted,
        Self::Cancelled,
    ];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&status| status == self).unwrap()
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Todo => "To do",
            Self::Doing => "In progress",
            Self::Done => "Done",
            Self::Halted => "Halted",
            Self::Cancelled => "Cancelled",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    #[default]
    Horizontal,
    Vertical,
    Grid,
}

impl Axis {
    pub fn toggle(&mut self) {
        *self = match self {
            Self::Horizontal => Self::Vertical,
            Self::Vertical => Self::Grid,
            Self::Grid => Self::Horizontal,
        };
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Horizontal => "Horizontal",
            Self::Vertical => "Vertical",
            Self::Grid => "Grid",
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct Card {
    pub id: Id,
    pub title: String,
    pub notes: String,
    #[serde(deserialize_with = "null_default")]
    pub labels: Vec<String>,
    pub due: String,
    pub priority: String,
    pub status: Status,
    // Retained for compatibility with saved workspaces.
    pub expanded: bool,
    pub pinned: bool,
}

impl Card {
    pub fn matches(&self, query: &str, status: Option<Status>) -> bool {
        if status.is_some_and(|status| status != self.status) {
            return false;
        }
        if query.is_empty() {
            return true;
        }
        let text = [
            self.title.as_str(),
            self.notes.as_str(),
            &self.labels.join(" "),
            self.due.as_str(),
            self.priority.as_str(),
            self.status.label(),
        ]
        .join(" ")
        .to_lowercase();
        query.split_whitespace().all(|term| text.contains(term))
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct List {
    pub id: Id,
    pub title: String,
    #[serde(default, deserialize_with = "null_default")]
    pub cards: Vec<Card>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed_width: Option<u16>,
    #[serde(default)]
    pub stacked: bool,
    #[serde(default)]
    pub collapsed: bool,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub hidden: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Archived {
    pub card: Card,
    pub list_id: Id,
    pub index: usize,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ResizeLayout {
    pub viewport: u16,
    pub widths: BTreeMap<Id, u16>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub heights: BTreeMap<Id, u16>,
}

pub type Rgb = [u8; 3];

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreset {
    #[default]
    Obsidian,
    Sepia,
    Graphite,
    Monokai,
}

impl ThemePreset {
    pub const ALL: [Self; 4] = [Self::Obsidian, Self::Sepia, Self::Graphite, Self::Monokai];

    pub fn label(self) -> &'static str {
        match self {
            Self::Obsidian => "Obsidian",
            Self::Sepia => "Sepia",
            Self::Graphite => "Graphite",
            Self::Monokai => "Monokai",
        }
    }

    pub fn list_background(self) -> Rgb {
        match self {
            Self::Obsidian => [28, 29, 33],
            Self::Sepia => [52, 44, 36],
            Self::Graphite => [43, 43, 44],
            Self::Monokai => [42, 43, 37],
        }
    }

    pub fn status_colors(self) -> [Rgb; Status::ALL.len()] {
        match self {
            Self::Obsidian => [
                [139, 151, 166],
                [121, 158, 197],
                [122, 171, 143],
                [184, 161, 108],
                [190, 125, 133],
            ],
            Self::Sepia => [
                [169, 151, 125],
                [128, 155, 169],
                [145, 166, 117],
                [193, 158, 101],
                [193, 124, 109],
            ],
            Self::Graphite => [
                [155, 155, 158],
                [131, 155, 180],
                [131, 166, 148],
                [179, 162, 121],
                [181, 129, 137],
            ],
            Self::Monokai => [
                [157, 156, 141],
                [126, 168, 173],
                [154, 176, 116],
                [185, 165, 112],
                [185, 119, 146],
            ],
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct Settings {
    pub contrast: u8,
    pub palette: [Rgb; Status::ALL.len()],
    pub theme: ThemePreset,
    pub list_background: Option<Rgb>,
    pub archive_done: bool,
    pub archive_cancelled: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            contrast: 50,
            palette: ThemePreset::default().status_colors(),
            theme: ThemePreset::default(),
            list_background: None,
            archive_done: false,
            archive_cancelled: false,
        }
    }
}

impl Settings {
    pub fn list_background(&self) -> Rgb {
        self.list_background
            .unwrap_or_else(|| self.theme.list_background())
    }

    pub fn cycle_theme(&mut self, delta: isize) {
        let index = ThemePreset::ALL
            .iter()
            .position(|&preset| preset == self.theme)
            .unwrap();
        let next = (index as isize + delta).rem_euclid(ThemePreset::ALL.len() as isize) as usize;
        self.theme = ThemePreset::ALL[next];
        self.palette = self.theme.status_colors();
    }

    pub fn autoarchives(&self, status: Status) -> bool {
        match status {
            Status::Done => self.archive_done,
            Status::Cancelled => self.archive_cancelled,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Sizing {
    #[default]
    Screen,
    Content,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Board {
    #[serde(default)]
    pub id: Id,
    pub title: String,
    #[serde(default, deserialize_with = "null_default")]
    pub lists: Vec<List>,
    #[serde(default, deserialize_with = "null_default")]
    pub archive: Vec<Archived>,
    #[serde(default)]
    pub axis: Axis,
    #[serde(default)]
    pub sizing: Sizing,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resize_layout: Option<ResizeLayout>,
    #[serde(default)]
    pub next_id: Id,
}

impl Board {
    pub fn new(id: Id, title: String) -> Self {
        Self {
            id,
            title,
            lists: Vec::new(),
            archive: Vec::new(),
            axis: Axis::Horizontal,
            sizing: Sizing::Screen,
            resize_layout: None,
            next_id: 1,
        }
    }

    pub fn id(&mut self) -> Id {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn add_list(&mut self, title: String) -> Id {
        let id = self.id();
        self.lists.push(List {
            id,
            title,
            cards: Vec::new(),
            fixed_width: None,
            stacked: false,
            collapsed: false,
            pinned: false,
            hidden: false,
        });
        id
    }

    pub fn list(&self, id: Id) -> Option<usize> {
        self.lists.iter().position(|list| list.id == id)
    }

    pub fn visible_lists(&self) -> impl DoubleEndedIterator<Item = &List> {
        self.lists.iter().filter(|list| !list.hidden)
    }

    pub fn card(&self, list: Id, card: Id) -> Option<(usize, usize)> {
        let list = self.list(list)?;
        let card = self.lists[list]
            .cards
            .iter()
            .position(|item| item.id == card)?;
        Some((list, card))
    }

    pub fn move_card(&mut self, from: usize, index: usize, to: usize, mut slot: usize) -> bool {
        let pinned = self.lists[from].cards[index].pinned;
        let boundary = self.lists[to].cards.partition_point(|card| card.pinned);
        if (pinned && slot > boundary) || (!pinned && slot < boundary) {
            return false;
        }
        if from == to {
            slot -= usize::from(slot > index);
            if slot == index {
                return false;
            }
            let card = self.lists[from].cards.remove(index);
            self.lists[to].cards.insert(slot, card);
            return true;
        }
        let card = self.lists[from].cards.remove(index);
        self.lists[to].cards.insert(slot, card);
        true
    }

    pub fn move_list(&mut self, from: usize, to: usize) -> bool {
        let grouping: Vec<_> = self.lists.iter().map(|list| list.stacked).collect();
        if !move_unpinned(&mut self.lists, from, to, |list| list.pinned || list.hidden) {
            return false;
        }
        // The grouping stays with the destination positions when lists are reordered.
        for (list, stacked) in self.lists.iter_mut().zip(grouping) {
            list.stacked = stacked;
        }
        true
    }

    pub fn archive_card(&mut self, list: usize, index: usize) {
        let list = &mut self.lists[list];
        self.archive.push(Archived {
            card: list.cards.remove(index),
            list_id: list.id,
            index,
        });
    }

    pub fn archive_statuses(&mut self, statuses: &[Status]) -> usize {
        if statuses.is_empty() {
            return 0;
        }
        let before = self.archive.len();
        for list in &mut self.lists {
            let mut index = 0;
            let id = list.id;
            let archive = &mut self.archive;
            list.cards.retain(|card| {
                let keep = !statuses.contains(&card.status);
                if !keep {
                    archive.push(Archived {
                        card: card.clone(),
                        list_id: id,
                        index,
                    });
                }
                index += usize::from(keep);
                keep
            });
        }
        self.archive.len() - before
    }

    pub fn remove_list(&mut self, index: usize) {
        let removed = self.lists.remove(index);
        if !removed.stacked {
            if let Some(next) = self.lists.get_mut(index) {
                next.stacked = false;
            }
        }
    }

    fn normalize(&mut self) -> io::Result<()> {
        if self.title.trim().is_empty() {
            return Err(invalid("board name is empty"));
        }
        let mut ids = HashSet::new();
        let mut check = |id: Id, title: &str| {
            if id == 0 || id == Id::MAX || !ids.insert(id) || title.trim().is_empty() {
                return Err(invalid("invalid or duplicate list/card ID or empty title"));
            }
            self.next_id = self.next_id.max(id + 1);
            Ok(())
        };
        for list in &mut self.lists {
            list.fixed_width = list.fixed_width.map(|width| width.max(MIN_WIDTH));
            list.cards.sort_by_key(|card| !card.pinned);
            check(list.id, &list.title)?;
            for card in &list.cards {
                check(card.id, &card.title)?;
            }
        }
        for entry in &self.archive {
            check(entry.card.id, &entry.card.title)?;
        }
        self.next_id = self.next_id.max(1);
        if let Some(list) = self.lists.first_mut() {
            list.stacked = false;
        }
        Ok(())
    }
}

// Rotate the unpinned entries while the pinned slots stay in place.
fn move_unpinned<T>(items: &mut [T], from: usize, to: usize, pinned: impl Fn(&T) -> bool) -> bool {
    if from == to || pinned(&items[from]) {
        return false;
    }
    let mut current = from;
    for distance in 1..=from.abs_diff(to) {
        let index = if from < to {
            from + distance
        } else {
            from - distance
        };
        if !pinned(&items[index]) {
            items.swap(current, index);
            current = index;
        }
    }
    current != from
}

pub fn tag_key(name: &str) -> String {
    name.trim().to_lowercase()
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Tag {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Rgb>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Workspace {
    #[serde(default)]
    pub settings: Settings,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tags: BTreeMap<String, Tag>,
    pub boards: Vec<Board>,
    pub recent: Id,
    #[serde(default)]
    pub next_board_id: Id,
}

impl Workspace {
    pub fn new(board: Board) -> Self {
        Self {
            recent: board.id,
            next_board_id: board.id + 1,
            boards: vec![board],
            settings: Settings::default(),
            tags: BTreeMap::new(),
        }
    }

    pub fn tag_catalog(&self) -> BTreeMap<String, Tag> {
        let mut tags = self.tags.clone();
        for board in &self.boards {
            for card in board
                .lists
                .iter()
                .flat_map(|list| &list.cards)
                .chain(board.archive.iter().map(|entry| &entry.card))
            {
                for name in &card.labels {
                    if !name.trim().is_empty() {
                        tags.entry(tag_key(name)).or_insert_with(|| Tag {
                            name: name.clone(),
                            color: None,
                        });
                    }
                }
            }
        }
        tags
    }

    pub fn current(&self) -> usize {
        self.boards
            .iter()
            .position(|board| board.id == self.recent)
            .unwrap_or(0)
    }

    pub fn add_board(&mut self, title: String) -> Id {
        let id = self.next_board_id;
        self.next_board_id += 1;
        self.boards.push(Board::new(id, title));
        id
    }

    fn normalize(&mut self) -> io::Result<()> {
        let mut ids = HashSet::new();
        for board in &mut self.boards {
            if board.id == 0 || board.id == Id::MAX || !ids.insert(board.id) {
                return Err(invalid("invalid or duplicate board ID"));
            }
            board.normalize()?;
            self.next_board_id = self.next_board_id.max(board.id + 1);
        }
        if self.boards.is_empty() {
            return Err(invalid("workspace has no boards"));
        }
        self.recent = self.boards[self.current()].id;
        self.settings.contrast = self.settings.contrast.min(100);
        Ok(())
    }
}

pub struct Store {
    path: PathBuf,
    _lock: File,
}

impl Store {
    pub fn open(path: &Path, legacy: Option<&Path>) -> io::Result<(Self, Workspace)> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)?;
        let path = match fs::symlink_metadata(path) {
            Ok(_) => path.canonicalize()?,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                let name = path
                    .file_name()
                    .ok_or_else(|| invalid("missing data filename"))?;
                parent.canonicalize()?.join(name)
            }
            Err(err) => return Err(err),
        };
        let mut lock_name: OsString = path.as_os_str().into();
        lock_name.push(".lock");
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .mode(0o600)
            .read(true)
            .write(true)
            .open(lock_name)?;
        // Keep the lock for the session, including while replacing the data file.
        if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == -1 {
            let err = io::Error::last_os_error();
            return if err.kind() == io::ErrorKind::WouldBlock {
                Err(io::Error::new(
                    err.kind(),
                    format!("{} is already open", path.display()),
                ))
            } else {
                Err(err)
            };
        }
        let store = Self { path, _lock: lock };
        let (mut workspace, initialize) = match fs::read(&store.path) {
            Ok(bytes) => decode(&bytes)?,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                let workspace = read_legacy(legacy)?
                    .unwrap_or_else(|| Workspace::new(Board::new(1, DEFAULT_BOARD_TITLE.into())));
                (workspace, true)
            }
            Err(err) => return Err(err),
        };
        workspace.normalize()?;
        if initialize {
            store.save(&workspace)?;
        }
        Ok((store, workspace))
    }

    pub fn save(&self, workspace: &Workspace) -> io::Result<()> {
        let parent = self
            .path
            .parent()
            .ok_or_else(|| invalid("missing data directory"))?;
        static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
        let (temp, file) = loop {
            let sequence = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let temp = parent.join(format!(".terban-{}-{sequence:x}.tmp", std::process::id()));
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&temp)
            {
                Ok(file) => break (temp, file),
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(err),
            }
        };
        let result = (|| {
            let mut writer = BufWriter::new(file);
            serde_json::to_writer_pretty(&mut writer, workspace)?;
            writer.write_all(b"\n")?;
            writer.flush()?;
            writer.get_ref().sync_all()?;
            fs::rename(&temp, &self.path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result
    }
}

pub fn default_paths() -> io::Result<(PathBuf, PathBuf)> {
    let home = env::home_dir().ok_or_else(|| invalid("cannot find home directory"))?;
    let legacy = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".local/share"))
        .join("kanban/board.json");
    Ok((home.join(".terban/boards.json"), legacy))
}

fn decode(bytes: &[u8]) -> io::Result<(Workspace, bool)> {
    let mut value: serde_json::Value = serde_json::from_slice(bytes)?;
    if let Some(boards) = value
        .get_mut("boards")
        .and_then(serde_json::Value::as_array_mut)
    {
        for board in boards {
            migrate_widths(board);
        }
        let legacy_theme = value
            .get("settings")
            .is_some_and(|settings| settings.get("theme").is_none());
        let mut workspace: Workspace = serde_json::from_value(value)?;
        const OLD_PALETTE: [Rgb; 5] = [
            [172, 185, 199],
            [140, 197, 243],
            [142, 211, 164],
            [232, 202, 129],
            [237, 130, 139],
        ];
        if legacy_theme && workspace.settings.palette == OLD_PALETTE {
            workspace.settings.palette = workspace.settings.theme.status_colors();
        }
        Ok((workspace, false))
    } else {
        migrate_widths(&mut value);
        let mut board: Board = serde_json::from_value(value)?;
        board.id = 1;
        Ok((Workspace::new(board), true))
    }
}

fn migrate_widths(board: &mut serde_json::Value) {
    use serde_json::Value;
    if let Some(lists) = board.get_mut("lists").and_then(Value::as_array_mut) {
        for list in lists.iter_mut().filter_map(Value::as_object_mut) {
            if let Some(width) = list
                .remove("width")
                .filter(|width| width.as_u64() != Some(OLD_DEFAULT_WIDTH))
            {
                list.entry("fixed_width").or_insert(width);
            }
        }
    }
}

fn read_legacy(path: Option<&Path>) -> io::Result<Option<Workspace>> {
    let Some(path) = path else { return Ok(None) };
    match fs::read(path) {
        Ok(bytes) => {
            let (workspace, _) = decode(&bytes)
                .map_err(|err| invalid(format!("could not import {}: {err}", path.display())))?;
            let untouched = workspace.boards.len() == 1
                && workspace.boards[0].title == DEFAULT_BOARD_TITLE
                && workspace.boards[0].archive.is_empty()
                && workspace.boards[0].next_id == 4
                && workspace.boards[0]
                    .lists
                    .iter()
                    .map(|list| (list.title.as_str(), list.cards.len()))
                    .eq([("Backlog", 0), ("Up next", 0), ("Review", 0)]);
            Ok((!untouched).then_some(workspace))
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

fn null_default<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(
    d: D,
) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

#[cfg(test)]
pub fn demo() -> Workspace {
    let mut board = Board::new(1, "Studio board".into());
    for title in ["Backlog", "Up next", "Review"] {
        board.add_list(title.into());
    }
    for (list, title, status, label) in [
        (0, "Outline the next release", Status::Todo, "planning"),
        (0, "Review feedback from beta", Status::Todo, "research"),
        (0, "Sketch empty states", Status::Todo, "design"),
        (1, "Build settings screen", Status::Doing, "dev"),
        (1, "Connect analytics", Status::Halted, "data"),
        (1, "Polish keyboard navigation", Status::Doing, "dev"),
        (2, "Refresh onboarding copy", Status::Done, "content"),
        (2, "Run terminal compatibility checks", Status::Done, "qa"),
    ] {
        let id = board.id();
        board.lists[list].cards.push(Card {
            id,
            title: title.into(),
            status,
            labels: vec![label.into()],
            ..Card::default()
        });
    }
    Workspace::new(board)
}
