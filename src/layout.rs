use crate::model::{Axis, Board, Card, Id, List, ResizeLayout, Sizing, MAX_TAGS, MIN_WIDTH};
use ratatui::layout::Rect;
use std::{collections::HashMap, ops::Range};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

pub const MIN_TERMINAL: (u16, u16) = (34, 18);
const MIN_LIST_HEIGHT: i32 = 9;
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
}

impl Pane {
    pub fn collapse_button(self) -> Area {
        if self.collapsed {
            Area::new(
                self.area.x + 1,
                self.area.y + 1,
                self.area.w - 2,
                self.area.h - 2,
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
            self.area.h - 4,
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
    let mut rows: Vec<Vec<TagChip>> = Vec::new();
    let mut used = 0;
    for mut chip in tag_chips(labels) {
        chip.text = shorten(&chip.text, width.saturating_sub(TAG_PADDING.len() * 2));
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
            || !card.notes.trim().is_empty()
            || !card.priority.is_empty()
            || !card.due.is_empty();
        let expanded = selected && expandable;
        let inline_width = tag_width(&all_tags) + usize::from(!all_tags.is_empty());
        let (tags, inline_tags) = if editing || label_width + inline_width > title_width {
            (tag_rows(&card.labels, width), Vec::new())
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
        let height = 2 + (lines.body_start() + lines.body.len()) as i32;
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
    grid: bool,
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
        let view = Self::build(screen, board, preview, false);
        if view.width > i32::from(screen.width) {
            Self::build(screen, board, preview, true)
        } else {
            view
        }
    }

    fn build(screen: Rect, board: &Board, preview: Option<&ResizeLayout>, scrollbar: bool) -> Self {
        let snapshot = preview
            .or(board.resize_layout.as_ref())
            .filter(|snapshot| snapshot.viewport == screen.width);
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
                    (content + 12)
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
            grid: board.axis == Axis::Grid,
        };
        let available = i32::from(area.height).max(MIN_LIST_HEIGHT);
        if view.grid {
            view.place_grid(board, fixed, available);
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
        let (row_height, extra_rows) = group_heights(available, groups.len());
        let mut x = 0;
        let mut y = 0;
        let horizontal_widths = fit_widths(
            groups
                .iter()
                .map(|group| column_width(group.iter().map(|list| fixed(list)))),
            area.width,
        );
        for (row, (group, group_width)) in groups.into_iter().zip(horizontal_widths).enumerate() {
            match board.axis {
                Axis::Horizontal => {
                    let (height, extra) = group_heights(available, group.len());
                    y = 0;
                    for (i, list) in group.iter().enumerate() {
                        let height = height + i32::from(i < extra);
                        let width = fixed(list).unwrap_or(group_width);
                        view.push(list, Area::new(x, y, width, height));
                        y += height - 1;
                    }
                    x += group_width - 1;
                }
                Axis::Vertical => {
                    let row_height = row_height + i32::from(row < extra_rows);
                    x = 0;
                    let widths = fit_widths(
                        group.iter().map(|list| match fixed(list) {
                            Some(width) => (width, false),
                            None => (0, true),
                        }),
                        area.width,
                    );
                    for (list, width) in group.iter().zip(widths) {
                        view.push(list, Area::new(x, y, width, row_height));
                        x += width - 1;
                    }
                    y += row_height - 1;
                }
                Axis::Grid => unreachable!(),
            }
        }
        view
    }

    fn place_grid(&mut self, board: &Board, fixed: impl Fn(&List) -> Option<i32>, available: i32) {
        let lists: Vec<_> = board.visible_lists().collect();
        if lists.is_empty() {
            return;
        }
        let balanced = (lists.len() - 1).isqrt() + 1;
        let fitting = ((i32::from(self.area.width) - 1) / (AUTO_MIN_WIDTH - 1)).max(1) as usize;
        let columns = balanced.min(fitting);
        let widths = fit_widths(
            (0..columns).map(|col| {
                column_width(
                    lists
                        .iter()
                        .skip(col)
                        .step_by(columns)
                        .map(|list| fixed(list)),
                )
            }),
            self.area.width,
        );
        let (height, extra) = group_heights(available, lists.len().div_ceil(columns));
        let mut y = 0;
        for (row, lists) in lists.chunks(columns).enumerate() {
            let height = height + i32::from(row < extra);
            let mut x = 0;
            for (&list, &width) in lists.iter().zip(&widths) {
                let pane_width = if list.collapsed {
                    BOOKMARK_WIDTH
                } else {
                    width
                };
                self.push(list, Area::new(x, y, pane_width, height));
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
        });
    }

    pub fn resize_layout(&self, id: Id, width: u16) -> ResizeLayout {
        let mut widths: std::collections::BTreeMap<_, _> = self
            .panes
            .iter()
            .filter(|pane| !pane.collapsed)
            .map(|pane| (pane.id, pane.area.w as u16))
            .collect();
        for pane in self.resize_members(id) {
            widths.insert(pane.id, width);
        }
        ResizeLayout {
            viewport: self.area.width,
            widths,
        }
    }

    pub fn resize_members(&self, id: Id) -> impl Iterator<Item = Pane> + '_ {
        let origin = self.pane(id);
        self.panes.iter().copied().filter(move |pane| {
            !pane.collapsed
                && (pane.id == id || self.grid && origin.is_some_and(|a| pane.area.x == a.area.x))
        })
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

fn column_width(widths: impl Iterator<Item = Option<i32>>) -> (i32, bool) {
    widths.fold((0, false), |(widest, auto), width| {
        (widest.max(width.unwrap_or(0)), auto || width.is_none())
    })
}

fn group_heights(available: i32, count: usize) -> (i32, usize) {
    let count = count as i32;
    let height = ((available + count - 1) / count).max(MIN_LIST_HEIGHT);
    let used = (height - 1) * count + 1;
    (height, (available - used).max(0) as usize)
}

fn fit_widths(columns: impl Iterator<Item = (i32, bool)>, available: u16) -> Vec<i32> {
    let columns: Vec<_> = columns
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
