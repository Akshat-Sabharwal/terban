use crate::{
    export::Format,
    layout::{CardLines, CardStack, Pane, View, CARD_INSET_X, MIN_LIST_HEIGHT, MIN_TERMINAL},
    model::{
        tag_key, Axis, Board, Card, Id, List, Rgb, Settings, Sizing, Status, Store, Tag, Workspace,
        DEFAULT_BOARD_TITLE, MAX_TAGS, MIN_WIDTH,
    },
};
use crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::{Position, Rect};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    time::{Duration, Instant},
};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy)]
pub enum Action {
    Create,
    Update,
    Delete,
    NewList,
    TopMenu,
    OpenListActions(Id),
    RunListCommand(ListCommand),
    ListVisibility,
    VisibilityChoice(usize),
    ShowAllLists,
    ShowOnlyList,
    ApplyVisibility,
    Command(usize),
    SettingRow(usize),
    EditField(usize),
    OpenTags,
    TagChoice(usize),
    ApplyTags,
    ColorTag,
    TagSwatch(Rgb),
    Slider(usize, u8),
    SaveSettings,
    SaveEdit,
    Help,
    Save,
    Close,
    Menu(usize),
    NewBoard,
    RenameBoard(usize),
    DeleteBoard(usize),
    Pan(i32),
    PanTrack,
}

#[derive(Clone, Copy)]
pub enum ListCommand {
    Rename,
    Pin,
    Collapse,
    Hide,
    MoveEarlier,
    MoveLater,
    ResetWidth,
    Delete,
}

pub const COMMANDS: [(&str, char); 11] = [
    ("New list", 'N'),
    ("Boards", 'B'),
    ("Archive", 'A'),
    ("Status legend", 'i'),
    ("Settings", ','),
    ("Cycle layout", 'v'),
    ("Fit screen", 'F'),
    ("Fit content", 'C'),
    ("Export Markdown", 'Y'),
    ("Export JSON", 'W'),
    ("Help", '?'),
];

pub const THEME_ROW: usize = 0;
pub const LIST_BACKGROUND_ROW: usize = 1;
pub const CONTRAST_ROW: usize = 2;
pub const COMPLETED_ROW: usize = 3;
pub const CANCELLED_ROW: usize = 4;
pub const FIRST_STATUS_ROW: usize = 5;

pub fn help_height(screen: u16) -> u16 {
    screen.saturating_sub(2).min(28)
}

pub fn visibility_height(screen: u16, count: usize) -> u16 {
    (count.min(15) as u16 + 5).clamp(8, screen.saturating_sub(3).max(8))
}

pub type Hits = Vec<(Rect, Action)>;

#[derive(Default)]
pub struct ListView {
    pub row: usize,
    pub top: i32,
    reveal: bool,
}

#[derive(Default)]
struct History {
    undo: Vec<Board>,
    redo: Vec<Board>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Prompt {
    NewList,
    RenameList(Id),
    NewBoard,
    RenameBoard(Id),
    Search,
    Export(Format),
}

impl Prompt {
    pub fn heading(self) -> &'static str {
        match self {
            Self::NewList => "New list",
            Self::RenameList(_) => "Rename list",
            Self::NewBoard => "New board",
            Self::RenameBoard(_) => "Rename board",
            Self::Search => "Search cards",
            Self::Export(format) => format.title(),
        }
    }
}

#[derive(Clone, Copy)]
enum Delete {
    Card(Id, Id),
    List(Id),
    Board(Id),
}

pub enum Overlay {
    Help(usize),
    Commands(usize),
    ListActions {
        list: Id,
        row: usize,
    },
    Boards(usize),
    ListVisibility(VisibilityPicker),
    Archive(usize),
    Settings(SettingsDialog),
    Tags(TagPicker),
    Prompt(Prompt, Input),
    Details(Card, usize),
    Edit {
        list: Id,
        card: Id,
        fields: [Input; 5],
        tags: TagEdits,
        active: usize,
    },
}

pub struct VisibilityPicker {
    pub row: usize,
    pub shown: HashSet<Id>,
}

pub struct SettingsDialog {
    pub value: Settings,
    pub row: usize,
    pub picker: Option<ColorPicker>,
}

pub struct ColorPicker {
    pub row: usize,
    pub original: Option<Rgb>,
    pub hex: Input,
}

fn parse_hex(text: &str) -> Option<Rgb> {
    let hex = text.trim();
    let hex = hex.strip_prefix('#').unwrap_or(hex);
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let [_, red, green, blue] = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
    Some([red, green, blue])
}

impl ColorPicker {
    fn rgb(&self) -> Option<Rgb> {
        parse_hex(&self.hex.text)
    }
}

fn rgb_input(rgb: [u8; 3]) -> Input {
    let [r, g, b] = rgb;
    Input::new(format!("#{r:02X}{g:02X}{b:02X}"))
}

impl SettingsDialog {
    pub fn color_label(&self) -> &'static str {
        if self.row == LIST_BACKGROUND_ROW {
            "List background"
        } else {
            Status::ALL[self.row - FIRST_STATUS_ROW].label()
        }
    }

    fn color_override(&self) -> Option<Rgb> {
        if self.row == LIST_BACKGROUND_ROW {
            self.value.list_background
        } else {
            Some(self.value.palette[self.row - FIRST_STATUS_ROW])
        }
    }

    pub fn color(&self) -> Rgb {
        self.color_override()
            .unwrap_or_else(|| self.value.list_background())
    }

    fn set_color(&mut self, rgb: Option<Rgb>) {
        if self.row == LIST_BACKGROUND_ROW {
            self.value.list_background = rgb;
        } else {
            self.value.palette[self.row - FIRST_STATUS_ROW] = rgb.unwrap();
        }
    }

    fn preview_hex(&mut self) {
        if let Some(rgb) = self.picker.as_ref().and_then(ColorPicker::rgb) {
            self.set_color(Some(rgb));
        }
    }

    fn set_slider(&mut self, row: usize, value: u8) {
        if self.picker.is_some() {
            let mut rgb = self.color();
            rgb[row] = value;
            self.set_color(Some(rgb));
            let picker = self.picker.as_mut().unwrap();
            picker.row = row;
            picker.hex = rgb_input(rgb);
        } else {
            self.row = CONTRAST_ROW;
            self.value.contrast = value;
        }
    }

    fn choose(&mut self) {
        match self.row {
            THEME_ROW => self.value.cycle_theme(1),
            CONTRAST_ROW => {}
            COMPLETED_ROW => self.value.archive_done = !self.value.archive_done,
            CANCELLED_ROW => self.value.archive_cancelled = !self.value.archive_cancelled,
            _ => {
                self.picker = Some(ColorPicker {
                    row: 0,
                    original: self.color_override(),
                    hex: rgb_input(self.color()),
                });
            }
        }
    }
}

#[derive(Default)]
pub struct Input {
    pub text: String,
    pub cursor: usize,
}

impl Input {
    pub fn new(text: String) -> Self {
        Self {
            cursor: text.len(),
            text,
        }
    }

    fn prev(&self) -> usize {
        self.text[..self.cursor]
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |(i, _)| i)
    }

    fn next(&self) -> usize {
        self.text[self.cursor..]
            .graphemes(true)
            .next()
            .map_or(self.cursor, |g| self.cursor + g.len())
    }

    fn insert(&mut self, text: &str) {
        self.text.insert_str(self.cursor, text);
        self.cursor += text.len();
        // Inserting beside a combining character can merge two graphemes.
        if let Some((start, grapheme)) = self
            .text
            .grapheme_indices(true)
            .find(|(i, g)| *i < self.cursor && self.cursor < *i + g.len())
        {
            self.cursor = start + grapheme.len();
        }
    }

    pub fn paste(&mut self, text: &str, multiline: bool) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let clean: String = text
            .chars()
            .filter_map(|c| match c {
                '\n' if multiline => Some(c),
                '\n' | '\t' => Some(' '),
                c if !c.is_control() => Some(c),
                _ => None,
            })
            .collect();
        self.insert(&clean);
    }

    pub fn key(&mut self, key: KeyEvent, multiline: bool) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Left => self.cursor = self.prev(),
            KeyCode::Right => self.cursor = self.next(),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.text.len(),
            KeyCode::Backspace if self.cursor != 0 => {
                let start = self.prev();
                self.text.replace_range(start..self.cursor, "");
                self.cursor = start;
            }
            KeyCode::Delete if self.cursor != self.text.len() => {
                self.text.replace_range(self.cursor..self.next(), "");
            }
            KeyCode::Char('a') if ctrl => self.cursor = 0,
            KeyCode::Char('e') if ctrl => self.cursor = self.text.len(),
            KeyCode::Char('u') if ctrl => {
                self.text.clear();
                self.cursor = 0;
            }
            KeyCode::Char('w') if ctrl => {
                let old = self.cursor;
                let trimmed = self.text[..old].trim_end();
                let start = trimmed
                    .rfind(char::is_whitespace)
                    .map_or(0, |i| i + trimmed[i..].chars().next().unwrap().len_utf8());
                self.text.replace_range(start..old, "");
                self.cursor = start;
            }
            KeyCode::Char('j') if ctrl && multiline => self.insert("\n"),
            KeyCode::Char(c)
                if !ctrl && !key.modifiers.contains(KeyModifiers::ALT) && !c.is_control() =>
            {
                self.insert(c.encode_utf8(&mut [0; 4]));
            }
            _ => {}
        }
    }
}

#[derive(Clone, Default)]
pub struct TagEdits {
    pub labels: Vec<String>,
    pub updates: BTreeMap<String, Tag>,
}

pub struct TagPicker {
    pub search: Input,
    pub row: usize,
    pub edits: TagEdits,
    catalog: BTreeMap<String, Tag>,
    pub color: Option<TagColor>,
    back: Option<Box<Overlay>>,
}

pub struct TagColor {
    pub tag: Tag,
    pub input: Input,
}

impl TagColor {
    pub fn preview(&self) -> Option<Rgb> {
        parse_hex(&self.input.text)
    }
}

impl TagPicker {
    pub fn choices(&self) -> Vec<(Tag, bool)> {
        let query = tag_key(&self.search.text);
        let mut choices: Vec<_> = self
            .catalog
            .iter()
            .filter(|(key, _)| key.contains(&query))
            .map(|(_, tag)| (tag.clone(), false))
            .collect();
        if let Some(index) = choices
            .iter()
            .position(|(tag, _)| tag_key(&tag.name) == query)
        {
            choices[..=index].rotate_right(1);
        }
        if !query.is_empty() && !self.catalog.contains_key(&query) {
            choices.push((
                Tag {
                    name: self.search.text.trim().to_owned(),
                    color: None,
                },
                true,
            ));
        }
        choices
    }

    pub fn selected(&self, name: &str) -> bool {
        let key = tag_key(name);
        self.edits.labels.iter().any(|label| tag_key(label) == key)
    }

    fn toggle(&mut self) -> Result<(), &'static str> {
        let Some((tag, _)) = self.choices().into_iter().nth(self.row) else {
            return Ok(());
        };
        let key = tag_key(&tag.name);
        if self.selected(&tag.name) {
            self.edits.labels.retain(|label| tag_key(label) != key);
        } else if self.edits.labels.len() >= MAX_TAGS {
            return Err("A card can have up to 3 tags");
        } else {
            self.edits.labels.push(tag.name.clone());
        }
        self.remember(tag);
        Ok(())
    }

    fn remember(&mut self, tag: Tag) {
        let key = tag_key(&tag.name);
        let is_new = self.catalog.insert(key.clone(), tag.clone()).is_none();
        if is_new && key == tag_key(&self.search.text) {
            self.row = 0;
        }
        self.edits.updates.insert(key, tag);
    }

    fn edit_color(&mut self) {
        if let Some((tag, _)) = self.choices().into_iter().nth(self.row) {
            let input = tag.color.map_or_else(Input::default, rgb_input);
            self.color = Some(TagColor { tag, input });
        }
    }

    fn save_color(&mut self) -> Result<(), &'static str> {
        let Some(color) = &self.color else {
            return Ok(());
        };
        let rgb = if color.input.text.trim().is_empty() {
            None
        } else {
            Some(color.preview().ok_or("Use a color such as #7AA88F")?)
        };
        let tag = Tag {
            name: color.tag.name.clone(),
            color: rgb,
        };
        self.remember(tag);
        self.color = None;
        Ok(())
    }
}

pub struct Draft {
    pub list: Id,
    pub tags: TagEdits,
    pub card: Option<Id>,
    pub input: Input,
}

#[derive(Clone, Copy)]
pub enum Drag {
    Card(Id, Id),
    List(Id),
    Width {
        list: Id,
        original: u16,
        preview: u16,
        start_pan: i32,
    },
    Height {
        list: Id,
        original: u16,
        preview: u16,
        start_pan: i32,
    },
    Pan {
        grab: i32,
    },
    Slider(usize),
}

#[derive(Clone, Copy)]
pub struct Gesture {
    pub drag: Drag,
    pub start: Position,
    pub position: Position,
    pub active: bool,
}

struct CardClick {
    list: Id,
    card: Id,
    position: Position,
    time: Instant,
}

impl CardClick {
    fn matches_position(&self, list: Id, position: Position) -> bool {
        self.list == list
            && positions_close(self.position, position)
            && self.time.elapsed() <= Duration::from_millis(350)
    }
}

struct ArchiveTransition {
    started: Instant,
    card: Id,
    saved: Board,
}

pub struct App {
    pub workspace: Workspace,
    store: Option<Store>,
    history: HashMap<Id, History>,
    deleted_boards: Vec<(usize, Board)>,
    pub focus: Option<Id>,
    pub lists: HashMap<Id, ListView>,
    pub pan: (i32, i32),
    reveal: bool,
    pub query: String,
    pub filter: Option<Status>,
    pub draft: Option<Draft>,
    pub overlay: Option<Overlay>,
    pub legend: bool,
    pub mouse: Option<Position>,
    pub gesture: Option<Gesture>,
    last_click: Option<CardClick>,
    pub message: Option<(String, bool)>,
    pub quit: bool,
    pending_archive: Option<ArchiveTransition>,
}

impl App {
    pub fn new(workspace: Workspace, store: Option<Store>) -> Self {
        let focus = workspace.boards[workspace.current()]
            .visible_lists()
            .next()
            .map(|list| list.id);
        Self {
            workspace,
            store,
            history: HashMap::new(),
            deleted_boards: Vec::new(),
            focus,
            lists: HashMap::new(),
            pan: (0, 0),
            reveal: false,
            query: String::new(),
            filter: None,
            draft: None,
            overlay: None,
            legend: false,
            mouse: None,
            gesture: None,
            last_click: None,
            message: None,
            quit: false,
            pending_archive: None,
        }
    }

    pub fn board(&self) -> &Board {
        &self.workspace.boards[self.workspace.current()]
    }

    fn focused_list(&self) -> Option<Id> {
        self.focus
            .filter(|&id| {
                self.board()
                    .list(id)
                    .is_some_and(|i| !self.board().lists[i].hidden)
            })
            .or_else(|| self.board().visible_lists().next().map(|list| list.id))
    }

    pub fn view(&self, screen: Rect) -> View {
        let mut view = View::new(screen, self.board(), None);
        if let Some(gesture) = self.gesture.filter(|gesture| gesture.active) {
            let preview = match gesture.drag {
                Drag::Width { list, preview, .. } => Some(view.resize_layout(list, preview)),
                Drag::Height { list, preview, .. } => {
                    Some(view.resize_height_layout(list, preview))
                }
                _ => None,
            };
            if let Some(layout) = preview {
                view = View::new(screen, self.board(), Some(&layout));
            }
        }
        let focused = self.focused_list();
        for (pane, list) in view.panes.iter().zip(self.board().visible_lists()) {
            if pane.collapsed {
                view.stacks.insert(pane.id, CardStack::default());
                continue;
            }
            let width = (pane.body().w - 2 * CARD_INSET_X) as usize;
            let draft = self.draft.as_ref().filter(|draft| draft.list == list.id);
            let adding = draft.is_some_and(|draft| draft.card.is_none());
            let visible = self.visible(list.id);
            let selected = if focused == Some(list.id) && !adding {
                let row = self.lists.get(&list.id).map_or(0, |state| state.row);
                visible
                    .get(row.min(visible.len().saturating_sub(1)))
                    .copied()
            } else {
                None
            };
            let mut stack = CardStack::default();
            for index in visible {
                let card = &list.cards[index];
                let editing = draft.is_some_and(|draft| draft.card == Some(card.id));
                let mut preview;
                let card = if let Some(draft) = draft.filter(|_| editing) {
                    preview = card.clone();
                    preview.labels.clone_from(&draft.tags.labels);
                    &preview
                } else {
                    card
                };
                stack.push(
                    Some(index),
                    CardLines::new(card, width, selected == Some(index), editing),
                );
            }
            if let Some(draft) = draft.filter(|_| adding) {
                let preview = Card {
                    labels: draft.tags.labels.clone(),
                    ..Card::default()
                };
                stack.push(None, CardLines::new(&preview, width, false, true));
            }
            view.stacks.insert(pane.id, stack);
        }
        view
    }

    fn card_visible(&self, card: &Card) -> bool {
        self.pending_archive
            .as_ref()
            .is_some_and(|transition| transition.card == card.id)
            || card.matches(&self.query, self.filter)
    }

    pub fn visible(&self, id: Id) -> Vec<usize> {
        let Some(index) = self.board().list(id) else {
            return Vec::new();
        };
        self.board().lists[index]
            .cards
            .iter()
            .enumerate()
            .filter_map(|(i, card)| self.card_visible(card).then_some(i))
            .collect()
    }

    pub fn fit(&mut self, view: &View) {
        self.focus = self.focused_list();
        if !matches!(
            self.gesture.map(|gesture| gesture.drag),
            Some(Drag::Width { .. } | Drag::Height { .. })
        ) {
            self.pan = view.clamp(self.pan);
        }
        if self.reveal {
            if let Some(pane) = self.focus.and_then(|id| view.pane(id)) {
                self.pan = view.reveal(self.pan, pane.area);
            }
            self.reveal = false;
        }
        for pane in &view.panes {
            if pane.collapsed {
                continue;
            }
            let stack = view.stack(pane.id);
            let draft = self.draft.as_ref().filter(|draft| draft.list == pane.id);
            let count = stack.items.len();
            let state = self.lists.entry(pane.id).or_default();
            let row = state.row.min(count.saturating_sub(1));
            state.reveal |= self.focus == Some(pane.id) && state.row != row;
            state.row = row;
            state.top = state.top.min(stack.max_scroll(*pane));
            if draft.is_some_and(|draft| draft.card.is_none()) {
                state.row = count.saturating_sub(1);
                state.top = stack.max_scroll(*pane);
            } else if state.reveal
                || draft.is_some()
                || !stack
                    .visible_rows(state.top, pane.body().h)
                    .contains(&state.row)
            {
                state.top =
                    stack.reveal(*pane, state.top, state.row, state.reveal || draft.is_some());
            }
            state.reveal = false;
        }
    }

    fn focus(&mut self, id: Id) {
        if self.focus != Some(id) {
            self.lists.entry(id).or_default().reveal = true;
        }
        self.focus = Some(id);
        self.reveal = true;
    }

    pub fn resized(&mut self) {
        self.gesture = None;
        self.reveal = true;
    }

    fn select(&mut self, list: Id, card: Id) {
        self.focus(list);
        let index = self.board().card(list, card).map(|(_, i)| i);
        if let Some(row) = self.visible(list).iter().position(|i| Some(*i) == index) {
            let state = self.lists.entry(list).or_default();
            state.row = row;
            state.reveal = true;
        }
    }

    fn selected(&self) -> Option<(usize, usize)> {
        let id = self.focus?;
        let list = self.board().list(id)?;
        if self.board().lists[list].collapsed || self.board().lists[list].hidden {
            return None;
        }
        let row = self.lists.get(&id).map_or(0, |state| state.row);
        Some((list, *self.visible(id).get(row)?))
    }

    fn info(&mut self, text: impl Into<String>) {
        self.message = Some((text.into(), false));
    }

    fn error(&mut self, text: impl Into<String>) {
        self.message = Some((text.into(), true));
    }

    fn save(&mut self, workspace: Workspace) -> bool {
        if let Some(store) = &self.store {
            if let Err(err) = store.save(&workspace) {
                self.error(format!("Save failed · {err}"));
                return false;
            }
        }
        self.workspace = workspace;
        true
    }

    fn commit(&mut self, board: Board, notice: impl Into<String>) -> bool {
        self.commit_tags(board, &BTreeMap::new(), notice)
    }

    fn commit_tags(
        &mut self,
        board: Board,
        tags: &BTreeMap<String, Tag>,
        notice: impl Into<String>,
    ) -> bool {
        let index = self.workspace.current();
        let previous = self.board().clone();
        let board_changed = previous != board;
        if !board_changed
            && tags
                .iter()
                .all(|(key, tag)| self.workspace.tags.get(key) == Some(tag))
        {
            return true;
        }
        let mut workspace = self.workspace.clone();
        workspace.boards[index] = board;
        workspace.tags.extend(tags.clone());
        if !self.save(workspace) {
            return false;
        }
        if board_changed {
            let history = self.history.entry(previous.id).or_default();
            if history.undo.len() == 80 {
                history.undo.remove(0);
            }
            history.undo.push(previous);
            history.redo.clear();
        }
        self.info(notice);
        true
    }

    fn undo(&mut self, redo: bool) {
        let id = self.board().id;
        let history = self.history.entry(id).or_default();
        let from = if redo { &history.redo } else { &history.undo };
        let Some(mut board) = from.last().cloned() else {
            self.info(if redo {
                "Nothing to redo"
            } else {
                "Nothing to undo"
            });
            return;
        };
        let current = self.board().clone();
        board.next_id = board.next_id.max(current.next_id);
        let active: Vec<_> = Status::ALL
            .into_iter()
            .filter(|&status| self.workspace.settings.autoarchives(status))
            .collect();
        board.archive_statuses(&active);
        let mut workspace = self.workspace.clone();
        let index = workspace.current();
        workspace.boards[index] = board;
        if self.save(workspace) {
            let history = self.history.entry(id).or_default();
            if redo {
                history.redo.pop();
                history.undo.push(current);
            } else {
                history.undo.pop();
                history.redo.push(current);
            }
            self.reveal = true;
            self.info(if redo { "Redone" } else { "Undone" });
        }
    }

    fn reset_view(&mut self) {
        self.focus = None;
        self.focus = self.focused_list();
        self.lists.clear();
        self.pan = (0, 0);
        self.query.clear();
        self.filter = None;
        self.legend = false;
        self.last_click = None;
        self.reveal = true;
    }

    fn switch_board(&mut self, index: usize) -> bool {
        let Some(board) = self.workspace.boards.get(index) else {
            return false;
        };
        if board.id == self.workspace.recent {
            return true;
        }
        let id = board.id;
        let title = board.title.clone();
        let mut workspace = self.workspace.clone();
        workspace.recent = id;
        if self.save(workspace) {
            self.reset_view();
            self.info(format!("Opened {title}"));
            return true;
        }
        false
    }

    fn start_draft(&mut self, list: Option<Id>) {
        let Some(list) = list else {
            self.overlay = Some(Overlay::Prompt(Prompt::NewList, Input::default()));
            return;
        };
        if self
            .board()
            .list(list)
            .is_some_and(|index| self.board().lists[index].collapsed)
        {
            self.info("Expand the list to add a card");
            return;
        }
        self.focus(list);
        self.draft = Some(Draft {
            list,
            tags: TagEdits::default(),
            card: None,
            input: Input::default(),
        });
        self.message = None;
    }

    fn start_rename(&mut self, list: Id, card: Id) {
        if let Some((index, item)) = self.board().card(list, card) {
            let current = &self.board().lists[index].cards[item];
            let title = crate::layout::single(&current.title);
            let tags = TagEdits {
                labels: current.labels.clone(),
                ..TagEdits::default()
            };
            self.select(list, card);
            self.draft = Some(Draft {
                list,
                card: Some(card),
                tags,
                input: Input::new(title),
            });
            self.message = None;
        }
    }

    fn submit_draft(&mut self) {
        let Some(draft) = self.draft.as_ref() else {
            return;
        };
        let title = draft.input.text.trim().to_owned();
        if title.is_empty() {
            self.error("Enter a card title");
            return;
        }
        let list = draft.list;
        let existing = draft.card;
        let tags = draft.tags.clone();
        let mut board = self.board().clone();
        let Some(index) = board.list(list) else {
            return;
        };
        let (card, message) = if let Some(id) = existing {
            let Some((_, item)) = board.card(list, id) else {
                return;
            };
            let card = &mut board.lists[index].cards[item];
            card.title = title;
            card.labels.clone_from(&tags.labels);
            (&*card, "Card updated")
        } else {
            let id = board.id();
            let cards = &mut board.lists[index].cards;
            cards.push(Card {
                id,
                title,
                labels: tags.labels.clone(),
                ..Card::default()
            });
            (cards.last().unwrap(), "Card added")
        };
        let hidden = !card.matches(&self.query, self.filter);
        let id = card.id;
        if self.commit_tags(board, &tags.updates, message) {
            self.draft = None;
            if hidden {
                self.filter = None;
                self.query.clear();
                self.info(format!("{message} · filters cleared"));
            }
            self.select(list, id);
        }
    }

    fn set_status(&mut self, status: Status) {
        let Some((list, index)) = self.selected() else {
            return;
        };
        let mut board = self.board().clone();
        let card = &mut board.lists[list].cards[index];
        card.status = status;
        if self.workspace.settings.autoarchives(status) {
            let id = card.id;
            let visible = board.clone();
            board.archive_card(list, index);
            if self.commit(board, format!("Marked {} and archived", status.label())) {
                let saved = self.board().clone();
                let current = self.workspace.current();
                self.workspace.boards[current] = visible;
                self.pending_archive = Some(ArchiveTransition {
                    started: Instant::now(),
                    card: id,
                    saved,
                });
            }
            return;
        }
        let hidden = !card.matches(&self.query, self.filter);
        let suffix = if hidden { " · hidden by filter" } else { "" };
        self.commit(board, format!("Marked {}{suffix}", status.label()));
    }

    fn edit_card(&mut self) {
        let Some((list, card)) = self.selected() else {
            return;
        };
        let list = &self.board().lists[list];
        let card = &list.cards[card];
        self.overlay = Some(Overlay::Edit {
            list: list.id,
            card: card.id,
            fields: [
                card.title.clone(),
                card.notes.clone(),
                String::new(),
                card.due.clone(),
                card.priority.clone(),
            ]
            .map(Input::new),
            tags: TagEdits {
                labels: card.labels.clone(),
                ..TagEdits::default()
            },
            active: 0,
        });
        self.message = None;
    }

    fn open_card(&mut self) {
        if let Some((list, card)) = self.selected() {
            self.overlay = Some(Overlay::Details(
                self.board().lists[list].cards[card].clone(),
                0,
            ));
        }
    }

    fn toggle_card_pin(&mut self) {
        let Some((list, card)) = self.selected() else {
            return;
        };
        let mut board = self.board().clone();
        let list_id = board.lists[list].id;
        let card = &mut board.lists[list].cards[card];
        card.pinned = !card.pinned;
        let id = card.id;
        let message = if card.pinned {
            "Card pinned"
        } else {
            "Card unpinned"
        };
        board.lists[list].cards.sort_by_key(|card| !card.pinned);
        if self.commit(board, message) {
            self.select(list_id, id);
        }
    }

    fn toggle_list_pin(&mut self, id: Id) {
        let mut board = self.board().clone();
        let Some(index) = board.list(id) else { return };
        let list = &mut board.lists[index];
        list.pinned = !list.pinned;
        let message = if list.pinned {
            "List pinned in place"
        } else {
            "List unpinned"
        };
        self.commit(board, message);
    }

    fn move_card(&mut self, from: Id, card: Id, to: Id, slot: usize) {
        let mut board = self.board().clone();
        let Some((from, index)) = board.card(from, card) else {
            return;
        };
        let Some(dest) = board.list(to) else { return };
        if board.move_card(from, index, dest, slot) {
            if self.commit(board, "Card moved") {
                self.select(to, card);
            }
        } else if from != dest {
            self.info("Move cards within their pinned or unpinned group");
        }
    }

    fn send_card(&mut self, to: Option<Id>) {
        let Some(to) = to else { return };
        let Some((from, card)) = self.selected() else {
            return;
        };
        let source = &self.board().lists[from];
        if source.id != to {
            let dest = self.board().list(to).unwrap();
            self.move_card(
                source.id,
                source.cards[card].id,
                to,
                if source.cards[card].pinned {
                    self.board().lists[dest]
                        .cards
                        .partition_point(|card| card.pinned)
                } else {
                    self.board().lists[dest].cards.len()
                },
            );
        }
    }

    fn reorder_card(&mut self, delta: isize) {
        let Some((list, card)) = self.selected() else {
            return;
        };
        let list = &self.board().lists[list];
        let row = self.lists.get(&list.id).map_or(0, |state| state.row);
        let visible = self.visible(list.id);
        let mut next = row;
        let neighbor = loop {
            let Some(candidate) = next
                .checked_add_signed(delta)
                .filter(|&row| row < visible.len())
            else {
                return;
            };
            next = candidate;
            let index = visible[next];
            if list.cards[index].pinned == list.cards[card].pinned {
                break index;
            }
        };
        self.move_card(
            list.id,
            list.cards[card].id,
            list.id,
            neighbor + usize::from(delta > 0),
        );
    }

    fn move_list(&mut self, from: Id, to: Id) {
        let mut board = self.board().clone();
        if let (Some(from), Some(to)) = (board.list(from), board.list(to)) {
            let id = board.lists[from].id;
            if board.lists[from].pinned {
                self.info("Unpin this list to move it");
                return;
            }
            if board.move_list(from, to) && self.commit(board, "List reordered") {
                self.focus(id);
            }
        }
    }

    fn list_move_target(&self, from: usize, earlier: bool) -> Option<Id> {
        let lists = &self.board().lists;
        let movable = |list: &&List| !list.pinned && !list.hidden;
        let target = if earlier {
            lists[..from].iter().rev().find(movable)
        } else {
            lists[from + 1..].iter().find(movable)
        };
        target.map(|list| list.id)
    }

    pub fn list_actions(&self, id: Id) -> Vec<(ListCommand, &'static str)> {
        let Some(index) = self.board().list(id) else {
            return Vec::new();
        };
        let list = &self.board().lists[index];
        let mut actions = vec![
            (ListCommand::Rename, "Rename list"),
            (
                ListCommand::Pin,
                if list.pinned {
                    "Unpin list"
                } else {
                    "Pin list"
                },
            ),
            (
                ListCommand::Collapse,
                if list.collapsed {
                    "Expand list"
                } else {
                    "Collapse list"
                },
            ),
            (ListCommand::Hide, "Hide list"),
        ];
        if !list.pinned && self.list_move_target(index, true).is_some() {
            actions.push((ListCommand::MoveEarlier, "Move earlier"));
        }
        if !list.pinned && self.list_move_target(index, false).is_some() {
            actions.push((ListCommand::MoveLater, "Move later"));
        }
        if !list.collapsed {
            actions.push((ListCommand::ResetWidth, "Reset width"));
        }
        actions.push((ListCommand::Delete, "Delete list"));
        actions
    }

    fn open_list_actions(&mut self, list: Id) {
        if matches!(self.overlay, Some(Overlay::ListActions { list: open, .. }) if open == list) {
            self.overlay = None;
            return;
        }
        self.focus(list);
        self.gesture = None;
        self.message = None;
        self.overlay = Some(Overlay::ListActions { list, row: 0 });
    }

    fn run_list_command(&mut self, id: Id, command: ListCommand, view: &View) {
        let Some(index) = self.board().list(id) else {
            return;
        };
        match command {
            ListCommand::Rename => {
                let title = self.board().lists[index].title.clone();
                self.overlay = Some(Overlay::Prompt(Prompt::RenameList(id), Input::new(title)));
            }
            ListCommand::Pin => self.toggle_list_pin(id),
            ListCommand::Collapse => self.toggle_collapse(id),
            ListCommand::Hide => {
                let mut board = self.board().clone();
                board.lists[index].hidden = true;
                self.save_visibility(board);
            }
            ListCommand::MoveEarlier | ListCommand::MoveLater => {
                if let Some(target) =
                    self.list_move_target(index, matches!(command, ListCommand::MoveEarlier))
                {
                    self.move_list(id, target);
                }
            }
            ListCommand::ResetWidth => {
                if view.pane(id).is_some_and(|pane| !pane.collapsed) {
                    self.change_width(view, id, None);
                    self.reveal = true;
                }
            }
            ListCommand::Delete => {
                self.delete(Delete::List(id));
            }
        }
    }

    fn ordered(&self, delta: isize, wrap: bool) -> Option<Id> {
        let lists: Vec<_> = self.board().visible_lists().map(|list| list.id).collect();
        let focus = self.focus?;
        let index = lists.iter().position(|&id| id == focus)?;
        let index = if wrap {
            (index as isize + delta).rem_euclid(lists.len() as isize) as usize
        } else {
            index.checked_add_signed(delta)?
        };
        lists.get(index).copied()
    }

    fn change_width(&mut self, view: &View, id: Id, width: Option<u16>) {
        let mut board = self.board().clone();
        let Some(origin) = view.pane(id).filter(|pane| !pane.collapsed) else {
            return;
        };
        let (members, neighbors) = view.resize_partition(origin);
        let members: HashSet<_> = members
            .into_iter()
            .filter(|pane| !pane.collapsed)
            .map(|pane| pane.id)
            .collect();
        let notice = if let Some(width) = width {
            let layout = view.resize_layout(id, width);
            let actual = layout.widths[&id];
            if actual == origin.area.w as u16 {
                return;
            }
            for pane in view.panes.iter().filter(|pane| !pane.collapsed) {
                let width = layout.widths[&pane.id];
                if width != pane.area.w as u16 {
                    let index = board.list(pane.id).unwrap();
                    let list = &mut board.lists[index];
                    if members.contains(&pane.id) || list.fixed_width.is_some() {
                        list.fixed_width = Some(width);
                    }
                }
            }
            board.resize_layout = Some(layout);
            format!("List width · {actual} columns")
        } else {
            for list in &mut board.lists {
                if members.contains(&list.id) {
                    list.fixed_width = None;
                }
            }
            board.resize_layout = board.resize_layout.take().and_then(|mut layout| {
                if layout.viewport == view.area.width {
                    layout.widths.retain(|id, _| {
                        !members.contains(id) && !neighbors.iter().any(|pane| pane.id == *id)
                    });
                } else {
                    layout.widths.clear();
                }
                (!layout.widths.is_empty() || !layout.heights.is_empty()).then_some(layout)
            });
            "List width · automatic".into()
        };
        self.commit(board, notice);
    }

    fn change_height(&mut self, view: &View, id: Id, height: u16) {
        let Some(pane) = view.pane(id).filter(|pane| view.can_drag_height(*pane)) else {
            return;
        };
        let layout = view.resize_height_layout(id, height);
        let actual = layout.heights[&id];
        if i32::from(actual) != pane.area.h {
            let mut board = self.board().clone();
            board.resize_layout = Some(layout);
            self.commit(board, format!("List height · {actual} rows"));
        }
    }

    fn adjust_width(&mut self, view: &View, delta: i16) {
        if let Some(pane) = self
            .focus
            .and_then(|id| view.pane(id))
            .filter(|pane| !pane.collapsed)
        {
            let width = (pane.area.w as u16)
                .saturating_add_signed(delta)
                .max(MIN_WIDTH);
            if width != pane.area.w as u16 {
                self.change_width(view, pane.id, Some(width));
            }
        }
    }

    fn toggle_collapse(&mut self, id: Id) {
        let mut board = self.board().clone();
        if let Some(index) = board.list(id) {
            let list = &mut board.lists[index];
            list.collapsed = !list.collapsed;
            let message = if list.collapsed {
                "List collapsed"
            } else {
                "List expanded"
            };
            if self.commit(board, message) {
                self.focus(id);
            }
        }
    }

    fn toggle_axis(&mut self) {
        let mut board = self.board().clone();
        board.axis.toggle();
        board.resize_layout = None;
        let direction = board.axis.label();
        if self.commit(board, format!("{direction} layout")) {
            self.pan = (0, 0);
            self.reveal = true;
        }
    }

    fn toggle_stack(&mut self) {
        if self.board().axis == Axis::Grid {
            self.info("Switch to horizontal or vertical layout to group lists");
            return;
        }
        let Some(id) = self.focus else { return };
        let mut board = self.board().clone();
        let Some(index) = board.list(id) else { return };
        if index == 0 {
            self.info("Select a list with a preceding list to stack it");
            return;
        }
        let list = &mut board.lists[index];
        list.stacked = !list.stacked;
        board.resize_layout = None;
        let text = if list.stacked {
            "Lists grouped"
        } else {
            "List ungrouped"
        };
        if self.commit(board, text) {
            self.reveal = true;
        }
    }

    fn open_visibility(&mut self) {
        self.message = None;
        self.overlay = Some(Overlay::ListVisibility(VisibilityPicker {
            row: self.focus.and_then(|id| self.board().list(id)).unwrap_or(0),
            shown: self.board().visible_lists().map(|list| list.id).collect(),
        }));
    }

    fn save_visibility(&mut self, mut board: Board) -> bool {
        if &board == self.board() {
            return true;
        }
        board.resize_layout = None;
        let count = board.visible_lists().count();
        let notice = format!("Showing {count} of {} lists", board.lists.len());
        if !self.commit(board, notice) {
            return false;
        }
        self.focus = self.focused_list();
        self.reveal = true;
        true
    }

    fn visibility_key(
        &mut self,
        picker: &mut VisibilityPicker,
        key: KeyEvent,
        page: usize,
    ) -> bool {
        let board = self.board();
        let list = board.lists.get(picker.row);
        match key.code {
            KeyCode::Char('V') => return false,
            KeyCode::Char('a') => picker.shown = board.lists.iter().map(|list| list.id).collect(),
            KeyCode::Char('o') => {
                if let Some(list) = list {
                    picker.shown = HashSet::from([list.id]);
                }
            }
            KeyCode::Char(' ') if key.kind == KeyEventKind::Press => {
                if let Some(list) = list {
                    if !picker.shown.remove(&list.id) {
                        picker.shown.insert(list.id);
                    }
                }
            }
            KeyCode::Enter => {
                let mut board = board.clone();
                for list in &mut board.lists {
                    list.hidden = !picker.shown.contains(&list.id);
                }
                return !self.save_visibility(board);
            }
            _ => step(
                &mut picker.row,
                key.code,
                page,
                board.lists.len().saturating_sub(1),
            ),
        }
        true
    }

    fn navigate(&mut self, view: &View, dx: i32, dy: i32, lists_only: bool) {
        let Some(id) = self.focus else { return };
        if dy != 0 && !lists_only {
            let count = self.visible(id).len();
            let state = self.lists.entry(id).or_default();
            if let Some(row) = state
                .row
                .checked_add_signed(dy as isize)
                .filter(|&row| row < count)
            {
                state.row = row;
                state.reveal = true;
                self.reveal = true;
                return;
            }
        }
        if let Some(id) = view.adjacent(id, dx, dy) {
            self.focus(id);
        }
    }

    fn jump(&mut self, view: &View, pane: Pane, end: bool) {
        if pane.collapsed {
            return;
        }
        let stack = view.stack(pane.id);
        self.focus(pane.id);
        let state = self.lists.entry(pane.id).or_default();
        state.row = if end {
            stack.items.len().saturating_sub(1)
        } else {
            0
        };
        // Fit clamps this to the end after the new selection changes the stack height.
        state.top = if end { i32::MAX } else { 0 };
        state.reveal = false;
    }

    fn scroll(&mut self, view: &View, pane: Pane, delta: i32) -> bool {
        if pane.collapsed {
            return false;
        }
        let stack = view.stack(pane.id);
        let state = self.lists.entry(pane.id).or_default();
        let top = (state.top + delta).clamp(0, stack.max_scroll(pane));
        if top == state.top {
            return false;
        }
        state.top = top;
        let range = stack.visible_rows(top, pane.body().h);
        let row = state
            .row
            .clamp(range.start, range.end.saturating_sub(1).max(range.start));
        state.reveal = self.focus == Some(pane.id) && state.row != row;
        state.row = row;
        true
    }

    fn archive_card(&mut self) {
        let Some((list, index)) = self.selected() else {
            return;
        };
        let mut board = self.board().clone();
        board.archive_card(list, index);
        self.commit(board, "Card archived · A opens archive");
    }

    fn restore_card(&mut self, row: usize) -> bool {
        let mut board = self.board().clone();
        if row >= board.archive.len() {
            return false;
        }
        let index = board.archive.len() - 1 - row;
        let mut entry = board.archive.remove(index);
        if self.workspace.settings.autoarchives(entry.card.status) {
            entry.card.status = Status::Todo;
        }
        let target = board
            .list(entry.list_id)
            .or_else(|| self.focus.and_then(|id| board.list(id)))
            .or_else(|| (!board.lists.is_empty()).then_some(0));
        let target = target.unwrap_or_else(|| {
            board.add_list("Restored".into());
            0
        });
        let list = &mut board.lists[target];
        let id = entry.card.id;
        let list_id = list.id;
        list.cards
            .insert(entry.index.min(list.cards.len()), entry.card);
        list.cards.sort_by_key(|card| !card.pinned);
        if self.commit(board, "Card restored") {
            self.select(list_id, id);
            return true;
        }
        false
    }

    fn rename_board(&mut self, id: Id) {
        if let Some(board) = self.workspace.boards.iter().find(|board| board.id == id) {
            self.overlay = Some(Overlay::Prompt(
                Prompt::RenameBoard(id),
                Input::new(board.title.clone()),
            ));
        }
    }

    fn delete(&mut self, target: Delete) -> bool {
        let mut board = self.board().clone();
        match target {
            Delete::Card(list, card) => {
                let Some((list, index)) = board.card(list, card) else {
                    return false;
                };
                board.lists[list].cards.remove(index);
                self.commit(board, "Card deleted · z to undo")
            }
            Delete::List(list) => {
                let Some(index) = board.list(list) else {
                    return false;
                };
                board.remove_list(index);
                let focus = board.lists[index..]
                    .iter()
                    .find(|list| !list.hidden)
                    .or_else(|| board.visible_lists().next_back())
                    .map(|list| list.id);
                if self.commit(board, "List deleted · z to undo") {
                    self.focus = focus;
                    self.reveal = true;
                    return true;
                }
                false
            }
            Delete::Board(id) => {
                let mut workspace = self.workspace.clone();
                let Some(index) = workspace.boards.iter().position(|board| board.id == id) else {
                    return false;
                };
                let removed = workspace.boards.remove(index);
                let was_recent = id == workspace.recent;
                if was_recent {
                    workspace.recent = if workspace.boards.is_empty() {
                        workspace.add_board(DEFAULT_BOARD_TITLE.into())
                    } else {
                        workspace.boards[index.min(workspace.boards.len() - 1)].id
                    };
                }
                if self.save(workspace) {
                    self.deleted_boards.push((index, removed));
                    if was_recent {
                        self.reset_view();
                    }
                    self.info("Board deleted · z to undo");
                    return true;
                }
                false
            }
        }
    }

    fn restore_deleted_board(&mut self) -> Option<usize> {
        let Some((index, board)) = self.deleted_boards.last() else {
            self.info("No deleted board to restore");
            return None;
        };
        let mut workspace = self.workspace.clone();
        let index = (*index).min(workspace.boards.len());
        let mut board = board.clone();
        let active: Vec<_> = Status::ALL
            .into_iter()
            .filter(|&status| workspace.settings.autoarchives(status))
            .collect();
        board.archive_statuses(&active);
        workspace.boards.insert(index, board);
        if !self.save(workspace) {
            return None;
        }
        self.deleted_boards.pop();
        self.info("Board restored");
        Some(index)
    }

    fn submit_prompt(&mut self, prompt: Prompt, input: &Input) -> bool {
        let text = input.text.trim();
        if text.is_empty() && prompt != Prompt::Search {
            self.error("Enter a name");
            return false;
        }
        match prompt {
            Prompt::Export(format) => match format.write(&self.workspace, text) {
                Ok(()) => {
                    self.info(format!("Exported to {text}"));
                    true
                }
                Err(error) => {
                    self.error(format!("Export failed · {error}"));
                    false
                }
            },
            Prompt::Search => {
                self.query = text.to_lowercase();
                self.message = None;
                true
            }
            Prompt::NewList => {
                let mut board = self.board().clone();
                let id = board.add_list(text.into());
                if self.commit(board, "List added") {
                    self.focus(id);
                    return true;
                }
                false
            }
            Prompt::RenameList(id) => {
                let mut board = self.board().clone();
                let Some(index) = board.list(id) else {
                    return false;
                };
                board.lists[index].title = text.into();
                self.commit(board, "List renamed")
            }
            Prompt::NewBoard => {
                let mut workspace = self.workspace.clone();
                workspace.recent = workspace.add_board(text.into());
                if self.save(workspace) {
                    self.reset_view();
                    self.info("Board created");
                    return true;
                }
                false
            }
            Prompt::RenameBoard(id) if id == self.workspace.recent => {
                let mut board = self.board().clone();
                board.title = text.into();
                self.commit(board, "Board renamed")
            }
            Prompt::RenameBoard(id) => {
                let mut workspace = self.workspace.clone();
                let Some(board) = workspace.boards.iter_mut().find(|board| board.id == id) else {
                    return false;
                };
                board.title = text.into();
                if self.save(workspace) {
                    self.info("Board renamed");
                    return true;
                }
                false
            }
        }
    }

    fn submit_edit(
        &mut self,
        list: Id,
        card: Id,
        fields: &[Input; 5],
        tags: &TagEdits,
        active: &mut usize,
    ) -> bool {
        let [title, notes, _, due, priority] = fields.each_ref().map(|field| field.text.trim());
        for (index, ok, message) in [
            (0, !title.is_empty(), "Enter a card title"),
            (
                3,
                due.is_empty() || valid_date(due),
                "Use a real date in YYYY-MM-DD format",
            ),
            (
                4,
                matches!(
                    priority.to_ascii_lowercase().as_str(),
                    "" | "low" | "medium" | "high"
                ),
                "Use low, medium or high",
            ),
        ] {
            if !ok {
                *active = index;
                self.error(message);
                return false;
            }
        }
        let mut board = self.board().clone();
        let Some((list, index)) = board.card(list, card) else {
            return false;
        };
        let card = &mut board.lists[list].cards[index];
        card.title = title.into();
        card.notes = notes.into();
        card.labels.clone_from(&tags.labels);
        card.due = due.into();
        card.priority = priority.to_ascii_lowercase();
        self.commit_tags(board, &tags.updates, "Card updated")
    }

    fn save_settings(&mut self, settings: Settings) -> bool {
        let mut workspace = self.workspace.clone();
        let enabled: Vec<_> = [Status::Done, Status::Cancelled]
            .into_iter()
            .filter(|&status| {
                settings.autoarchives(status) && !workspace.settings.autoarchives(status)
            })
            .collect();
        let mut archived = 0;
        for board in &mut workspace.boards {
            archived += board.archive_statuses(&enabled);
        }
        workspace.settings = settings;
        if !self.save(workspace) {
            return false;
        }
        if archived > 0 {
            self.info(format!("Settings saved · {archived} cards archived"));
        } else {
            self.info("Settings saved");
        }
        true
    }

    fn settings_key(&mut self, settings: &mut SettingsDialog, key: KeyEvent) -> bool {
        self.message = None;
        if let Some(picker) = &mut settings.picker {
            match key.code {
                KeyCode::Esc => {
                    let original = picker.original;
                    settings.set_color(original);
                    settings.picker = None;
                }
                KeyCode::Enter => {
                    if let Some(rgb) = picker.rgb() {
                        settings.set_color(Some(rgb));
                        settings.picker = None;
                    } else {
                        self.error("Use a six-digit hex color");
                    }
                }
                KeyCode::Up | KeyCode::BackTab => picker.row = (picker.row + 3) % 4,
                KeyCode::Down | KeyCode::Tab => picker.row = (picker.row + 1) % 4,
                _ if picker.row == 3 => {
                    picker.hex.key(key, false);
                    settings.preview_hex();
                }
                KeyCode::Left | KeyCode::Right => {
                    let row = picker.row;
                    let value = settings.color()[row];
                    let step = if key.modifiers.contains(KeyModifiers::SHIFT) {
                        16
                    } else {
                        4
                    };
                    let delta = if key.code == KeyCode::Left {
                        -step
                    } else {
                        step
                    };
                    settings.set_slider(row, value.saturating_add_signed(delta));
                }
                _ => {}
            }
            return true;
        }

        match key.code {
            KeyCode::Esc => return false,
            KeyCode::Char('s') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                return !self.save_settings(settings.value.clone());
            }
            KeyCode::Up | KeyCode::BackTab => settings.row = settings.row.saturating_sub(1),
            KeyCode::Down | KeyCode::Tab => {
                settings.row = (settings.row + 1).min(FIRST_STATUS_ROW + Status::ALL.len() - 1)
            }
            KeyCode::Enter | KeyCode::Char(' ') => settings.choose(),
            KeyCode::Left | KeyCode::Right if settings.row == THEME_ROW => {
                settings
                    .value
                    .cycle_theme(if key.code == KeyCode::Left { -1 } else { 1 });
            }
            KeyCode::Left | KeyCode::Right if settings.row == CONTRAST_ROW => {
                let delta = if key.code == KeyCode::Left { -5 } else { 5 };
                settings.value.contrast = settings
                    .value
                    .contrast
                    .saturating_add_signed(delta)
                    .min(100);
            }
            KeyCode::Char('r') => {
                let defaults = Settings::default();
                match settings.row {
                    THEME_ROW => {
                        settings.value.theme = defaults.theme;
                        settings.value.palette = defaults.palette;
                    }
                    LIST_BACKGROUND_ROW => settings.value.list_background = None,
                    CONTRAST_ROW => settings.value.contrast = defaults.contrast,
                    COMPLETED_ROW => settings.value.archive_done = defaults.archive_done,
                    CANCELLED_ROW => settings.value.archive_cancelled = defaults.archive_cancelled,
                    row => {
                        settings.value.palette[row - FIRST_STATUS_ROW] =
                            settings.value.theme.status_colors()[row - FIRST_STATUS_ROW]
                    }
                }
            }
            _ => {}
        }
        true
    }

    fn open_tags(&mut self) {
        let edits = match (&self.draft, &self.overlay) {
            (Some(draft), None) => draft.tags.clone(),
            (None, Some(Overlay::Edit { tags, .. })) => tags.clone(),
            _ => return,
        };
        let mut catalog = self.workspace.tag_catalog();
        catalog.extend(edits.updates.clone());
        self.overlay = Some(Overlay::Tags(TagPicker {
            search: Input::default(),
            row: 0,
            edits,
            catalog,
            color: None,
            back: self.overlay.take().map(Box::new),
        }));
        self.message = None;
    }

    fn tag_picker_key(&mut self, picker: &mut TagPicker, key: KeyEvent) -> bool {
        self.message = None;
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        if let Some(color) = &mut picker.color {
            match key.code {
                KeyCode::Esc => picker.color = None,
                KeyCode::Enter => {
                    if let Err(error) = picker.save_color() {
                        self.error(error);
                    }
                }
                KeyCode::Char('r') if control => color.input = Input::default(),
                _ => color.input.key(key, false),
            }
            return true;
        }
        match key.code {
            KeyCode::Esc => {
                self.overlay = picker.back.take().map(|back| *back);
                return false;
            }
            KeyCode::Char('s') if control => {
                if picker.edits.labels.len() > MAX_TAGS {
                    self.error("Remove tags until only three remain");
                    return true;
                }
                let mut back = picker.back.take().map(|back| *back);
                if let Some(Overlay::Edit { tags, .. }) = &mut back {
                    *tags = picker.edits.clone();
                } else if let Some(draft) = &mut self.draft {
                    draft.tags = picker.edits.clone();
                }
                self.overlay = back;
                return false;
            }
            KeyCode::Char('k') if control => picker.edit_color(),
            KeyCode::Enter => {
                if let Err(error) = picker.toggle() {
                    self.error(error);
                }
            }
            KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown => {
                let max = picker.choices().len().saturating_sub(1);
                step(&mut picker.row, key.code, 5, max);
            }
            KeyCode::Tab => {
                picker.row = (picker.row + 1).min(picker.choices().len().saturating_sub(1));
            }
            _ => {
                let old = picker.search.text.clone();
                picker.search.key(key, false);
                if picker.search.text != old {
                    picker.row = 0;
                }
            }
        }
        true
    }

    fn overlay_key(&mut self, key: KeyEvent, page: usize, view: &View) {
        let Some(mut overlay) = self.overlay.take() else {
            return;
        };
        if key.code == KeyCode::Esc && !matches!(overlay, Overlay::Settings(_) | Overlay::Tags(_)) {
            self.message = None;
            return;
        }
        let mut keep = true;
        match &mut overlay {
            Overlay::Settings(settings) => keep = self.settings_key(settings, key),
            Overlay::Tags(picker) => keep = self.tag_picker_key(picker, key),
            Overlay::ListVisibility(picker) => keep = self.visibility_key(picker, key, page),
            Overlay::Prompt(prompt, input) => {
                if key.code == KeyCode::Enter {
                    keep = !self.submit_prompt(*prompt, input);
                } else {
                    input.key(key, false);
                    self.message = None;
                }
            }
            Overlay::Edit {
                list,
                card,
                fields,
                active,
                tags,
            } => match key.code {
                KeyCode::Enter | KeyCode::Char('t')
                    if key.code == KeyCode::Enter && *active == 2
                        || key.code == KeyCode::Char('t')
                            && key.modifiers.contains(KeyModifiers::CONTROL) =>
                {
                    self.overlay = Some(overlay);
                    self.open_tags();
                    return;
                }
                KeyCode::Enter => keep = !self.submit_edit(*list, *card, fields, tags, active),
                KeyCode::Char('s') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    keep = !self.submit_edit(*list, *card, fields, tags, active);
                }
                KeyCode::Tab | KeyCode::Down => *active = (*active + 1) % fields.len(),
                KeyCode::BackTab | KeyCode::Up => {
                    *active = (*active + fields.len() - 1) % fields.len()
                }
                _ => {
                    if *active != 2 {
                        fields[*active].key(key, *active == 1);
                        self.message = None;
                    }
                }
            },
            Overlay::Boards(row) => match key.code {
                KeyCode::Enter => keep = !self.switch_board(*row),
                KeyCode::Char('n' | 'N') => {
                    self.overlay = Some(Overlay::Prompt(Prompt::NewBoard, Input::default()));
                    keep = false;
                }
                KeyCode::Char('r') => {
                    if let Some(board) = self.workspace.boards.get(*row) {
                        self.rename_board(board.id);
                        keep = false;
                    }
                }
                KeyCode::Char('x') | KeyCode::Delete if key.kind == KeyEventKind::Press => {
                    if let Some(board) = self.workspace.boards.get(*row) {
                        if self.delete(Delete::Board(board.id)) {
                            *row = (*row).min(self.workspace.boards.len() - 1);
                        }
                    }
                }
                KeyCode::Char('z') if key.kind == KeyEventKind::Press => {
                    if let Some(index) = self.restore_deleted_board() {
                        *row = index;
                    }
                }
                KeyCode::Char('q' | 'B') => keep = false,
                _ => step(
                    row,
                    key.code,
                    page,
                    self.workspace.boards.len().saturating_sub(1),
                ),
            },
            Overlay::Archive(row) => match key.code {
                KeyCode::Enter => keep = !self.restore_card(*row),
                KeyCode::Char('q' | 'A') => keep = false,
                _ => step(
                    row,
                    key.code,
                    page,
                    self.board().archive.len().saturating_sub(1),
                ),
            },
            Overlay::Commands(row) => step(row, key.code, page, COMMANDS.len() - 1),
            Overlay::ListActions { list, row } => {
                let actions = self.list_actions(*list);
                match key.code {
                    KeyCode::Char('M') => keep = false,
                    KeyCode::Enter | KeyCode::Char(' ') if key.kind == KeyEventKind::Press => {
                        if let Some(&(command, _)) = actions.get(*row) {
                            self.run_list_command(*list, command, view);
                        }
                        keep = false;
                    }
                    _ => step(row, key.code, page, actions.len().saturating_sub(1)),
                }
            }
            Overlay::Help(offset) => match key.code {
                KeyCode::Char('q' | '?') | KeyCode::Enter | KeyCode::F(1) => keep = false,
                _ => step(offset, key.code, page, usize::MAX),
            },
            Overlay::Details(_, offset) => match key.code {
                KeyCode::Char('e' | 'u') => {
                    self.edit_card();
                    keep = false;
                }
                KeyCode::Char('q') | KeyCode::Enter => keep = false,
                _ => step(offset, key.code, page, usize::MAX),
            },
        }
        if keep {
            self.overlay = Some(overlay);
        }
    }

    pub fn paste(&mut self, text: &str) {
        if let Some(Overlay::Tags(picker)) = &mut self.overlay {
            self.message = None;
            if let Some(color) = &mut picker.color {
                color.input.paste(text, false);
            } else {
                picker.search.paste(text, false);
                picker.row = 0;
            }
        } else if let Some(draft) = &mut self.draft {
            draft.input.paste(text, false);
        } else {
            match &mut self.overlay {
                Some(Overlay::Prompt(_, input)) => input.paste(text, false),
                Some(Overlay::Settings(settings)) => {
                    if let Some(picker) = &mut settings.picker {
                        picker.row = 3;
                        picker.hex.paste(text, false);
                        settings.preview_hex();
                    }
                }
                Some(Overlay::Edit { fields, active, .. }) if *active != 2 => {
                    fields[*active].paste(text, *active == 1)
                }
                _ => {}
            }
        }
    }

    pub fn key(&mut self, key: KeyEvent, view: &View) {
        self.last_click = None;
        let code = key.code;
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        if control && code == KeyCode::Char('c') {
            self.quit = true;
            return;
        }
        if matches!(self.overlay, Some(Overlay::Tags(_))) {
            self.overlay_key(key, 5, view);
            return;
        }
        if self.draft.is_some() {
            self.reveal = true;
            match code {
                KeyCode::Char('t') if control => self.open_tags(),
                KeyCode::Enter => self.submit_draft(),
                KeyCode::Esc => {
                    self.draft = None;
                    self.message = None;
                }
                _ => self.draft.as_mut().unwrap().input.key(key, false),
            }
            return;
        }
        if let Some(Overlay::Commands(row)) = &self.overlay {
            match key.code {
                KeyCode::Enter | KeyCode::Char(' ') => {
                    self.activate(Action::Command(*row), view);
                    return;
                }
                KeyCode::Char('m') => {
                    self.overlay = None;
                    return;
                }
                _ => {}
            }
        }
        if let Some(overlay) = &self.overlay {
            let page = match overlay {
                Overlay::Help(_) => help_height(view.terminal_height).saturating_sub(6),
                Overlay::ListVisibility(_) => {
                    visibility_height(view.terminal_height, self.board().lists.len()) - 5
                }
                _ => view.area.height.saturating_sub(2),
            };
            self.overlay_key(key, usize::from(page).max(1), view);
            return;
        }
        if self.gesture.take().is_some_and(|g| g.active) && code == KeyCode::Esc {
            self.message = None;
            return;
        }
        let direction = match code {
            KeyCode::Left | KeyCode::Char('h') => Some((-1, 0)),
            KeyCode::Right | KeyCode::Char('l') => Some((1, 0)),
            KeyCode::Up | KeyCode::Char('k') => Some((0, -1)),
            KeyCode::Down | KeyCode::Char('j') => Some((0, 1)),
            _ => None,
        };
        if let Some((dx, dy)) = direction {
            if control {
                self.pan = view.clamp((self.pan.0 + dx * 6, self.pan.1 + dy * 3));
            } else if shift && (alt || dx != 0) {
                let target = self.focus.and_then(|id| view.adjacent(id, dx, dy));
                self.send_card(target);
            } else if shift {
                self.reorder_card(dy as isize);
            } else {
                self.navigate(view, dx, dy, alt);
            }
            return;
        }
        if control || alt {
            return;
        }
        let list_command = match code {
            KeyCode::Char('E') => Some(ListCommand::Rename),
            KeyCode::Char('P') if key.kind == KeyEventKind::Press => Some(ListCommand::Pin),
            KeyCode::Char('X') if key.kind == KeyEventKind::Press => Some(ListCommand::Delete),
            KeyCode::Char('c') => Some(ListCommand::Collapse),
            KeyCode::Char('0') => Some(ListCommand::ResetWidth),
            KeyCode::Char('{') => Some(ListCommand::MoveEarlier),
            KeyCode::Char('}') => Some(ListCommand::MoveLater),
            _ => None,
        };
        if let Some(command) = list_command {
            if let Some(id) = self.focus {
                self.run_list_command(id, command, view);
            }
            return;
        }
        match code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::F(1) | KeyCode::Char('?') => self.overlay = Some(Overlay::Help(0)),
            KeyCode::Char('B') => self.overlay = Some(Overlay::Boards(self.workspace.current())),
            KeyCode::Char('b') => self.rename_board(self.workspace.recent),
            KeyCode::Char('n') => self.start_draft(self.focus),
            KeyCode::Char('N') => {
                self.overlay = Some(Overlay::Prompt(Prompt::NewList, Input::default()))
            }
            KeyCode::Char('e' | 'u') => self.edit_card(),
            KeyCode::Char('r') => {
                if let Some((list, item)) = self.selected() {
                    let list = &self.board().lists[list];
                    self.start_rename(list.id, list.cards[item].id);
                }
            }
            KeyCode::Enter => self.open_card(),
            KeyCode::Char('p') if key.kind == KeyEventKind::Press => self.toggle_card_pin(),
            KeyCode::Char('x') | KeyCode::Delete if key.kind == KeyEventKind::Press => {
                if let Some((list, card)) = self.selected() {
                    let list = &self.board().lists[list];
                    self.delete(Delete::Card(list.id, list.cards[card].id));
                }
            }
            KeyCode::Char('a') => self.archive_card(),
            KeyCode::Char('A') => self.overlay = Some(Overlay::Archive(0)),
            KeyCode::Char(',') => {
                self.message = None;
                self.overlay = Some(Overlay::Settings(SettingsDialog {
                    value: self.workspace.settings.clone(),
                    row: 0,
                    picker: None,
                }));
            }
            KeyCode::Char('m') => self.overlay = Some(Overlay::Commands(0)),
            KeyCode::Char('M') => {
                if let Some(id) = self.focus {
                    self.open_list_actions(id);
                }
            }
            KeyCode::Char('V') => self.open_visibility(),
            KeyCode::Char('v') => self.toggle_axis(),
            KeyCode::Char('Y' | 'W') => {
                let format = if code == KeyCode::Char('Y') {
                    Format::Markdown
                } else {
                    Format::Json
                };
                self.message = None;
                self.overlay = Some(Overlay::Prompt(
                    Prompt::Export(format),
                    Input::new(format.filename().into()),
                ));
            }
            KeyCode::Char('F' | 'C') => {
                let mut board = self.board().clone();
                board.sizing = if code == KeyCode::Char('F') {
                    Sizing::Screen
                } else {
                    Sizing::Content
                };
                board.resize_layout = board.resize_layout.take().and_then(|mut layout| {
                    layout.widths.clear();
                    (!layout.heights.is_empty()).then_some(layout)
                });
                let mode = if board.sizing == Sizing::Screen {
                    for list in &mut board.lists {
                        list.fixed_width = None;
                    }
                    "screen"
                } else {
                    "content"
                };
                if self.commit(board, format!("Automatic list width · fit {mode}")) {
                    self.reveal = true;
                }
            }
            KeyCode::Char('s') => self.toggle_stack(),
            KeyCode::Char('+' | '=') => self.adjust_width(view, 4),
            KeyCode::Char('-' | '_') => self.adjust_width(view, -4),
            KeyCode::Char('i') => self.legend = !self.legend,
            KeyCode::Char('1') => self.set_status(Status::Todo),
            KeyCode::Char('2') => self.set_status(Status::Doing),
            KeyCode::Char('3') => self.set_status(Status::Done),
            KeyCode::Char('4') => self.set_status(Status::Halted),
            KeyCode::Char('5') => self.set_status(Status::Cancelled),
            KeyCode::Char('H') => self.send_card(self.ordered(-1, false)),
            KeyCode::Char('L') => self.send_card(self.ordered(1, false)),
            KeyCode::Char('K') => self.reorder_card(-1),
            KeyCode::Char('J') => self.reorder_card(1),
            KeyCode::Tab | KeyCode::BackTab => {
                let delta = if code == KeyCode::Tab && !shift {
                    1
                } else {
                    -1
                };
                if let Some(id) = self.ordered(delta, true) {
                    self.focus(id);
                }
            }
            KeyCode::Home | KeyCode::Char('g') | KeyCode::End | KeyCode::Char('G') => {
                if let Some(pane) = self.focus.and_then(|id| view.pane(id)) {
                    self.jump(
                        view,
                        pane,
                        matches!(code, KeyCode::End | KeyCode::Char('G')),
                    );
                }
            }
            KeyCode::PageUp | KeyCode::PageDown => {
                if let Some(pane) = self.focus.and_then(|id| view.pane(id)) {
                    let delta = if code == KeyCode::PageUp { -1 } else { 1 };
                    self.scroll(view, pane, delta * pane.body().h);
                    self.reveal = true;
                }
            }
            KeyCode::Char('/') => {
                self.overlay = Some(Overlay::Prompt(
                    Prompt::Search,
                    Input::new(self.query.clone()),
                ))
            }
            KeyCode::Char('f') => {
                self.filter = match self.filter {
                    None => Some(Status::Todo),
                    Some(Status::Todo) => Some(Status::Doing),
                    Some(Status::Doing) => Some(Status::Done),
                    Some(Status::Done) => Some(Status::Halted),
                    Some(Status::Halted) => Some(Status::Cancelled),
                    Some(Status::Cancelled) => None,
                };
                self.message = None;
            }
            KeyCode::Esc => {
                self.legend = false;
                self.query.clear();
                self.filter = None;
                self.message = None;
            }
            KeyCode::Char('z') => self.undo(false),
            KeyCode::Char('Z') => self.undo(true),
            _ => {}
        }
    }

    fn activate(&mut self, action: Action, view: &View) {
        let key = match action {
            Action::Create => 'n',
            Action::Update => 'u',
            Action::Delete => 'x',
            Action::NewList => 'N',
            Action::TopMenu => 'm',
            Action::OpenListActions(list) => {
                self.open_list_actions(list);
                return;
            }
            Action::RunListCommand(command) => {
                if let Some(Overlay::ListActions { list, .. }) = self.overlay {
                    self.overlay = None;
                    self.run_list_command(list, command, view);
                }
                return;
            }
            Action::ListVisibility => 'V',
            Action::ShowAllLists => 'a',
            Action::ShowOnlyList => 'o',
            Action::ApplyVisibility | Action::VisibilityChoice(_) => {
                let code = if let Action::VisibilityChoice(row) = action {
                    if let Some(Overlay::ListVisibility(picker)) = &mut self.overlay {
                        picker.row = row;
                    }
                    KeyCode::Char(' ')
                } else {
                    KeyCode::Enter
                };
                self.key(KeyEvent::new(code, KeyModifiers::NONE), view);
                return;
            }
            Action::Command(row) => {
                if let Some((_, key)) = COMMANDS.get(row) {
                    self.overlay = None;
                    self.key(KeyEvent::new(KeyCode::Char(*key), KeyModifiers::NONE), view);
                }
                return;
            }
            Action::SaveSettings | Action::SaveEdit => {
                self.key(
                    KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL),
                    view,
                );
                return;
            }
            Action::OpenTags => {
                self.open_tags();
                return;
            }
            Action::TagChoice(row) => {
                if let Some(Overlay::Tags(picker)) = &mut self.overlay {
                    picker.row = row;
                    self.message = None;
                    if let Err(error) = picker.toggle() {
                        self.error(error);
                    }
                }
                return;
            }
            Action::ApplyTags | Action::ColorTag => {
                let key = if matches!(action, Action::ApplyTags) {
                    's'
                } else {
                    'k'
                };
                self.key(
                    KeyEvent::new(KeyCode::Char(key), KeyModifiers::CONTROL),
                    view,
                );
                return;
            }
            Action::TagSwatch(rgb) => {
                if let Some(Overlay::Tags(picker)) = &mut self.overlay {
                    if let Some(color) = &mut picker.color {
                        color.input = rgb_input(rgb);
                    }
                }
                return;
            }
            Action::EditField(index) => {
                if let Some(Overlay::Edit { active, .. }) = &mut self.overlay {
                    *active = index;
                    self.message = None;
                }
                return;
            }
            Action::SettingRow(row) => {
                if let Some(Overlay::Settings(settings)) = &mut self.overlay {
                    if let Some(picker) = &mut settings.picker {
                        picker.row = row;
                    } else {
                        settings.row = row;
                        settings.choose();
                    }
                    self.message = None;
                }
                return;
            }
            Action::Slider(row, value) => {
                if let Some(Overlay::Settings(settings)) = &mut self.overlay {
                    settings.set_slider(row, value);
                    self.message = None;
                }
                return;
            }
            Action::Help => '?',
            Action::Save => {
                self.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), view);
                return;
            }
            Action::Close => {
                self.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), view);
                return;
            }
            Action::NewBoard => 'n',
            Action::Pan(delta) => {
                self.pan = view.clamp((self.pan.0 + delta, self.pan.1));
                return;
            }
            Action::PanTrack => {
                if let (Some(track), Some(position)) = (view.horizontal_scroll(), self.mouse) {
                    let x = i32::from(position.x) - i32::from(track.track.x);
                    let thumb = track.thumb_start(self.pan.0);
                    let grab = if (thumb..thumb + i32::from(track.thumb)).contains(&x) {
                        x - thumb
                    } else {
                        let center = i32::from(track.thumb / 2);
                        self.pan.0 = track.offset(x - center);
                        center
                    };
                    self.gesture = Some(Gesture {
                        drag: Drag::Pan { grab },
                        start: position,
                        position,
                        active: false,
                    });
                }
                return;
            }
            Action::Menu(index) | Action::RenameBoard(index) | Action::DeleteBoard(index) => {
                match &mut self.overlay {
                    Some(Overlay::Boards(row)) => {
                        *row = index;
                        let code = match action {
                            Action::RenameBoard(_) => KeyCode::Char('r'),
                            Action::DeleteBoard(_) => KeyCode::Delete,
                            _ => KeyCode::Enter,
                        };
                        self.key(KeyEvent::new(code, KeyModifiers::NONE), view);
                    }
                    Some(Overlay::Archive(row)) if matches!(action, Action::Menu(_)) => {
                        *row = index
                    }
                    _ => {}
                }
                return;
            }
        };
        self.key(KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE), view);
    }

    pub fn drop_slot(&self, view: &View, pane: Pane, y: i32) -> (usize, i32) {
        if pane.collapsed {
            let index = self.board().list(pane.id).unwrap();
            return (self.board().lists[index].cards.len(), pane.area.y + 1);
        }
        let body = pane.body();
        let top = self.lists[&pane.id].top;
        if y < body.y - 1 {
            return (0, body.y - 1);
        }
        let stack = view.stack(pane.id);
        let offset = top + y.clamp(body.y - 1, body.bottom()) - body.y;
        let row = stack
            .items
            .partition_point(|card| card.start + card.height / 2 <= offset);
        let next = stack.items.get(row);
        let list = self.board().list(pane.id).unwrap();
        let slot = next
            .and_then(|item| item.index)
            .unwrap_or(self.board().lists[list].cards.len());
        let start = next.map_or(stack.height + 1, |item| item.start);
        let marker = (body.y + start - top - 1).clamp(body.y - 1, body.bottom());
        (slot, marker)
    }

    fn complete_click(&mut self, list: Id, card: Id, position: Position) {
        let time = Instant::now();
        let second = self
            .last_click
            .take()
            .is_some_and(|last| last.card == card && last.matches_position(list, position));
        if second {
            self.start_rename(list, card);
        } else {
            self.last_click = Some(CardClick {
                list,
                card,
                position,
                time,
            });
        }
    }

    pub fn mouse(&mut self, event: MouseEvent, view: &View, hits: &Hits, screen: Rect) {
        let position = Position::new(event.column, event.row);
        self.mouse = Some(position);
        if screen.width < MIN_TERMINAL.0 || screen.height < MIN_TERMINAL.1 {
            return;
        }
        let point = view.point(self.pan, event.column, event.row);
        let pane = point.and_then(|(x, y)| view.at(x, y));
        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if let Some((_, action)) = hits.iter().rev().find(|(r, _)| r.contains(position)) {
                    self.last_click = None;
                    if let Action::Slider(row, _) = action {
                        self.gesture = Some(Gesture {
                            drag: Drag::Slider(*row),
                            start: position,
                            position,
                            active: false,
                        });
                    }
                    if self.draft.is_none()
                        || matches!(self.overlay, Some(Overlay::Tags(_)))
                        || matches!(action, Action::Save | Action::Close | Action::OpenTags)
                    {
                        self.activate(*action, view);
                    }
                    return;
                }
                if matches!(self.overlay, Some(Overlay::ListActions { .. })) {
                    self.overlay = None;
                    return;
                }
                if self.overlay.is_some() || self.draft.is_some() {
                    return;
                }
                let (Some((x, y)), Some(pane)) = (point, pane) else {
                    self.last_click = None;
                    return;
                };
                if self.focus != Some(pane.id) {
                    self.focus = Some(pane.id);
                    self.lists.entry(pane.id).or_default().reveal = true;
                }
                self.message = None;
                if pane.resize_height().contains(x, y) && view.can_drag_height(pane) {
                    let height = pane.area.h as u16;
                    self.last_click = None;
                    self.gesture = Some(Gesture {
                        drag: Drag::Height {
                            list: pane.id,
                            original: height,
                            preview: height,
                            start_pan: self.pan.1,
                        },
                        start: position,
                        position,
                        active: false,
                    });
                    return;
                }
                if pane.collapse_button().contains(x, y) {
                    self.last_click = None;
                    self.toggle_collapse(pane.id);
                    return;
                }
                if pane.collapsed {
                    self.last_click = None;
                    return;
                }
                let stack = view.stack(pane.id);
                let body = pane.body();
                if x == body.x - 1 && (body.y..=body.bottom()).contains(&y) {
                    let state = self.lists.entry(pane.id).or_default();
                    if let Some(row) = stack.row_at(state.top + y - body.y) {
                        state.reveal |= state.row != row;
                        state.row = row;
                    }
                    self.last_click = None;
                    return;
                }
                if pane.add().contains(x, y) {
                    self.last_click = None;
                    self.start_draft(Some(pane.id));
                    return;
                }
                if pane.scrollbar().contains(x, y) && stack.max_scroll(pane) > 0 {
                    self.last_click = None;
                    if pane.scroll_button(false).contains(x, y) {
                        self.jump(view, pane, false);
                    } else if pane.scroll_button(true).contains(x, y) {
                        self.jump(view, pane, true);
                    } else {
                        let bar = pane.scrollbar();
                        let offset = y - bar.y - 2;
                        let travel = (bar.h - 5).max(1);
                        let top = i64::from(offset) * i64::from(stack.max_scroll(pane))
                            / i64::from(travel);
                        self.scroll(view, pane, top as i32 - self.lists[&pane.id].top);
                    }
                    return;
                }
                let drag = if pane.resize().contains(x, y) {
                    let width = pane.area.w as u16;
                    view.can_drag_width(pane).then_some(Drag::Width {
                        list: pane.id,
                        original: width,
                        preview: width,
                        start_pan: self.pan.0,
                    })
                } else if y == pane.area.y + 1 {
                    Some(Drag::List(pane.id))
                } else if pane.body().contains(x, y) {
                    let list = &self.board().lists[self.board().list(pane.id).unwrap()];
                    let state = &self.lists[&pane.id];
                    let row = self
                        .last_click
                        .as_ref()
                        .filter(|click| click.matches_position(pane.id, position))
                        .and_then(|click| {
                            let index = stack.items.get(state.row)?.index?;
                            (list.cards[index].id == click.card).then_some(state.row)
                        })
                        .or_else(|| stack.row_at(state.top + y - pane.body().y));
                    let hit =
                        row.and_then(|row| Some((row, list.cards[stack.items[row].index?].id)));
                    hit.map(|(row, card)| {
                        let state = self.lists.entry(pane.id).or_default();
                        state.reveal |= state.row != row;
                        state.row = row;
                        Drag::Card(pane.id, card)
                    })
                } else {
                    None
                };
                if !matches!(drag, Some(Drag::Card(_, _))) {
                    self.last_click = None;
                }
                self.gesture = drag.map(|drag| Gesture {
                    drag,
                    start: position,
                    position,
                    active: false,
                });
            }
            MouseEventKind::Down(MouseButton::Right)
                if self.draft.is_none()
                    && matches!(self.overlay, None | Some(Overlay::ListActions { .. })) =>
            {
                if let (Some(pane), Some((_, y))) = (pane, point) {
                    if pane.collapsed || y == pane.area.y + 1 {
                        self.last_click = None;
                        self.open_list_actions(pane.id);
                    }
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                if let Some(Drag::Slider(row)) = self.gesture.map(|gesture| gesture.drag) {
                    let closest = hits
                        .iter()
                        .filter_map(|(rect, action)| match action {
                            Action::Slider(channel, value) if *channel == row => {
                                Some((rect.x.abs_diff(position.x), *value))
                            }
                            _ => None,
                        })
                        .min_by_key(|&(distance, _)| distance);
                    if let Some((_, value)) = closest {
                        self.activate(Action::Slider(row, value), view);
                    }
                    return;
                }
                if let Some(gesture) = &mut self.gesture {
                    gesture.position = position;
                    gesture.active |= if matches!(gesture.drag, Drag::Card(_, _)) {
                        !positions_close(gesture.start, position)
                    } else if matches!(gesture.drag, Drag::Width { .. }) {
                        gesture.start.x != position.x
                    } else if matches!(gesture.drag, Drag::Height { .. }) {
                        gesture.start.y != position.y
                    } else {
                        gesture.start != position
                    };
                    match &mut gesture.drag {
                        Drag::Width {
                            original,
                            preview,
                            start_pan,
                            ..
                        } => {
                            *preview = resize_width(
                                *original,
                                position.x,
                                gesture.start.x,
                                self.pan.0 - *start_pan,
                            );
                        }
                        Drag::Height {
                            original,
                            preview,
                            start_pan,
                            ..
                        } => {
                            *preview = resize_height(
                                *original,
                                position.y,
                                gesture.start.y,
                                self.pan.1 - *start_pan,
                            );
                        }
                        Drag::Pan { grab } => {
                            if let Some(track) = view.horizontal_scroll() {
                                self.pan.0 = track.offset(
                                    i32::from(position.x) - i32::from(track.track.x) - *grab,
                                );
                            }
                        }
                        _ => {}
                    }
                }
            }
            MouseEventKind::Up(MouseButton::Left) => {
                if let Some(gesture) = self.gesture.take() {
                    if gesture.active {
                        self.last_click = None;
                    }
                    match gesture.drag {
                        Drag::Width {
                            list,
                            original,
                            start_pan,
                            ..
                        } => {
                            let width = resize_width(
                                original,
                                position.x,
                                gesture.start.x,
                                self.pan.0 - start_pan,
                            );
                            if width != original {
                                let base = View::new(screen, self.board(), None);
                                self.change_width(&base, list, Some(width));
                            }
                        }
                        Drag::Height {
                            list,
                            original,
                            start_pan,
                            ..
                        } => {
                            let height = resize_height(
                                original,
                                position.y,
                                gesture.start.y,
                                self.pan.1 - start_pan,
                            );
                            if height != original {
                                let base = View::new(screen, self.board(), None);
                                self.change_height(&base, list, height);
                            }
                        }
                        Drag::List(id) if gesture.active => {
                            if let Some(pane) = pane {
                                self.move_list(id, pane.id);
                            }
                        }
                        Drag::Card(list, card) if gesture.active => {
                            if let (Some(pane), Some((_, y))) = (pane, point) {
                                let (slot, _) = self.drop_slot(view, pane, y);
                                self.move_card(list, card, pane.id, slot);
                            }
                        }
                        Drag::Card(list, card) if positions_close(gesture.start, position) => {
                            self.complete_click(list, card, position);
                        }
                        _ => {}
                    }
                }
            }
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                if self.draft.is_some() {
                    return;
                }
                self.last_click = None;
                let delta = if event.kind == MouseEventKind::ScrollUp {
                    -1
                } else {
                    1
                };
                if self.overlay.is_some() {
                    let code = if delta < 0 {
                        KeyCode::Up
                    } else {
                        KeyCode::Down
                    };
                    if matches!(
                        self.overlay,
                        Some(
                            Overlay::Boards(_)
                                | Overlay::ListVisibility(_)
                                | Overlay::ListActions { .. }
                                | Overlay::Help(_)
                                | Overlay::Details(_, _)
                                | Overlay::Archive(_)
                        )
                    ) {
                        self.overlay_key(KeyEvent::new(code, KeyModifiers::NONE), 1, view);
                    }
                } else if event.modifiers.contains(KeyModifiers::SHIFT) {
                    self.pan = view.clamp((self.pan.0 + delta * 7, self.pan.1));
                } else if event.modifiers.contains(KeyModifiers::ALT) || pane.is_none() {
                    self.pan = view.clamp((self.pan.0, self.pan.1 + delta * 3));
                } else if let Some(pane) = pane {
                    self.scroll(view, pane, delta * 3);
                }
            }
            MouseEventKind::ScrollLeft | MouseEventKind::ScrollRight
                if self.overlay.is_none() && self.draft.is_none() =>
            {
                self.last_click = None;
                let delta = if event.kind == MouseEventKind::ScrollLeft {
                    -7
                } else {
                    7
                };
                self.pan = view.clamp((self.pan.0 + delta, self.pan.1));
            }
            _ => {}
        }
    }

    pub fn finish_archive(&mut self, force: bool) -> bool {
        if self.pending_archive.as_ref().is_some_and(|transition| {
            force || transition.started.elapsed() >= Duration::from_millis(400)
        }) {
            let board = self.pending_archive.take().unwrap().saved;
            if let Some(index) = self
                .workspace
                .boards
                .iter()
                .position(|item| item.id == board.id)
            {
                self.workspace.boards[index] = board;
            }
            return true;
        }
        false
    }

    pub fn tick(&mut self, view: &View) -> bool {
        let Some(gesture) = self.gesture.filter(|g| g.active) else {
            return false;
        };
        if let Drag::Width { list, preview, .. } = gesture.drag {
            let at_edge = gesture.position.x == view.area.right().saturating_sub(1);
            let rail_near_edge = view.pane(list).is_some_and(|pane| {
                pane.area.right() - self.pan.0 >= i32::from(view.area.width) - 2
            });
            if at_edge && rail_near_edge && preview < u16::MAX {
                if let Some(Gesture {
                    drag: Drag::Width { preview, .. },
                    ..
                }) = &mut self.gesture
                {
                    let step = (u16::MAX - *preview).min(2);
                    *preview += step;
                    self.pan.0 += i32::from(step);
                    return true;
                }
            }
            return false;
        }
        if let Drag::Height {
            original,
            start_pan,
            ..
        } = gesture.drag
        {
            let y = gesture.position.y;
            let dy = if y <= view.area.top() {
                -2
            } else if y >= view.area.bottom().saturating_sub(1) {
                2
            } else {
                0
            };
            let pan = view.clamp((self.pan.0, self.pan.1 + dy));
            if pan != self.pan {
                self.pan = pan;
                if let Some(Gesture {
                    drag: Drag::Height { preview, .. },
                    ..
                }) = &mut self.gesture
                {
                    *preview = resize_height(original, y, gesture.start.y, pan.1 - start_pan);
                }
                return true;
            }
            return false;
        }
        if matches!(gesture.drag, Drag::Pan { .. } | Drag::Slider(_)) {
            return false;
        }
        let Position { x, y } = gesture.position;
        if y < view.area.top() || y >= view.area.bottom() {
            return false;
        }
        let dx = if x <= view.area.left() {
            -4
        } else if x >= view.area.right().saturating_sub(1) {
            4
        } else {
            0
        };
        let horizontal = view.clamp((self.pan.0 + dx, self.pan.1));
        if horizontal != self.pan {
            self.pan = horizontal;
            return true;
        }
        if let Some((x, y)) = view.point(self.pan, x, y) {
            if let Some(pane) = view.at(x, y) {
                if matches!(gesture.drag, Drag::Card(_, _)) {
                    let delta = if y < pane.body().y {
                        -1
                    } else if y >= pane.area.bottom() - 2 {
                        1
                    } else {
                        0
                    };
                    if self.scroll(view, pane, delta) {
                        return true;
                    }
                }
            }
        }
        let dy = if y == view.area.top() {
            -2
        } else if y == view.area.bottom() - 1 {
            2
        } else {
            0
        };
        let vertical = view.clamp((self.pan.0, self.pan.1 + dy));
        if vertical != self.pan {
            self.pan = vertical;
            return true;
        }
        false
    }
}

fn resize_width(original: u16, x: u16, start: u16, pan: i32) -> u16 {
    (i32::from(original) + i32::from(x) - i32::from(start) + pan)
        .clamp(i32::from(MIN_WIDTH), i32::from(u16::MAX)) as u16
}

fn resize_height(original: u16, y: u16, start: u16, pan: i32) -> u16 {
    (i32::from(original) + i32::from(y) - i32::from(start) + pan)
        .clamp(MIN_LIST_HEIGHT, i32::from(u16::MAX)) as u16
}

fn positions_close(a: Position, b: Position) -> bool {
    a.x.abs_diff(b.x) <= 1 && a.y.abs_diff(b.y) <= 1
}

fn step(value: &mut usize, key: KeyCode, page: usize, max: usize) {
    *value = match key {
        KeyCode::Up | KeyCode::Char('k') => value.saturating_sub(1),
        KeyCode::Down | KeyCode::Char('j') => value.saturating_add(1),
        KeyCode::PageUp => value.saturating_sub(page),
        KeyCode::PageDown => value.saturating_add(page),
        KeyCode::Home | KeyCode::Char('g') => 0,
        KeyCode::End | KeyCode::Char('G') => max,
        _ => *value,
    }
    .min(max);
}

fn valid_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |start, end| {
        bytes[start..end].iter().try_fold(0_u32, |number, byte| {
            byte.is_ascii_digit()
                .then(|| number * 10 + u32::from(byte - b'0'))
        })
    };
    let (Some(year), Some(month), Some(day)) = (digits(0, 4), digits(5, 7), digits(8, 10)) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return false,
    };
    (1..=days).contains(&day)
}
