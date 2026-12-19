use crate::model::{Axis, Board, Card, Id, List, ResizeLayout, Sizing, MAX_TAGS, MIN_WIDTH};
use ratatui::layout::Rect;
use std::{collections::HashMap, ops::Range};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

pub const MIN_TERMINAL: (u16, u16) = (34, 18);
pub const CARD_BORDER: i32 = 1;
pub const CARD_INSET_X: i32 = CARD_BORDER + 1;
pub const MIN_LIST_HEIGHT: i32 = 9;
const AUTO_MIN_WIDTH: i32 = 26;
pub const TAG_PADDING: &str = " ";
const BOOKMARK_WIDTH: i32 = 5;

#[derive(Clone, Copy, Debug, Default)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Area {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(self) -> i32 {
        self.x + self.w - 1
    }

    pub fn bottom(self) -> i32 {
        self.y + self.h - 1
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        (self.x..=self.right()).contains(&x) && (self.y..=self.bottom()).contains(&y)
    }

    pub fn intersection(self, other: Self) -> Self {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let w = (self.right().min(other.right()) - x + 1).max(0);
        let h = (self.bottom().min(other.bottom()) - y + 1).max(0);
        Self::new(x, y, w, h)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Pane {
    pub id: Id,
    pub area: Area,
    pub collapsed: bool,
    height_divider: bool,
}

impl Pane {
    pub fn collapse_button(self) -> Area {
        if self.collapsed {
            Area::new(
                self.area.x + 1,
                self.area.y + 1,
                self.area.w - 2,
                self.area.h - 2 - i32::from(self.height_divider),
            )
        } else {
            Area::new(self.area.right() - 2, self.area.y + 1, 1, 1)
        }
    }

    pub fn body(self) -> Area {
        Area::new(
            self.area.x + 2,
            self.area.y + 3,
            self.area.w - 8,
            self.area.h - 4 - i32::from(self.height_divider),
        )
    }

    pub fn card(self, top: i32, height: i32) -> Area {
        let body = self.body();
        Area::new(body.x, body.y + top, body.w, height)
    }

    pub fn add(self) -> Area {
        Area::new(self.actions_button().x - 4, self.area.y + 1, 3, 1)
    }

    pub fn actions_button(self) -> Area {
        if self.collapsed {
            Area::new(self.area.right() - 1, self.area.y + 1, 1, 1)
        } else {
            Area::new(self.area.right() - 5, self.area.y + 1, 3, 1)
        }
    }

    pub fn resize(self) -> Area {
        Area::new(self.area.right() - 1, self.area.y, 2, self.area.h)
    }

    pub fn resize_height(self) -> Area {
        Area::new(self.area.x + 1, self.area.bottom() - 1, self.area.w - 3, 2)
    }

    pub fn scrollbar(self) -> Area {
        let body = self.body();
        Area::new(self.area.right() - 4, body.y, 3, body.h)
    }

    pub fn scroll_button(self, end: bool) -> Area {
        let bar = self.scrollbar();
        Area::new(bar.x, if end { bar.bottom() - 1 } else { bar.y }, bar.w, 2)
    }
}

#[derive(Clone)]
pub struct TagChip {
    pub name: String,
    pub text: String,
}

impl TagChip {
    pub fn width(&self) -> usize {
        self.text.width() + TAG_PADDING.len() * 2
    }
}

fn tag_chips(labels: &[String]) -> impl Iterator<Item = TagChip> + '_ {
    labels.iter().filter_map(|name| {
        let text = single(name).trim().to_owned();
        (!text.is_empty()).then(|| TagChip {
            name: name.clone(),
            text,
        })
    })
}

pub fn tag_rows(labels: &[String], width: usize) -> Vec<Vec<TagChip>> {
    pack_tags(tag_chips(labels), width, false)
}

fn pack_tags(
    chips: impl IntoIterator<Item = TagChip>,
    width: usize,
    expanded: bool,
) -> Vec<Vec<TagChip>> {
    let mut rows: Vec<Vec<TagChip>> = Vec::new();
    let mut used = 0;
    let text_width = width.saturating_sub(TAG_PADDING.len() * 2);
    if text_width == 0 {
        return rows;
    }
    for mut chip in chips {
        if expanded && chip.text.width() > text_width {
            for text in wrap_lines(&chip.text, text_width) {
                rows.push(vec![TagChip {
                    name: chip.name.clone(),
                    text,
                }]);
            }
            used = width;
            continue;
        }
        chip.text = shorten(&chip.text, text_width);
        if chip.text.is_empty() {
            continue;
        }
        let needed = chip.width();
        if used == 0 || used + 1 + needed > width {
            rows.push(Vec::new());
            used = 0;
        }
        used += usize::from(used > 0) + needed;
        rows.last_mut().unwrap().push(chip);
    }
    rows
}

fn tag_width(tags: &[TagChip]) -> usize {
    tags.iter().map(TagChip::width).sum::<usize>() + tags.len().saturating_sub(1)
}

pub struct CardLines {
    pub title: Vec<String>,
    pub title_indent: usize,
    pub body: Vec<String>,
    pub tags: Vec<Vec<TagChip>>,
    pub inline_tags: Vec<TagChip>,
    pub expandable: bool,
    pub expanded: bool,
}

impl CardLines {
    pub fn new(card: &Card, width: usize, selected: bool, editing: bool) -> Self {
        let label = single(&card.title);
        let all_tags: Vec<_> = tag_chips(&card.labels).collect();
        let title_indent = if card.pinned { 2 } else { 0 };
        let title_width = width.saturating_sub(title_indent);
        let label_width = label.width();
        let expandable = label_width > title_width
            || all_tags.iter().any(|tag| tag.width() > width)
            || !card.notes.trim().is_empty()
            || !card.priority.is_empty()
            || !card.due.is_empty();
        let expanded = selected && expandable;
        let inline_width = tag_width(&all_tags) + usize::from(!all_tags.is_empty());
        let (tags, inline_tags) = if editing || label_width + inline_width > title_width {
            (pack_tags(all_tags, width, expanded), Vec::new())
        } else {
            (Vec::new(), all_tags)
        };
        let title = if editing {
            vec![String::new()]
        } else if expanded {
            wrap_lines(&label, title_width)
        } else {
            vec![shorten(&label, title_width)]
        };
        let mut body = Vec::new();
        if expanded {
            let mut metadata = Vec::new();
            if !card.priority.is_empty() {
                metadata.push(format!("↑ {}", card.priority));
            }
            if !card.due.is_empty() {
                metadata.push(card.due.clone());
            }
            if !metadata.is_empty() {
                body.extend(wrap_lines(&single(&metadata.join(" · ")), width));
            }
            for line in card.notes.trim().lines() {
                body.extend(wrap_lines(&single(line), width));
            }
        }
        Self {
            title,
            title_indent,
            body,
            tags,
            inline_tags,
            expandable,
            expanded,
        }
    }

    pub fn inline_width(&self) -> usize {
        tag_width(&self.inline_tags)
    }

    pub fn body_start(&self) -> usize {
        self.tag_start()
            + self.tags.len()
            + usize::from(!self.tags.is_empty() && !self.body.is_empty())
    }

    pub fn tag_start(&self) -> usize {
        self.title.len() + usize::from(!self.tags.is_empty())
    }
}

pub struct CardItem {
    pub index: Option<usize>,
    pub start: i32,
    pub height: i32,
    pub lines: CardLines,
}

impl CardItem {
    pub fn end(&self) -> i32 {
        self.start + self.height
    }
}

#[derive(Default)]
pub struct CardStack {
    pub items: Vec<CardItem>,
    pub height: i32,
}

impl CardStack {
    pub fn push(&mut self, index: Option<usize>, lines: CardLines) {
        let height = 2 * CARD_BORDER + (lines.body_start() + lines.body.len()) as i32;
        let start = self.height;
        self.items.push(CardItem {
            index,
            start,
            height,
            lines,
        });
        self.height = start + height;
    }

    pub fn max_scroll(&self, pane: Pane) -> i32 {
        (self.height - pane.body().h).max(0)
    }

    pub fn visible_rows(&self, top: i32, height: i32) -> Range<usize> {
        self.items.partition_point(|item| item.end() <= top)
            ..self.items.partition_point(|item| item.start < top + height)
    }

    pub fn row_at(&self, y: i32) -> Option<usize> {
        let row = self
            .items
            .partition_point(|item| item.start <= y)
            .checked_sub(1)?;
        (y < self.items[row].end()).then_some(row)
    }

    pub fn reveal(&self, pane: Pane, top: i32, row: usize, title_first: bool) -> i32 {
        let Some(item) = self.items.get(row) else {
            return 0;
        };
        let capacity = pane.body().h;
        if title_first && item.height > capacity {
            item.start
        } else {
            top.clamp(item.end().min(item.start + capacity) - capacity, item.start)
        }
        .clamp(0, self.max_scroll(pane))
    }
}

pub struct View {
    pub area: Rect,
    pub terminal_height: u16,
    pub panes: Vec<Pane>,
    pub width: i32,
    pub height: i32,
    pub stacks: HashMap<Id, CardStack>,
    axis: Axis,
    sizing: Sizing,
    has_height_layout: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ResizeDimension {
    Width,
    Height,
}

impl ResizeDimension {
    fn area(self, area: Area) -> Area {
        match self {
            Self::Width => area,
            Self::Height => Area::new(area.y, area.x, area.h, area.w),
        }
    }

    fn minimum(self, pane: &Pane) -> i32 {
        match self {
            Self::Height => MIN_LIST_HEIGHT,
            Self::Width if pane.collapsed => BOOKMARK_WIDTH,
            Self::Width => i32::from(MIN_WIDTH),
        }
    }

    fn resizable(self, pane: &Pane) -> bool {
        self == Self::Height || !pane.collapsed
    }
}

#[derive(Clone, Copy)]
pub struct HorizontalScroll {
    pub track: Rect,
    pub thumb: u16,
    max: i32,
}

impl HorizontalScroll {
    pub fn thumb_start(self, offset: i32) -> i32 {
        let travel = i64::from(self.track.width - self.thumb);
        ((i64::from(offset) * travel + i64::from(self.max) / 2) / i64::from(self.max)) as i32
    }

    pub fn offset(self, start: i32) -> i32 {
        let travel = i32::from(self.track.width - self.thumb);
        (i64::from(start.clamp(0, travel)) * i64::from(self.max) / i64::from(travel)) as i32
    }
}

impl View {
    pub fn new(screen: Rect, board: &Board, preview: Option<&ResizeLayout>) -> Self {
        let mut view = Self::build(screen, board, preview, false);
        if view.width > i32::from(screen.width) {
            view = Self::build(screen, board, preview, true);
        }
        let dividers: Vec<_> = view
            .panes
            .iter()
            .map(|pane| view.divider(*pane, true, ResizeDimension::Height).is_some())
            .collect();
        for (pane, divider) in view.panes.iter_mut().zip(dividers) {
            pane.height_divider = divider;
        }
        view
    }

    fn build(screen: Rect, board: &Board, preview: Option<&ResizeLayout>, scrollbar: bool) -> Self {
        let layout = preview.or(board.resize_layout.as_ref());
        let snapshot = layout.filter(|snapshot| snapshot.viewport == screen.width);
        let preferred_height = |list: &List| {
            layout
                .and_then(|layout| layout.heights.get(&list.id).copied())
                .map(i32::from)
        };
        let fixed = |list: &List| {
            if list.collapsed {
                return Some(BOOKMARK_WIDTH);
            }
            if let Some(width) = snapshot
                .and_then(|snapshot| snapshot.widths.get(&list.id).copied())
                .or(list.fixed_width)
                .map(|width| i32::from(width.max(MIN_WIDTH)))
            {
                return Some(width);
            }
            if board.sizing == Sizing::Content {
                let content = list
                    .cards
                    .iter()
                    .map(|card| {
                        let text_width = |value: &str| single(value).width();
                        let notes = card.notes.lines().map(text_width).max().unwrap_or(0);
                        let tags: usize = card
                            .labels
                            .iter()
                            .take(MAX_TAGS)
                            .map(|tag| text_width(tag) + TAG_PADDING.len() * 2 + 1)
                            .sum();
                        let metadata = if card.priority.is_empty() {
                            0
                        } else {
                            text_width(&card.priority) + 2
                        } + text_width(&card.due)
                            + if card.priority.is_empty() || card.due.is_empty() {
                                0
                            } else {
                                3
                            };
                        text_width(&card.title)
                            .max(notes)
                            .max(tags.saturating_sub(1))
                            .max(metadata)
                    })
                    .max()
                    .unwrap_or(0);
                Some(
                    (content + 8 + 2 * CARD_INSET_X as usize)
                        .max(list.title.width() + 14)
                        .clamp(MIN_WIDTH as usize, 80) as i32,
                )
            } else {
                None
            }
        };
        let area = Rect::new(
            screen.x,
            screen.y + 3,
            screen.width,
            screen.height.saturating_sub(6 + u16::from(scrollbar)),
        );
        let mut view = Self {
            area,
            terminal_height: screen.height,
            panes: Vec::new(),
            width: 0,
            height: 0,
            stacks: HashMap::new(),
            axis: board.axis,
            sizing: board.sizing,
            has_height_layout: layout.is_some_and(|layout| !layout.heights.is_empty()),
        };
        let available = i32::from(area.height).max(MIN_LIST_HEIGHT);
        if board.axis == Axis::Grid {
            view.place_grid(board, fixed, preferred_height, available);
            if board.sizing == Sizing::Screen {
                view.fill_rows();
            }
            return view;
        }
        let mut groups = Vec::new();
        let mut group = Vec::new();
        for list in &board.lists {
            if !list.stacked && !group.is_empty() {
                groups.push(std::mem::take(&mut group));
            }
            if !list.hidden {
                group.push(list);
            }
        }
        if !group.is_empty() {
            groups.push(group);
        }
        if groups.is_empty() {
            return view;
        }
        let fill = board.sizing == Sizing::Screen;
        match board.axis {
            Axis::Horizontal => {
                view.place_stacks(&groups, fixed, preferred_height, available, fill);
            }
            Axis::Vertical => {
                let row_heights = tile_heights(
                    available,
                    groups
                        .iter()
                        .map(|group| group.iter().filter_map(|list| preferred_height(list)).max()),
                );
                let mut y = 0;
                for (group, row_height) in groups.iter().zip(row_heights) {
                    let mut x = 0;
                    let widths = fit_widths(
                        group.iter().map(|list| match fixed(list) {
                            Some(width) => (width, false),
                            None => (0, true),
                        }),
                        area.width,
                        fill,
                    );
                    for (list, width) in group.iter().zip(widths) {
                        view.push(list, Area::new(x, y, width, row_height));
                        x += width - 1;
                    }
                    y += row_height - 1;
                }
                if fill {
                    view.fill_rows();
                }
            }
            Axis::Grid => unreachable!(),
        }
        view
    }

    fn place_stacks(
        &mut self,
        groups: &[Vec<&List>],
        fixed: impl Fn(&List) -> Option<i32>,
        preferred_height: impl Fn(&List) -> Option<i32>,
        available: i32,
        fill: bool,
    ) {
        let available = groups.iter().fold(available, |height, group| {
            height.max(1 + group.len() as i32 * (MIN_LIST_HEIGHT - 1))
        });
        let defaults = fit_widths(
            groups
                .iter()
                .map(|group| stack_width(group.iter().map(|list| fixed(list)))),
            self.area.width,
            fill,
        );
        let mut columns: Vec<Vec<_>> = groups
            .iter()
            .map(|group| {
                let heights =
                    tile_heights(available, group.iter().map(|list| preferred_height(list)));
                let mut y = 0;
                group
                    .iter()
                    .zip(heights)
                    .map(|(&list, height)| {
                        let area = Area::new(0, y, 0, height);
                        y += height - 1;
                        (list, area)
                    })
                    .collect()
            })
            .collect();

        let boundary_x = |tiles: &[(&List, Area)], nominal: i32| {
            let manual = tiles
                .iter()
                .filter(|(list, _)| !list.collapsed)
                .filter_map(|(list, area)| fixed(list).map(|width| area.x + width - 1))
                .max();
            let minimum = tiles
                .iter()
                .map(|(list, area)| {
                    area.x
                        + if list.collapsed {
                            BOOKMARK_WIDTH
                        } else {
                            i32::from(MIN_WIDTH)
                        }
                        - 1
                })
                .max()
                .unwrap();
            if tiles.iter().all(|(list, _)| list.collapsed) {
                minimum
            } else {
                manual.unwrap_or(nominal).max(minimum)
            }
        };

        let mut nominal = 0;
        for (index, width) in defaults.into_iter().enumerate() {
            nominal += width - 1;
            let (placed, remaining) = columns.split_at_mut(index + 1);
            let left = &mut placed[index];
            if let Some(right) = remaining.first_mut() {
                let (mut left_start, mut right_start) = (0, 0);
                // A shared horizontal edge separates independently movable divider segments.
                while left_start < left.len() {
                    let (mut left_end, mut right_end) = (left_start + 1, right_start + 1);
                    while left[left_end - 1].1.bottom() != right[right_end - 1].1.bottom() {
                        if left[left_end - 1].1.bottom() < right[right_end - 1].1.bottom() {
                            left_end += 1;
                        } else {
                            right_end += 1;
                        }
                    }
                    let x = boundary_x(&left[left_start..left_end], nominal);
                    for (_, area) in &mut left[left_start..left_end] {
                        area.w = x - area.x + 1;
                    }
                    for (_, area) in &mut right[right_start..right_end] {
                        area.x = x;
                    }
                    (left_start, right_start) = (left_end, right_end);
                }
            } else {
                let mut x = boundary_x(left, nominal);
                if fill && left.iter().any(|(list, _)| !list.collapsed) {
                    x = x.max(i32::from(self.area.width) - 1);
                }
                for (_, area) in left {
                    area.w = x - area.x + 1;
                }
            }
        }
        for (list, area) in columns.into_iter().flatten() {
            self.push(list, area);
        }
    }

    fn place_grid(
        &mut self,
        board: &Board,
        fixed: impl Fn(&List) -> Option<i32>,
        preferred_height: impl Fn(&List) -> Option<i32>,
        available: i32,
    ) {
        let lists: Vec<_> = board.visible_lists().collect();
        if lists.is_empty() {
            return;
        }
        let balanced = (lists.len() - 1).isqrt() + 1;
        let fitting = ((i32::from(self.area.width) - 1) / (AUTO_MIN_WIDTH - 1)).max(1) as usize;
        let columns = balanced.min(fitting);
        let heights = tile_heights(
            available,
            lists
                .chunks(columns)
                .map(|row| row.iter().filter_map(|list| preferred_height(list)).max()),
        );
        let mut y = 0;
        for (lists, height) in lists.chunks(columns).zip(heights) {
            let mut x = 0;
            let widths = fit_widths(
                lists
                    .iter()
                    .map(|list| fixed(list).map_or((0, true), |width| (width, false))),
                self.area.width,
                board.sizing == Sizing::Screen,
            );
            for (&list, width) in lists.iter().zip(widths) {
                self.push(list, Area::new(x, y, width, height));
                x += width - 1;
            }
            y += height - 1;
        }
    }

    fn push(&mut self, list: &List, area: Area) {
        self.width = self.width.max(area.right() + 1);
        self.height = self.height.max(area.bottom() + 1);
        self.panes.push(Pane {
            id: list.id,
            area,
            collapsed: list.collapsed,
            height_divider: false,
        });
    }

    fn fill_rows(&mut self) {
        for row in self.panes.chunk_by_mut(|a, b| a.area.y == b.area.y) {
            let extra = self.width - row.last().unwrap().area.right() - 1;
            if let Some(index) = row.iter().rposition(|pane| !pane.collapsed) {
                row[index].area.w += extra;
                for pane in &mut row[index + 1..] {
                    pane.area.x += extra;
                }
            }
        }
    }

    fn divider(
        &self,
        origin: Pane,
        forward: bool,
        dimension: ResizeDimension,
    ) -> Option<(Vec<Pane>, Vec<Pane>)> {
        let origin = dimension.area(origin.area);
        let x = if forward { origin.right() } else { origin.x };
        let mut top = origin.y;
        let mut bottom = origin.bottom();
        let borders = |pane: &Pane| {
            let area = dimension.area(pane.area);
            area.x == x || area.right() == x
        };
        if dimension == ResizeDimension::Height && self.axis != Axis::Horizontal {
            // Row-based layouts have one horizontal divider across the entire row.
            top = 0;
            bottom = self.width - 1;
        }
        loop {
            let previous = (top, bottom);
            for pane in self.panes.iter().filter(|pane| borders(pane)) {
                let area = dimension.area(pane.area);
                if area.y < bottom && area.bottom() > top {
                    top = top.min(area.y);
                    bottom = bottom.max(area.bottom());
                }
            }
            if previous == (top, bottom) {
                break;
            }
        }
        let (left, right_side): (Vec<_>, Vec<_>) = self
            .panes
            .iter()
            .copied()
            .filter(|pane| {
                let area = dimension.area(pane.area);
                borders(pane) && area.y < bottom && area.bottom() > top
            })
            .partition(|pane| dimension.area(pane.area).right() == x);
        if !left.iter().any(|pane| dimension.resizable(pane))
            || !right_side.iter().any(|pane| dimension.resizable(pane))
        {
            return None;
        }
        Some(if forward {
            (left, right_side)
        } else {
            (right_side, left)
        })
    }

    pub fn resize_partition(&self, origin: Pane) -> (Vec<Pane>, Vec<Pane>) {
        self.resize_partition_for(origin, ResizeDimension::Width)
    }

    fn resize_partition_for(
        &self,
        origin: Pane,
        dimension: ResizeDimension,
    ) -> (Vec<Pane>, Vec<Pane>) {
        self.divider(origin, true, dimension)
            .or_else(|| self.divider(origin, false, dimension))
            .unwrap_or_else(|| (vec![origin], Vec::new()))
    }

    pub fn can_drag_width(&self, pane: Pane) -> bool {
        self.divider(pane, true, ResizeDimension::Width).is_some()
            || self.sizing == Sizing::Content
                && self.divider(pane, false, ResizeDimension::Width).is_none()
    }

    pub fn can_drag_height(&self, pane: Pane) -> bool {
        pane.height_divider
    }

    pub fn resize_layout(&self, id: Id, width: u16) -> ResizeLayout {
        self.resize_layout_for(id, width, ResizeDimension::Width)
    }

    pub fn resize_height_layout(&self, id: Id, height: u16) -> ResizeLayout {
        self.resize_layout_for(id, height, ResizeDimension::Height)
    }

    fn resize_layout_for(&self, id: Id, size: u16, dimension: ResizeDimension) -> ResizeLayout {
        let mut widths: std::collections::BTreeMap<_, _> = self
            .panes
            .iter()
            .filter(|pane| !pane.collapsed)
            .map(|pane| (pane.id, pane.area.w as u16))
            .collect();
        let mut heights = if self.has_height_layout || dimension == ResizeDimension::Height {
            self.panes
                .iter()
                .map(|pane| (pane.id, pane.area.h as u16))
                .collect()
        } else {
            Default::default()
        };
        if let Some(origin) = self.pane(id).filter(|pane| dimension.resizable(pane)) {
            let (members, neighbors) = self.resize_partition_for(origin, dimension);
            let extent = |pane: &Pane| dimension.area(pane.area).w;
            let mut lower = members
                .iter()
                .map(|pane| dimension.minimum(pane) - extent(pane))
                .max()
                .unwrap();
            let mut upper = members
                .iter()
                .map(|pane| i32::from(u16::MAX) - extent(pane))
                .min()
                .unwrap();
            for pane in &neighbors {
                lower = lower.max(extent(pane) - i32::from(u16::MAX));
                upper = upper.min(extent(pane) - dimension.minimum(pane));
            }
            let delta = if neighbors.is_empty()
                && (self.sizing == Sizing::Screen || dimension == ResizeDimension::Height)
            {
                0
            } else {
                (i32::from(size) - extent(&origin)).clamp(lower, upper)
            };
            let sizes = if dimension == ResizeDimension::Width {
                &mut widths
            } else {
                &mut heights
            };
            for pane in members.into_iter().filter(|pane| dimension.resizable(pane)) {
                sizes.insert(pane.id, (extent(&pane) + delta) as u16);
            }
            for pane in neighbors
                .into_iter()
                .filter(|pane| dimension.resizable(pane))
            {
                sizes.insert(pane.id, (extent(&pane) - delta) as u16);
            }
        }
        ResizeLayout {
            viewport: self.area.width,
            widths,
            heights,
        }
    }

    pub fn pane(&self, id: Id) -> Option<Pane> {
        self.panes.iter().find(|pane| pane.id == id).copied()
    }

    pub fn stack(&self, id: Id) -> &CardStack {
        &self.stacks[&id]
    }

    pub fn horizontal_scroll(&self) -> Option<HorizontalScroll> {
        let max = self.width - i32::from(self.area.width);
        if max <= 0 || self.area.width < 8 {
            return None;
        }
        let track = Rect::new(self.area.x + 3, self.area.bottom(), self.area.width - 6, 1);
        let thumb = (i64::from(track.width) * i64::from(self.area.width) / i64::from(self.width))
            .clamp(1, i64::from(track.width - 1)) as u16;
        Some(HorizontalScroll { track, thumb, max })
    }

    pub fn at(&self, x: i32, y: i32) -> Option<Pane> {
        self.panes
            .iter()
            .find(|pane| pane.area.contains(x, y))
            .copied()
    }

    pub fn point(&self, pan: (i32, i32), column: u16, row: u16) -> Option<(i32, i32)> {
        let x = i32::from(column) - i32::from(self.area.x);
        let y = i32::from(row) - i32::from(self.area.y);
        if x >= 0 && x < i32::from(self.area.width) && y >= 0 && y < i32::from(self.area.height) {
            Some((x + pan.0, y + pan.1))
        } else {
            None
        }
    }

    pub fn clipped(&self, pan: (i32, i32), area: Area) -> Option<Rect> {
        if area.w <= 0 || area.h <= 0 {
            return None;
        }
        let left = (area.x - pan.0).max(0);
        let top = (area.y - pan.1).max(0);
        let right = (area.right() - pan.0 + 1).min(i32::from(self.area.width));
        let bottom = (area.bottom() - pan.1 + 1).min(i32::from(self.area.height));
        if left >= right || top >= bottom {
            return None;
        }
        Some(Rect::new(
            self.area.x + left as u16,
            self.area.y + top as u16,
            (right - left) as u16,
            (bottom - top) as u16,
        ))
    }

    pub fn clamp(&self, (x, y): (i32, i32)) -> (i32, i32) {
        (
            x.clamp(0, (self.width - i32::from(self.area.width)).max(0)),
            y.clamp(0, (self.height - i32::from(self.area.height)).max(0)),
        )
    }

    pub fn reveal(&self, pan: (i32, i32), area: Area) -> (i32, i32) {
        fn fit(offset: i32, start: i32, end: i32, available: i32) -> i32 {
            if end - start >= available {
                start
            } else {
                offset.clamp(end + 1 - available, start)
            }
        }
        self.clamp((
            fit(pan.0, area.x, area.right(), i32::from(self.area.width)),
            fit(pan.1, area.y, area.bottom(), i32::from(self.area.height)),
        ))
    }

    pub fn adjacent(&self, from: Id, dx: i32, dy: i32) -> Option<Id> {
        let origin = self.pane(from)?.area;
        let center = (origin.x * 2 + origin.w, origin.y * 2 + origin.h);
        self.panes
            .iter()
            .filter_map(|pane| {
                let a = pane.area;
                let x = a.x * 2 + a.w - center.0;
                let y = a.y * 2 + a.h - center.1;
                let along = x * dx + y * dy;
                let across = (x * dy + y * dx).abs();
                let overlaps = if dx != 0 {
                    a.y < origin.bottom() && origin.y < a.bottom()
                } else {
                    a.x < origin.right() && origin.x < a.right()
                };
                (along > 0
                    && if dx != 0 {
                        a.x >= origin.right() || a.right() <= origin.x
                    } else {
                        a.y >= origin.bottom() || a.bottom() <= origin.y
                    })
                .then_some((!overlaps, along + across, across, pane.id))
            })
            .min()
            .map(|(_, _, _, id)| id)
    }
}

fn stack_width(widths: impl Iterator<Item = Option<i32>>) -> (i32, bool) {
    let (widest, auto) = widths.fold((0, false), |(widest, auto), width| {
        (widest.max(width.unwrap_or(0)), auto || width.is_none())
    });
    (if auto { 0 } else { widest }, auto)
}

fn group_heights(available: i32, count: usize) -> (i32, usize) {
    let count = count as i32;
    let height = ((available + count - 1) / count).max(MIN_LIST_HEIGHT);
    let used = (height - 1) * count + 1;
    (height, (available - used).max(0) as usize)
}

fn tile_heights(available: i32, preferences: impl Iterator<Item = Option<i32>>) -> Vec<i32> {
    let preferences: Vec<_> = preferences.collect();
    let (height, extra) = group_heights(available, preferences.len());
    let defaults: Vec<_> = (0..preferences.len())
        .map(|row| height + i32::from(row < extra))
        .collect();
    if preferences.iter().all(Option::is_none) {
        return defaults;
    }
    // Preserve the distribution of space above the minimum height when the terminal size changes.
    let weights: Vec<_> = preferences
        .into_iter()
        .zip(&defaults)
        .map(|(preferred, &default)| {
            i64::from((preferred.unwrap_or(default) - MIN_LIST_HEIGHT).max(0))
        })
        .collect();
    let total: i64 = weights.iter().sum();
    if total == 0 {
        return defaults;
    }
    let budget = i64::from(defaults.iter().sum::<i32>() - MIN_LIST_HEIGHT * defaults.len() as i32);
    let mut cumulative = 0;
    let mut assigned = 0;
    weights
        .into_iter()
        .map(|weight| {
            cumulative += weight;
            let next = cumulative * budget / total;
            let height = MIN_LIST_HEIGHT + (next - assigned) as i32;
            assigned = next;
            height
        })
        .collect()
}

fn fit_widths(columns: impl Iterator<Item = (i32, bool)>, available: u16, fill: bool) -> Vec<i32> {
    let mut columns: Vec<_> = columns
        .map(|(width, auto)| {
            (
                if auto {
                    width.max(AUTO_MIN_WIDTH)
                } else {
                    width
                },
                auto,
            )
        })
        .collect();
    let used = columns.iter().map(|(width, _)| width - 1).sum::<i32>() + 1;
    let mut flexible = columns.iter().filter(|(_, auto)| *auto).count() as i32;
    let mut extra = (i32::from(available) - used).max(0);
    if flexible == 0 && fill {
        if let Some((width, _)) = columns
            .iter_mut()
            .rev()
            .find(|(width, _)| *width > BOOKMARK_WIDTH)
        {
            *width += extra;
        }
    }
    columns
        .into_iter()
        .map(|(width, auto)| {
            if !auto {
                return width;
            }
            let share = (extra + flexible - 1) / flexible;
            flexible -= 1;
            extra -= share;
            width + share
        })
        .collect()
}

pub fn shorten(value: &str, width: usize) -> String {
    if width == 0 || value.width() <= width {
        return if width == 0 {
            String::new()
        } else {
            value.into()
        };
    }
    let mut used = 0;
    let mut end = 0;
    for (index, grapheme) in value.grapheme_indices(true) {
        used += grapheme.width();
        if used >= width {
            break;
        }
        end = index + grapheme.len();
    }
    format!("{}…", &value[..end])
}

pub fn wrap_lines(line: &str, width: usize) -> Vec<String> {
    let mut src = line.trim();
    if src.is_empty() {
        return vec![String::new()];
    }
    let mut lines = Vec::new();
    while !src.is_empty() {
        let mut used = 0;
        let mut end = 0;
        let mut gap = 0;
        for (i, g) in src.grapheme_indices(true) {
            used += g.width();
            if used > width {
                break;
            }
            end = i + g.len();
            if g.chars().all(char::is_whitespace) {
                gap = i;
            }
        }
        if end == src.len() || end == 0 {
            lines.push(src.into());
            break;
        }
        end = if gap > 0 { gap } else { end };
        lines.push(src[..end].trim_end().into());
        src = src[end..].trim_start();
    }
    lines
}

pub fn single(value: &str) -> String {
    value
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}
