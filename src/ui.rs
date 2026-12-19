use crate::{
    app::{
        help_height, visibility_height, Action, App, Drag, Hits, Input, ListCommand, Overlay,
        Prompt, SettingsDialog, TagEdits, TagPicker, VisibilityPicker, CANCELLED_ROW, COMMANDS,
        COMPLETED_ROW, CONTRAST_ROW, FIRST_STATUS_ROW, LIST_BACKGROUND_ROW, THEME_ROW,
    },
    layout::{
        shorten, single, tag_rows, wrap_lines, Area, CardLines, Pane, TagChip, View, CARD_BORDER,
        CARD_INSET_X, MIN_TERMINAL, TAG_PADDING,
    },
    model::{tag_key, Id, Rgb, Settings, Status, Tag, ThemePreset, MAX_TAGS},
};
use ratatui::{
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear},
    Frame,
};
use std::collections::BTreeMap;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

// Indexed colors in this range identify theme roles until the frame is composed.
const BASE: Color = Color::Indexed(240);
const PANEL: Color = Color::Indexed(241);
const BAR: Color = Color::Indexed(242);
const FIELD: Color = Color::Indexed(243);
const TEXT: Color = Color::Indexed(244);
const MUTED: Color = Color::Indexed(245);
const QUIET: Color = Color::Indexed(246);
const ACCENT: Color = Color::Indexed(247);
const WARNING: Color = Color::Indexed(248);
const LIST: Color = Color::Indexed(249);
const PIN: &str = "⚑";

struct Theme {
    colors: [Rgb; 10],
    headings: Modifier,
    metadata: Modifier,
    contrast: u8,
}

impl Theme {
    fn new(settings: &Settings) -> Self {
        let (colors, headings, metadata) = match settings.theme {
            ThemePreset::Obsidian => (
                [
                    [22, 23, 27],
                    [34, 35, 40],
                    [44, 46, 52],
                    [25, 26, 31],
                    [216, 218, 223],
                    [162, 167, 177],
                    [102, 107, 119],
                    [161, 184, 180],
                    [218, 151, 143],
                ],
                Modifier::BOLD,
                Modifier::empty(),
            ),
            ThemePreset::Sepia => (
                [
                    [43, 36, 30],
                    [59, 49, 40],
                    [70, 58, 47],
                    [48, 40, 34],
                    [225, 211, 189],
                    [183, 162, 136],
                    [122, 104, 85],
                    [206, 176, 131],
                    [222, 157, 135],
                ],
                Modifier::BOLD | Modifier::ITALIC,
                Modifier::ITALIC,
            ),
            ThemePreset::Graphite => (
                [
                    [36, 36, 37],
                    [50, 50, 51],
                    [62, 62, 64],
                    [39, 39, 40],
                    [221, 220, 217],
                    [172, 171, 169],
                    [111, 111, 114],
                    [190, 193, 195],
                    [211, 158, 159],
                ],
                Modifier::empty(),
                Modifier::empty(),
            ),
            ThemePreset::Monokai => (
                [
                    [33, 34, 29],
                    [51, 52, 44],
                    [62, 64, 53],
                    [38, 39, 33],
                    [223, 222, 209],
                    [175, 174, 154],
                    [112, 115, 96],
                    [178, 191, 135],
                    [218, 150, 159],
                ],
                Modifier::BOLD,
                Modifier::ITALIC,
            ),
        };
        let mut roles = [settings.list_background(); 10];
        roles[..9].copy_from_slice(&colors);
        Self {
            colors: roles,
            headings,
            metadata,
            contrast: settings.contrast,
        }
    }

    fn resolve(&self, color: Color) -> Color {
        if let Color::Indexed(role @ 240..=249) = color {
            return rgb(self.colors[usize::from(role - 240)]);
        }
        color
    }
}

fn rgb([red, green, blue]: Rgb) -> Color {
    Color::Rgb(red, green, blue)
}

fn status_color(settings: &Settings, status: Status) -> Color {
    rgb(settings.palette[status.index()])
}

fn apply_theme(frame: &mut Frame, theme: &Theme) {
    let contrast = theme.contrast;
    for cell in &mut frame.buffer_mut().content {
        cell.set_fg(theme.resolve(cell.fg));
        cell.set_bg(theme.resolve(cell.bg));
        if contrast == 50 {
            continue;
        }
        let Color::Rgb(r, g, b) = cell.fg else {
            continue;
        };
        let Color::Rgb(br, bg, bb) = (if cell.bg == Color::Reset {
            theme.resolve(BASE)
        } else {
            cell.bg
        }) else {
            continue;
        };
        let foreground = u32::from(r) * 3 + u32::from(g) * 6 + u32::from(b);
        let background = u32::from(br) * 3 + u32::from(bg) * 6 + u32::from(bb);
        let mix = |channel: u8, surface: u8| {
            let channel = u16::from(channel);
            let (toward, amount) = if contrast < 50 {
                (u16::from(surface), u16::from(50 - contrast))
            } else {
                (
                    if foreground >= background { 255 } else { 0 },
                    u16::from(contrast - 50),
                )
            };
            ((channel * (100 - amount) + toward * amount) / 100) as u8
        };
        cell.set_fg(Color::Rgb(mix(r, br), mix(g, bg), mix(b, bb)));
    }
}

fn pen(fg: Color, bg: Color) -> Style {
    Style::new().fg(fg).bg(bg)
}

fn bold(style: Style) -> Style {
    style.add_modifier(Modifier::BOLD)
}

pub fn draw(frame: &mut Frame, app: &mut App, view: &View) -> Hits {
    let screen = frame.area();
    frame.render_widget(Block::new().style(pen(TEXT, BASE)), screen);
    let mut hits = Hits::new();
    let settings = match &app.overlay {
        Some(Overlay::Settings(dialog)) => &dialog.value,
        _ => &app.workspace.settings,
    };
    let theme = Theme::new(settings);
    if screen.width < MIN_TERMINAL.0 || screen.height < MIN_TERMINAL.1 {
        text(
            frame,
            Rect::new(0, screen.height / 2, screen.width, 1),
            "Resize to at least 34 × 18",
            pen(MUTED, BASE),
        );
        apply_theme(frame, &theme);
        return hits;
    }
    let legend = header(frame, app, &mut hits, &theme);
    if view.panes.is_empty() {
        let y = view.area.y + 1;
        let empty = app.board().lists.is_empty();
        text(
            frame,
            Rect::new(3, y, screen.width - 6, 1),
            if empty {
                "No lists yet"
            } else {
                "All lists are hidden"
            },
            bold(pen(TEXT, BASE)),
        );
        button(
            frame,
            app,
            &mut hits,
            Rect::new(3, y + 2, 18, 1),
            if empty {
                "[ + New list · N ]"
            } else {
                "[ Show lists · V ]"
            },
            if empty {
                Action::NewList
            } else {
                Action::ListVisibility
            },
        );
    } else {
        draw_board(frame, app, view, &mut hits, settings, &theme);
    }
    footer(frame, app, view, &mut hits);
    if app.overlay.is_some() {
        hits.retain(|(rect, action)| {
            matches!(app.overlay, Some(Overlay::Commands(_))) && matches!(action, Action::TopMenu)
                || matches!(app.overlay, Some(Overlay::ListVisibility(_)))
                    && matches!(action, Action::ListVisibility)
                    && rect.y == 1
                || matches!(app.overlay, Some(Overlay::ListActions { .. }))
                    && matches!(action, Action::OpenListActions(_))
        });
        let top = overlay(frame, app, view, &mut hits);
        if let (Some(top), Some(Overlay::Help(offset) | Overlay::Details(_, offset))) =
            (top, &mut app.overlay)
        {
            *offset = top;
        }
    } else if app.draft.is_none() && app.legend {
        draw_legend(frame, legend, &app.workspace.settings);
    }
    apply_theme(frame, &theme);
    hits
}

fn header(frame: &mut Frame, app: &App, hits: &mut Hits, theme: &Theme) -> Rect {
    let screen = frame.area();
    let menu = Rect::new(screen.width - 9, 1, 8, 1);
    let lists = Rect::new(menu.x - 10, menu.y, 9, 1);
    text(
        frame,
        Rect::new(1, 1, 8, 1),
        " TERBAN ",
        bold(pen(ACCENT, BAR)),
    );
    let width = lists.x - 11;
    text(
        frame,
        Rect::new(10, 1, width, 1),
        &shorten(&single(&app.board().title), usize::from(width)),
        pen(TEXT, BASE).add_modifier(theme.headings),
    );
    let label = if app.board().lists.iter().any(|list| list.hidden) {
        "[ Lists*]"
    } else {
        "[ Lists ]"
    };
    button(frame, app, hits, lists, label, Action::ListVisibility);
    button(frame, app, hits, menu, "[ Menu ]", Action::TopMenu);
    menu
}

fn draw_legend(frame: &mut Frame, anchor: Rect, settings: &Settings) {
    let w = 23;
    let area = Rect::new(
        anchor.right().saturating_sub(w),
        anchor.bottom().min(
            frame
                .area()
                .height
                .saturating_sub(Status::ALL.len() as u16 + 2),
        ),
        w,
        Status::ALL.len() as u16 + 2,
    );
    panel(frame, area, " Status ");
    for (i, status) in Status::ALL.into_iter().enumerate() {
        let color = status_color(settings, status);
        let line = Line::from(vec![
            Span::styled(" ▪ ", pen(color, PANEL)),
            Span::styled(format!(" {} ", i + 1), bold(pen(ACCENT, PANEL))),
            Span::styled(status.label(), pen(TEXT, PANEL)),
        ]);
        frame.render_widget(
            line,
            Rect::new(area.x + 2, area.y + 1 + i as u16, area.width - 4, 1),
        );
    }
}

fn footer(frame: &mut Frame, app: &App, view: &View, hits: &mut Hits) {
    let screen = frame.area();
    let y = screen.height - 3;
    let area = Rect::new(0, y, screen.width, 3);
    frame.buffer_mut().set_style(area, pen(TEXT, Color::Reset));
    let gap = if screen.width >= 60 { 2 } else { 1 };
    let labels: &[(&str, &str, Action)] = if app.draft.is_some() {
        &[
            ("✓ Save · Enter", "Save", Action::Save),
            ("Tags · Ctrl+T", "Tags", Action::OpenTags),
            ("× Cancel · Esc", "Cancel", Action::Close),
        ]
    } else {
        &[
            ("+ Create · n", "Create", Action::Create),
            ("✎ Update · u", "Update", Action::Update),
            ("× Delete · x", "Delete", Action::Delete),
            ("? Help", "Help", Action::Help),
        ]
    };
    let count = labels.len() as u16;
    let available = screen.width - gap * (count - 1);
    let mut left = 0;
    for (i, (label, short, action)) in labels.iter().enumerate() {
        let width = available / count + u16::from((i as u16) < available % count);
        let area = Rect::new(left, y, width, 3);
        let hover = app.mouse.is_some_and(|p| area.contains(p));
        let border = pen(if hover { ACCENT } else { QUIET }, Color::Reset);
        frame.render_widget(Block::bordered().border_style(border), area);
        let label = if label.width() <= usize::from(width - 2) {
            label
        } else {
            short
        };
        frame.render_widget(
            Line::styled(
                *label,
                bold(pen(if hover { ACCENT } else { TEXT }, Color::Reset)),
            )
            .centered(),
            Rect::new(left + 1, y + 1, width - 2, 1),
        );
        hits.push((area, *action));
        left += width + gap;
    }
    horizontal_scrollbar(frame, app, view, hits);

    let (message, color) = match app.gesture.filter(|g| g.active).map(|g| g.drag) {
        Some(Drag::Width { preview, .. }) => (format!("List width · {preview} columns"), ACCENT),
        Some(Drag::Height { list, preview, .. }) => {
            let height = view
                .pane(list)
                .map_or(i32::from(preview), |pane| pane.area.h);
            (format!("List height · {height} rows"), ACCENT)
        }
        Some(Drag::Card(_, _)) => ("Drop at the insertion line · Esc cancels".into(), ACCENT),
        Some(Drag::List(_)) => ("Drop on another list · Esc cancels".into(), ACCENT),
        _ if app.message.is_some() => {
            let (message, error) = app.message.as_ref().unwrap();
            (message.clone(), if *error { WARNING } else { MUTED })
        }
        _ if app.draft.is_some() => (
            if app.draft.as_ref().is_some_and(|draft| draft.card.is_some()) {
                "Edit the card title"
            } else {
                "Type a title for the new card"
            }
            .into(),
            MUTED,
        ),
        _ if !app.query.is_empty() || app.filter.is_some() => {
            let mut parts = Vec::new();
            if !app.query.is_empty() {
                parts.push(format!("Search · {}", app.query));
            }
            if let Some(status) = app.filter {
                parts.push(format!("Filter · {}", status.label()));
            }
            parts.push("Esc clears".into());
            (parts.join("  /  "), MUTED)
        }
        _ if view.width > i32::from(view.area.width)
            || view.height > i32::from(view.area.height) =>
        {
            (
                "Ctrl+arrows pan the board  ·  Tab selects the next list".into(),
                MUTED,
            )
        }
        _ => (String::new(), MUTED),
    };
    text(
        frame,
        Rect::new(1, 2, screen.width - 2, 1),
        &shorten(&single(&message), usize::from(screen.width - 2)),
        pen(color, BASE),
    );
}

fn horizontal_scrollbar(frame: &mut Frame, app: &App, view: &View, hits: &mut Hits) {
    let Some(bar) = view.horizontal_scroll() else {
        return;
    };
    let start = bar.thumb_start(app.pan.0) as u16;
    text(
        frame,
        bar.track,
        &"─".repeat(usize::from(bar.track.width)),
        pen(QUIET, BASE),
    );
    let thumb = Rect::new(bar.track.x + start, bar.track.y, bar.thumb, 1);
    text(
        frame,
        thumb,
        &"━".repeat(usize::from(bar.thumb)),
        pen(ACCENT, BASE),
    );
    hits.push((bar.track, Action::PanTrack));
    let step = i32::from(view.area.width / 4).max(1);
    for (x, label, delta) in [(0, " ◀ ", -step), (bar.track.right(), " ▶ ", step)] {
        button(
            frame,
            app,
            hits,
            Rect::new(x, bar.track.y, 3, 1),
            label,
            Action::Pan(delta),
        );
    }
}

fn button(frame: &mut Frame, app: &App, hits: &mut Hits, area: Rect, label: &str, action: Action) {
    let hover = app.mouse.is_some_and(|position| area.contains(position));
    let style = if hover {
        bold(pen(BASE, ACCENT))
    } else {
        bold(pen(ACCENT, BAR))
    };
    text(frame, area, label, style);
    hits.push((area, action));
}

struct Canvas<'a, 'b> {
    frame: &'a mut Frame<'b>,
    view: &'a View,
    pan: (i32, i32),
    clip: Option<Area>,
}

impl Canvas<'_, '_> {
    fn clipped(&self, area: Area) -> Option<Rect> {
        self.view.clipped(
            self.pan,
            self.clip.map_or(area, |clip| area.intersection(clip)),
        )
    }

    fn rows(&self, area: Area) -> std::ops::Range<i32> {
        self.clipped(area).map_or(0..0, |visible| {
            let top = self.pan.1 + i32::from(visible.y - self.view.area.y);
            top..top + i32::from(visible.height)
        })
    }

    fn fill(&mut self, area: Area, style: Style) {
        if let Some(rect) = self.clipped(area) {
            self.frame.buffer_mut().set_style(rect, style);
        }
    }

    fn line(&mut self, x: i32, y: i32, width: i32, line: &str, style: Style) {
        if let Some(rect) = self.clipped(Area::new(x, y, width, 1)) {
            let offset = i32::from(rect.x) - i32::from(self.view.area.x) + self.pan.0 - x;
            let clipped;
            let line = if offset == 0 {
                line
            } else {
                clipped = clip_left(line, offset as usize);
                &clipped
            };
            let buffer = self.frame.buffer_mut();
            let (end, _) = buffer.set_stringn(rect.x, rect.y, line, usize::from(rect.width), style);
            if let Some(background) = style.bg {
                // Ratatui resets the extra cells occupied by wide graphemes.
                buffer.set_style(
                    Rect::new(rect.x, rect.y, end - rect.x, 1),
                    Style::new().bg(background),
                );
            }
        }
    }

    fn cell(&mut self, x: i32, y: i32, glyph: &str, style: Style) {
        if let Some(rect) = self.clipped(Area::new(x, y, 1, 1)) {
            self.frame
                .buffer_mut()
                .cell_mut((rect.x, rect.y))
                .unwrap()
                .set_symbol(glyph)
                .set_style(style);
        }
    }

    fn cursor(&mut self, x: i32, y: i32) {
        if let Some(rect) = self.clipped(Area::new(x, y, 1, 1)) {
            self.frame.set_cursor_position((rect.x, rect.y));
        }
    }
}

fn draw_board(
    frame: &mut Frame,
    app: &App,
    view: &View,
    hits: &mut Hits,
    settings: &Settings,
    theme: &Theme,
) {
    frame.buffer_mut().set_style(view.area, pen(TEXT, BASE));
    let mut canvas = Canvas {
        frame,
        view,
        pan: app.pan,
        clip: None,
    };
    let mut borders = vec![0_u8; usize::from(view.area.width) * usize::from(view.area.height)];
    for pane in &view.panes {
        canvas.fill(pane.area, pen(TEXT, LIST));
        trace_border(view, app.pan, &mut borders, pane.area);
    }
    for (index, mask) in borders
        .into_iter()
        .enumerate()
        .filter(|(_, mask)| *mask != 0)
    {
        let index = index as i32;
        let width = i32::from(view.area.width);
        canvas.cell(
            app.pan.0 + index % width,
            app.pan.1 + index / width,
            junction(mask),
            pen(QUIET, LIST),
        );
    }
    for pane in &view.panes {
        if view.clipped(app.pan, pane.area).is_some() {
            draw_pane(&mut canvas, app, *pane, settings, theme);
            draw_height_resize(&mut canvas, app, *pane);
        }
        let area = pane.actions_button();
        if let Some(rect) = canvas.clipped(area) {
            let active = app.mouse.is_some_and(|point| rect.contains(point))
                || matches!(app.overlay, Some(Overlay::ListActions { list, .. }) if list == pane.id);
            let style = if active {
                bold(pen(BASE, ACCENT))
            } else {
                bold(pen(ACCENT, BAR))
            };
            let label = if pane.collapsed { "⋯" } else { "[⋯]" };
            canvas.line(area.x, area.y, area.w, label, style);
            hits.push((rect, Action::OpenListActions(pane.id)));
        }
    }
    if let Some(gesture) = app.gesture.filter(|g| g.active) {
        if let Some((x, y)) = view.point(app.pan, gesture.position.x, gesture.position.y) {
            if let Some(pane) = view.at(x, y) {
                match gesture.drag {
                    Drag::Card(_, _) => {
                        let (_, marker) = app.drop_slot(view, pane, y);
                        let width = if pane.collapsed {
                            pane.area.w - 2
                        } else {
                            pane.body().w
                        };
                        canvas.line(
                            if pane.collapsed {
                                pane.area.x + 1
                            } else {
                                pane.area.x + 2
                            },
                            marker,
                            width,
                            &format!("╶{}╴", "━".repeat(width as usize - 2)),
                            bold(pen(ACCENT, LIST)),
                        );
                    }
                    Drag::List(id) if pane.id != id => {
                        let from = app.board().list(id);
                        let to = app.board().list(pane.id);
                        let before = to < from;
                        let same_row = view
                            .pane(id)
                            .is_some_and(|origin| origin.area.y == pane.area.y);
                        if same_row {
                            let x = if before {
                                pane.area.x
                            } else {
                                pane.area.right()
                            };
                            for y in pane.area.y + 1..pane.area.bottom() {
                                canvas.cell(x, y, "┃", pen(ACCENT, LIST));
                            }
                        } else {
                            let y = if before {
                                pane.area.y
                            } else {
                                pane.area.bottom()
                            };
                            canvas.line(
                                pane.area.x + 1,
                                y,
                                pane.area.w - 2,
                                &"━".repeat((pane.area.w - 2) as usize),
                                bold(pen(ACCENT, LIST)),
                            );
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

fn trace_border(view: &View, pan: (i32, i32), cells: &mut [u8], area: Area) {
    let Some(clip) = view.clipped(pan, area) else {
        return;
    };
    let x0 = i32::from(clip.x - view.area.x);
    let y0 = i32::from(clip.y - view.area.y);
    let x1 = x0 + i32::from(clip.width);
    let y1 = y0 + i32::from(clip.height);
    let width = i32::from(view.area.width);
    for y in y0..y1 {
        let py = y + pan.1;
        for x in x0..x1 {
            let px = x + pan.0;
            let mut mask = 0;
            if py == area.y || py == area.bottom() {
                mask |= u8::from(px > area.x) | (u8::from(px < area.right()) << 1);
            }
            if px == area.x || px == area.right() {
                mask |= (u8::from(py > area.y) << 2) | (u8::from(py < area.bottom()) << 3);
            }
            cells[(y * width + x) as usize] |= mask;
        }
    }
}

fn junction(mask: u8) -> &'static str {
    const GLYPHS: [&str; 16] = [
        " ", "╴", "╶", "─", "╵", "╯", "╰", "┴", "╷", "╮", "╭", "┬", "│", "┤", "├", "┼",
    ];
    GLYPHS[mask as usize]
}

fn draw_pane(
    canvas: &mut Canvas<'_, '_>,
    app: &App,
    pane: Pane,
    settings: &Settings,
    theme: &Theme,
) {
    let list = &app.board().lists[app.board().list(pane.id).unwrap()];
    if pane.collapsed {
        draw_bookmark(canvas, app, pane, &list.title, list.pinned);
        return;
    }
    let stack = canvas.view.stack(pane.id);
    let drafted = app.draft.as_ref().filter(|draft| draft.list == pane.id);
    let count = stack.items.len();
    let state = &app.lists[&pane.id];
    let area = pane.area;
    let focused = app.focus == Some(pane.id);
    let pointer = app.mouse.and_then(|p| canvas.view.point(app.pan, p.x, p.y));
    let title_style = pen(if focused { ACCENT } else { TEXT }, LIST).add_modifier(theme.headings);

    let title_width = pane.add().x - area.x - 3;
    canvas.cell(
        area.x + 2,
        area.y + 1,
        if list.pinned {
            PIN
        } else if focused {
            "▸"
        } else {
            "◇"
        },
        if list.pinned {
            bold(pen(ACCENT, BAR))
        } else {
            title_style
        },
    );
    let title_width = title_width - 2;
    canvas.line(
        area.x + 4,
        area.y + 1,
        title_width,
        &shorten(&single(&list.title), title_width.max(0) as usize),
        title_style,
    );

    let add = pane.add();
    let hover = pointer.is_some_and(|(x, y)| add.contains(x, y));
    canvas.line(
        add.x,
        add.y,
        add.w,
        "[+]",
        if hover {
            bold(pen(BASE, ACCENT))
        } else {
            bold(pen(ACCENT, BAR))
        },
    );
    let collapse = pane.collapse_button();
    let hover = pointer.is_some_and(|(x, y)| collapse.contains(x, y));
    canvas.cell(
        collapse.x,
        collapse.y,
        "‹",
        if hover {
            bold(pen(BASE, ACCENT))
        } else {
            pen(ACCENT, LIST)
        },
    );
    draw_resize(canvas, app, pane, pointer, focused);

    let body = pane.body();
    if count == 0 {
        let hint = if list.cards.is_empty() {
            "No cards"
        } else {
            "No matches"
        };
        canvas.line(body.x + 1, body.y, body.w - 2, hint, pen(MUTED, LIST));
    }
    canvas.clip = Some(body);
    for row in stack.visible_rows(state.top, body.h) {
        let item = &stack.items[row];
        let rect = pane.card(item.start - state.top, item.height);
        let card = item.index.map(|index| &list.cards[index]);
        let id = card.map(|card| card.id);
        let input = drafted
            .filter(|draft| draft.card == id)
            .map(|draft| &draft.input);
        let moving = app.gesture.is_some_and(|gesture| {
            gesture.active && matches!(gesture.drag, Drag::Card(_, item) if Some(item) == id)
        });
        let selected = (focused && state.row == row) || moving || input.is_some();
        if card.is_some() && (selected || item.lines.expandable) {
            canvas.clip = None;
            let y = (rect.y + CARD_BORDER).clamp(body.y, body.bottom());
            let glyph = if item.lines.expanded {
                "▾"
            } else if item.lines.expandable {
                "▸"
            } else {
                "•"
            };
            canvas.cell(
                body.x - 1,
                y,
                glyph,
                pen(if selected { ACCENT } else { QUIET }, LIST),
            );
            canvas.clip = Some(body);
        }
        let status = card.map_or(Status::Todo, |card| card.status);
        draw_card(
            canvas,
            rect,
            CardStyle {
                outline: status_color(settings, status),
                heading: theme.headings,
                metadata: theme.metadata,
                selected,
                tags: &app.workspace.tags,
                tag_updates: drafted
                    .filter(|draft| draft.card == id)
                    .map(|draft| &draft.tags.updates),
            },
            &item.lines,
            input,
        );
    }
    canvas.clip = None;
    let max = stack.max_scroll(pane);
    if max > 0 {
        draw_list_scrollbar(canvas, pane, pointer, state.top, max);
    }
}

fn draw_bookmark(canvas: &mut Canvas<'_, '_>, app: &App, pane: Pane, title: &str, pinned: bool) {
    let area = pane.area;
    let x = area.x + 1;
    let width = area.w - 2;
    let content = pane.collapse_button();
    let hover = app
        .mouse
        .and_then(|p| canvas.view.point(app.pan, p.x, p.y))
        .is_some_and(|(x, y)| pane.collapse_button().contains(x, y));
    let focused = app.focus == Some(pane.id);
    let background = if hover || focused { BAR } else { LIST };
    canvas.fill(content, pen(TEXT, background));
    canvas.cell(area.x + 2, area.y + 1, "›", bold(pen(ACCENT, background)));
    if pinned {
        canvas.cell(x, area.y + 2, PIN, bold(pen(ACCENT, BAR)));
    }
    let label = single(title);
    let mut glyphs = label.graphemes(true).peekable();
    for y in area.y + 2..=content.bottom() {
        let Some(glyph) = glyphs.next() else { break };
        let glyph = if y == content.bottom() && glyphs.peek().is_some() {
            "…"
        } else {
            glyph
        };
        let space = (width - glyph.width() as i32).max(0);
        let offset = if pinned { space.max(1) } else { space / 2 };
        canvas.line(
            x + offset,
            y,
            width - offset,
            glyph,
            pen(if focused { ACCENT } else { TEXT }, background),
        );
    }
}

fn draw_resize(
    canvas: &mut Canvas<'_, '_>,
    app: &App,
    pane: Pane,
    pointer: Option<(i32, i32)>,
    focused: bool,
) {
    if !canvas.view.can_drag_width(pane) {
        return;
    }
    let rail = pane.resize();
    let dragging = app.gesture.is_some_and(|gesture| {
        gesture.active && matches!(gesture.drag, Drag::Width { list, .. } if list == pane.id)
    });
    let hover = dragging || pointer.is_some_and(|(x, y)| rail.contains(x, y));
    let color = if hover || focused { ACCENT } else { QUIET };
    if hover {
        canvas.fill(rail, pen(color, LIST));
    }
    for y in rail.y + 1..rail.bottom() {
        let glyph = if y == rail.y + 1 && (hover || focused) {
            "↔"
        } else {
            "┊"
        };
        canvas.cell(rail.x, y, glyph, pen(color, LIST));
    }
}

fn draw_height_resize(canvas: &mut Canvas<'_, '_>, app: &App, pane: Pane) {
    if !canvas.view.can_drag_height(pane) {
        return;
    }
    let rail = pane.resize_height();
    let Some(visible) = canvas.clipped(rail) else {
        return;
    };
    let dragging = app.gesture.is_some_and(|gesture| {
        gesture.active && matches!(gesture.drag, Drag::Height { list, .. } if list == pane.id)
    });
    let hover = dragging
        || app
            .mouse
            .and_then(|point| canvas.view.point(app.pan, point.x, point.y))
            .is_some_and(|(x, y)| rail.contains(x, y));
    let focused = app.focus == Some(pane.id);
    let color = if hover || focused { ACCENT } else { QUIET };
    if hover {
        canvas.fill(rail, pen(color, LIST));
    }
    let start = canvas.pan.0 + i32::from(visible.x - canvas.view.area.x);
    for x in start..start + i32::from(visible.width) {
        let glyph = if x == start && (hover || focused) {
            "↕"
        } else {
            "┈"
        };
        canvas.cell(x, rail.y, glyph, pen(color, LIST));
    }
}

fn draw_list_scrollbar(
    canvas: &mut Canvas<'_, '_>,
    pane: Pane,
    pointer: Option<(i32, i32)>,
    top: i32,
    max: i32,
) {
    let bar = pane.scrollbar();
    let first = bar.y + 2;
    let travel = (bar.h - 5).max(0);
    let thumb = first + (i64::from(top) * i64::from(travel) / i64::from(max)) as i32;
    for y in first..bar.bottom() - 1 {
        let (glyph, color) = if y == thumb {
            ("▐█▌", ACCENT)
        } else {
            (" │ ", QUIET)
        };
        canvas.line(bar.x, y, bar.w, glyph, pen(color, LIST));
    }
    for (end, glyph) in [(false, " ▲ "), (true, " ▼ ")] {
        let area = pane.scroll_button(end);
        let hover = pointer.is_some_and(|(x, y)| area.contains(x, y));
        let style = if hover {
            bold(pen(BASE, ACCENT))
        } else {
            bold(pen(ACCENT, BAR))
        };
        canvas.fill(area, style);
        if end {
            canvas.line(area.x, area.y, area.w, " ─ ", style);
            canvas.line(area.x, area.bottom(), area.w, glyph, style);
        } else {
            canvas.line(area.x, area.y, area.w, glyph, style);
            canvas.line(area.x, area.bottom(), area.w, " ─ ", style);
        }
    }
}

struct CardStyle<'a> {
    outline: Color,
    heading: Modifier,
    metadata: Modifier,
    selected: bool,
    tags: &'a BTreeMap<String, Tag>,
    tag_updates: Option<&'a BTreeMap<String, Tag>>,
}

fn card_frame(canvas: &mut Canvas<'_, '_>, area: Area, style: &CardStyle<'_>) {
    let mut border = pen(style.outline, LIST);
    if style.selected {
        border = bold(border);
    }
    let rule = "─".repeat((area.w - 2) as usize);
    canvas.line(area.x, area.y, area.w, &format!("╭{rule}╮"), border);
    for y in canvas.rows(Area::new(area.x, area.y + 1, area.w, area.h - 2)) {
        canvas.cell(area.x, y, "│", border);
        canvas.cell(area.right(), y, "│", border);
    }
    canvas.line(area.x, area.bottom(), area.w, &format!("╰{rule}╯"), border);
}

fn draw_card(
    canvas: &mut Canvas<'_, '_>,
    area: Area,
    style: CardStyle<'_>,
    lines: &CardLines,
    input: Option<&Input>,
) {
    card_frame(canvas, area, &style);
    let width = area.w - 2 * CARD_INSET_X;
    let x = area.x + CARD_INSET_X;
    let content_y = area.y + CARD_BORDER;
    let title_indent = lines.title_indent as i32;
    let (title_x, title_width) = (x + title_indent, width - title_indent);
    if title_indent > 0 {
        canvas.cell(x, content_y, PIN, bold(pen(ACCENT, LIST)));
    }
    for y in canvas.rows(Area::new(x, content_y, width, area.h - 2 * CARD_BORDER)) {
        let row = (y - content_y) as usize;
        let heading = pen(TEXT, LIST).add_modifier(style.heading);
        if let Some(input) = input.filter(|_| row == 0) {
            let Some(rect) = canvas.clipped(Area::new(title_x, y, title_width, 1)) else {
                continue;
            };
            let (line, cursor) = input_window(input, usize::from(rect.width));
            if line.is_empty() {
                canvas.line(title_x, y, title_width, "Card title", pen(MUTED, LIST));
            } else {
                canvas.line(title_x, y, title_width, line, heading);
            }
            canvas.cursor(title_x + cursor as i32, y);
        } else if let Some(title) = lines.title.get(row) {
            let tag_width = lines.inline_width() as i32;
            canvas.line(
                title_x,
                y,
                title_width - tag_width - i32::from(tag_width != 0),
                title,
                heading,
            );
            if row == 0 && tag_width > 0 {
                draw_card_tags(
                    canvas,
                    x + width - tag_width,
                    y,
                    &lines.inline_tags,
                    &style,
                    false,
                );
            }
        } else if row + 1 == lines.tag_start() && !lines.tags.is_empty() {
            draw_card_tags(canvas, x, y, &lines.tags[0], &style, true);
        } else if let Some(tags) = row
            .checked_sub(lines.tag_start())
            .and_then(|index| lines.tags.get(index))
        {
            draw_card_tags(canvas, x, y, tags, &style, false);
        } else if let Some(body) = row
            .checked_sub(lines.body_start())
            .and_then(|index| lines.body.get(index))
        {
            canvas.line(
                x,
                y,
                width,
                body,
                pen(MUTED, LIST).add_modifier(style.metadata),
            );
        }
    }
}

fn chip_style(color: Option<Rgb>) -> Style {
    if let Some([r, g, b]) = color {
        let light = u16::from(r) * 3 + u16::from(g) * 6 + u16::from(b) >= 1450;
        let text = if light {
            Color::Rgb(22, 23, 27)
        } else {
            Color::Rgb(228, 228, 230)
        };
        bold(pen(text, rgb([r, g, b])))
    } else {
        bold(pen(TEXT, BAR))
    }
}

fn tag_color(
    name: &str,
    tags: &BTreeMap<String, Tag>,
    updates: Option<&BTreeMap<String, Tag>>,
) -> Option<Rgb> {
    let key = tag_key(name);
    updates
        .and_then(|updates| updates.get(&key))
        .or_else(|| tags.get(&key))
        .and_then(|tag| tag.color)
}

fn draw_card_tags(
    canvas: &mut Canvas<'_, '_>,
    x: i32,
    y: i32,
    tags: &[TagChip],
    style: &CardStyle<'_>,
    cap: bool,
) {
    let mut offset = 0;
    for tag in tags {
        let width = tag.width() as i32;
        let color = tag_color(&tag.name, style.tags, style.tag_updates);
        let chip_style = chip_style(color);
        if cap {
            // The lower half of this row joins the chip, leaving a half-row gap above it.
            let fill = "▄".repeat(width as usize);
            canvas.line(
                x + offset,
                y,
                width,
                &fill,
                pen(chip_style.bg.unwrap_or(BAR), LIST),
            );
        } else {
            let chip = format!("{TAG_PADDING}{}{TAG_PADDING}", tag.text);
            canvas.line(x + offset, y, width, &chip, chip_style);
        }
        offset += width + 1;
    }
}

fn overlay(frame: &mut Frame, app: &App, view: &View, hits: &mut Hits) -> Option<usize> {
    let screen = frame.area();
    let width = (screen.width - 4).min(68);
    let content_width = usize::from(width - 4);
    let overlay = app.overlay.as_ref().unwrap();
    if let Overlay::ListActions { list, row } = overlay {
        draw_list_actions(frame, app, view, hits, *list, *row);
        return None;
    }
    if let Overlay::ListVisibility(picker) = overlay {
        draw_list_visibility(frame, app, hits, picker);
        return None;
    }
    if let Overlay::Commands(row) = overlay {
        draw_commands(frame, app, hits, *row);
        return None;
    }
    let mut scrolled = None;
    let height = match overlay {
        Overlay::Help(_) => help_height(screen.height),
        Overlay::Edit { .. } => (screen.height - 2).min(24),
        Overlay::Settings(_) => 16,
        Overlay::Tags(_) => (screen.height - 2).min(18),
        Overlay::Commands(_) | Overlay::ListVisibility(_) | Overlay::ListActions { .. } => {
            unreachable!()
        }
        Overlay::Boards(_) => {
            (6 + app.workspace.boards.len().min(14) as u16).clamp(8, screen.height - 2)
        }
        Overlay::Archive(_) => {
            (6 + app.board().archive.len().min(14) as u16).clamp(8, screen.height - 2)
        }
        Overlay::Details(_, _) => (screen.height - 2).min(21),
        Overlay::Prompt(_, _) => 8,
    };
    let area = Rect::new(
        (screen.width - width) / 2,
        (screen.height - height) / 2,
        width,
        height,
    );
    let heading = match overlay {
        Overlay::Help(_) => " Keyboard shortcuts ",
        Overlay::Boards(_) => " Boards ",
        Overlay::Archive(_) => " Archive ",
        Overlay::Settings(_) => " Settings ",
        Overlay::Tags(picker) => {
            if picker.color.is_some() {
                " Tag color "
            } else {
                " Card tags "
            }
        }
        Overlay::Commands(_) | Overlay::ListVisibility(_) | Overlay::ListActions { .. } => {
            unreachable!()
        }
        Overlay::Prompt(prompt, _) => {
            return draw_prompt(frame, app, hits, area, prompt.heading(), overlay)
        }
        Overlay::Details(_, _) => " Card details ",
        Overlay::Edit { .. } => " Update card ",
    };
    panel(frame, area, heading);
    let body = Rect::new(area.x + 2, area.y + 2, area.width - 4, area.height - 5);
    match overlay {
        Overlay::Settings(settings) => draw_settings(frame, app, hits, area, settings),
        Overlay::Tags(picker) => draw_tag_picker(frame, app, hits, area, picker),
        Overlay::Help(offset) => {
            scrolled = Some(draw_shortcuts(frame, body, *offset));
            hint(frame, app, area, "↑ ↓ scroll · PgUp / PgDn");
            modal_buttons(
                frame,
                app,
                hits,
                area,
                &[("[ Close · Esc ]", Action::Close)],
            );
        }
        Overlay::Details(card, offset) => {
            let color = status_color(&app.workspace.settings, card.status);
            let mut lines = Vec::new();
            lines.extend(
                wrap_lines(&single(&card.title), content_width)
                    .into_iter()
                    .map(|line| Line::styled(line, bold(pen(TEXT, PANEL)))),
            );
            lines.push(Line::styled(
                format!("▪ {}", card.status.label()),
                pen(color, PANEL),
            ));
            for (label, value) in [
                ("Priority", card.priority.clone()),
                ("Due", card.due.clone()),
            ] {
                if !value.is_empty() {
                    lines.extend(
                        wrap_lines(&format!("{label} · {}", single(&value)), content_width)
                            .into_iter()
                            .map(|line| Line::styled(line, pen(MUTED, PANEL))),
                    );
                }
            }
            let tags = tag_rows(&card.labels, content_width.saturating_sub(7));
            if !tags.is_empty() {
                lines.push(Line::raw(""));
            }
            for row in tags {
                let mut spans = vec![Span::styled("Tags · ", pen(MUTED, PANEL))];
                for tag in row {
                    spans.push(Span::styled(
                        format!("{TAG_PADDING}{}{TAG_PADDING}", tag.text),
                        chip_style(tag_color(&tag.name, &app.workspace.tags, None)),
                    ));
                    spans.push(Span::raw(" "));
                }
                lines.push(Line::from(spans));
            }
            if !card.notes.is_empty() {
                lines.push(Line::raw(""));
                for part in card.notes.lines() {
                    lines.extend(
                        wrap_lines(&single(part), content_width)
                            .into_iter()
                            .map(Line::raw),
                    );
                }
            }
            scrolled = Some(render_scrolled(frame, body, lines, *offset));
            modal_buttons(
                frame,
                app,
                hits,
                area,
                &[
                    ("[ ✎ Update · u ]", Action::Update),
                    ("[ × Esc ]", Action::Close),
                ],
            );
        }
        Overlay::Boards(row) => {
            let titles = app.workspace.boards.iter().map(|board| {
                let current = if board.id == app.workspace.recent {
                    "◆"
                } else {
                    "◇"
                };
                format!("{current}  {}", single(&board.title))
            });
            let (rename, delete) = if body.width >= 36 {
                ("[Rename]", "[Delete]")
            } else {
                ("[r]", "[x]")
            };
            let rename_width = rename.width() as u16;
            let delete_width = delete.width() as u16;
            let titles_area = Rect::new(
                body.x,
                body.y,
                body.width - rename_width - delete_width - 2,
                body.height,
            );
            let shown = menu(
                frame,
                app,
                hits,
                titles_area,
                titles,
                app.workspace.boards.len(),
                *row,
            );
            for (offset, index) in shown.enumerate() {
                let y = body.y + offset as u16;
                button(
                    frame,
                    app,
                    hits,
                    Rect::new(titles_area.right() + 1, y, rename_width, 1),
                    rename,
                    Action::RenameBoard(index),
                );
                button(
                    frame,
                    app,
                    hits,
                    Rect::new(body.right() - delete_width, y, delete_width, 1),
                    delete,
                    Action::DeleteBoard(index),
                );
            }
            let help = app
                .message
                .as_ref()
                .map_or("r Rename  x Delete  z Undo", |(message, _)| {
                    message.as_str()
                });
            hint(frame, app, area, help);
            modal_buttons(
                frame,
                app,
                hits,
                area,
                &[
                    ("[ + New · n ]", Action::NewBoard),
                    ("[ × Esc ]", Action::Close),
                ],
            );
        }
        Overlay::Archive(row) => {
            if app.board().archive.is_empty() {
                text(frame, body, "No archived cards", pen(MUTED, PANEL));
            } else {
                let titles = app.board().archive.iter().rev().map(|entry| {
                    format!(
                        "{}  ·  {}  ·  {}",
                        single(&entry.card.title),
                        entry.card.status.label(),
                        app.board()
                            .list(entry.list_id)
                            .map_or("Original list removed".into(), |i| single(
                                &app.board().lists[i].title
                            ))
                    )
                });
                menu(
                    frame,
                    app,
                    hits,
                    body,
                    titles,
                    app.board().archive.len(),
                    *row,
                );
            }
            modal_buttons(
                frame,
                app,
                hits,
                area,
                &[
                    ("[ ↑ Restore · Enter ]", Action::Save),
                    ("[ × Esc ]", Action::Close),
                ],
            );
        }
        Overlay::Edit {
            fields,
            tags,
            active,
            ..
        } => {
            draw_card_editor(frame, app, hits, area, fields, tags, *active);
        }
        Overlay::Prompt(..)
        | Overlay::Commands(_)
        | Overlay::ListVisibility(_)
        | Overlay::ListActions { .. } => unreachable!(),
    }
    scrolled
}

fn draw_list_actions(
    frame: &mut Frame,
    app: &App,
    view: &View,
    hits: &mut Hits,
    list: Id,
    selected: usize,
) {
    let Some(index) = app.board().list(list) else {
        return;
    };
    let actions = app.list_actions(list);
    let screen = frame.area();
    let width = 27;
    let height = actions.len() as u16 + 2;
    let (x, y) = view
        .pane(list)
        .and_then(|pane| {
            view.clipped(app.pan, pane.actions_button())
                .or_else(|| view.clipped(app.pan, pane.area))
        })
        .map_or((screen.x + 1, view.area.y), |anchor| {
            let x = anchor
                .right()
                .saturating_sub(width)
                .clamp(screen.x + 1, screen.right() - width - 1);
            let y = if anchor.y + height < screen.bottom() {
                anchor.y + 1
            } else {
                anchor.y.saturating_sub(height).max(screen.y)
            };
            (x, y)
        });
    let area = Rect::new(x, y, width, height);
    let title = shorten(
        &single(&app.board().lists[index].title),
        usize::from(width - 4),
    );
    panel(frame, area, &format!(" {title} "));
    // The panel owns its full area, including its border, when it overlaps a list button.
    hits.retain(|(rect, _)| rect.intersection(area).is_empty());
    for (i, (command, label)) in actions.into_iter().enumerate() {
        let rect = Rect::new(area.x + 1, area.y + i as u16 + 1, width - 2, 1);
        let active = i == selected || app.mouse.is_some_and(|point| rect.contains(point));
        let bg = if active { BAR } else { PANEL };
        let color = if matches!(command, ListCommand::Delete) {
            WARNING
        } else if active {
            ACCENT
        } else {
            TEXT
        };
        frame.buffer_mut().set_style(rect, pen(TEXT, bg));
        text(frame, rect, &format!(" {label}"), pen(color, bg));
        hits.push((rect, Action::RunListCommand(command)));
    }
}

fn draw_list_visibility(frame: &mut Frame, app: &App, hits: &mut Hits, picker: &VisibilityPicker) {
    let screen = frame.area();
    let lists = &app.board().lists;
    let width = (screen.width - 2).min(48);
    let height = visibility_height(screen.height, lists.len());
    let area = Rect::new(screen.width - width - 1, 2, width, height);
    panel(
        frame,
        area,
        &format!(" Visible lists · {}/{} ", picker.shown.len(), lists.len()),
    );
    let body = Rect::new(area.x + 2, area.y + 2, width - 4, height - 5);
    if lists.is_empty() {
        text(frame, body, "No lists yet", pen(MUTED, PANEL));
    }
    let page = usize::from(body.height);
    let start = picker
        .row
        .saturating_sub(page - 1)
        .min(lists.len().saturating_sub(page));
    for (index, list) in lists.iter().enumerate().skip(start).take(page) {
        let rect = Rect::new(body.x, body.y + (index - start) as u16, body.width, 1);
        let active = index == picker.row || app.mouse.is_some_and(|point| rect.contains(point));
        let bg = if active { BAR } else { PANEL };
        frame.buffer_mut().set_style(rect, pen(TEXT, bg));
        let shown = picker.shown.contains(&list.id);
        let marker = if shown { "[✓] " } else { "[ ] " };
        let pin = if list.pinned { "⚑ " } else { "" };
        let name = shorten(
            &single(&list.title),
            usize::from(rect.width) - marker.width() - pin.width(),
        );
        frame.render_widget(
            Line::from(vec![
                Span::styled(marker, bold(pen(if shown { ACCENT } else { MUTED }, bg))),
                Span::styled(pin, bold(pen(ACCENT, bg))),
                Span::styled(name, pen(TEXT, bg)),
            ]),
            rect,
        );
        hits.push((rect, Action::VisibilityChoice(index)));
    }
    hint(frame, app, area, "Space toggle · Enter apply");
    modal_buttons(
        frame,
        app,
        hits,
        area,
        &[
            ("[All]", Action::ShowAllLists),
            ("[Only]", Action::ShowOnlyList),
            ("[Apply]", Action::ApplyVisibility),
            ("[Esc]", Action::Close),
        ],
    );
}

fn draw_shortcuts(frame: &mut Frame, body: Rect, offset: usize) -> usize {
    let key_width = (usize::from(body.width) * 2 / 5).clamp(11, 22);
    let action_width = usize::from(body.width) - key_width - 4;
    let heading = bold(pen(ACCENT, BAR));
    let row = |key: &str, action: &str, label: Style, text_style: Style| {
        Line::from(vec![
            Span::styled(format!("{key:<key_width$}"), label),
            Span::styled(" │ ", pen(QUIET, PANEL)),
            Span::styled(action.to_owned(), text_style),
        ])
    };
    let header = Rect::new(body.x, body.y, body.width, 1);
    frame.buffer_mut().set_style(header, pen(TEXT, BAR));
    frame.render_widget(row("Keys", "Action", heading, heading), header);
    let mut lines = Vec::new();
    for (group, shortcuts) in HELP {
        lines.push(Line::styled(*group, bold(pen(ACCENT, PANEL))));
        for (keys, action) in *shortcuts {
            let keys = wrap_lines(keys, key_width);
            let actions = wrap_lines(action, action_width);
            for index in 0..keys.len().max(actions.len()) {
                lines.push(row(
                    keys.get(index).map_or("", String::as_str),
                    actions.get(index).map_or("", String::as_str),
                    bold(pen(TEXT, PANEL)),
                    pen(MUTED, PANEL),
                ));
            }
        }
    }
    render_scrolled(
        frame,
        Rect::new(body.x, body.y + 1, body.width, body.height - 1),
        lines,
        offset,
    )
}

fn draw_tag_picker(frame: &mut Frame, app: &App, hits: &mut Hits, area: Rect, picker: &TagPicker) {
    let x = area.x + 2;
    let width = area.width - 4;
    let row = |offset| Rect::new(x, area.y + offset, width, 1);
    if let Some(color) = &picker.color {
        text(
            frame,
            row(2),
            &shorten(&color.tag.name, usize::from(width)),
            bold(pen(ACCENT, PANEL)),
        );
        text(frame, row(4), "Color hex", pen(MUTED, PANEL));
        field_widget(frame, row(5), &color.input, "#RRGGBB or default", true);
        let preview = Span::styled("  Preview  ", chip_style(color.preview()));
        frame.render_widget(Line::from(preview), row(7));
        text(frame, row(9), "Palette", pen(MUTED, PANEL));
        for (index, color) in app.workspace.settings.palette.into_iter().enumerate() {
            let swatch = Rect::new(x + index as u16 * 4, area.y + 10, 3, 1);
            text(frame, swatch, "   ", chip_style(Some(color)));
            hits.push((swatch, Action::TagSwatch(color)));
        }
        hint(frame, app, area, "Ctrl+R restores default");
        modal_buttons(
            frame,
            app,
            hits,
            area,
            &[("[ Save ]", Action::Save), ("[ Esc ]", Action::Close)],
        );
        return;
    }
    let count = picker.edits.labels.len();
    text(
        frame,
        row(1),
        &format!("{count}/{MAX_TAGS} selected"),
        pen(MUTED, PANEL),
    );
    text(frame, row(2), "Search or type a new tag", pen(MUTED, PANEL));
    field_widget(frame, row(3), &picker.search, "Tag name", true);
    let choices = picker.choices();
    let visible = usize::from(area.height - 8);
    let start = picker
        .row
        .saturating_sub(visible - 1)
        .min(choices.len().saturating_sub(visible));
    for (i, (tag, new)) in choices.iter().enumerate().skip(start).take(visible) {
        let rect = row(5 + (i - start) as u16);
        let selected = picker.selected(&tag.name);
        let marker = if selected {
            "✓ "
        } else if *new {
            "+ "
        } else {
            "  "
        };
        let bg = if i == picker.row || app.mouse.is_some_and(|point| rect.contains(point)) {
            BAR
        } else {
            PANEL
        };
        frame.buffer_mut().set_style(rect, pen(TEXT, bg));
        let label = if *new {
            format!("Create {}", tag.name)
        } else {
            tag.name.clone()
        };
        let spans = vec![
            Span::styled(marker, pen(ACCENT, bg)),
            Span::styled("  ", chip_style(tag.color)),
            Span::styled(
                format!(" {}", shorten(&label, usize::from(width - 5))),
                pen(TEXT, bg),
            ),
        ];
        frame.render_widget(Line::from(spans), rect);
        hits.push((rect, Action::TagChoice(i)));
    }
    hint(frame, app, area, "Enter toggle · Ctrl+K color");
    modal_buttons(
        frame,
        app,
        hits,
        area,
        &[
            ("[Apply]", Action::ApplyTags),
            ("[Color]", Action::ColorTag),
            ("[Esc]", Action::Close),
        ],
    );
}

fn draw_card_editor(
    frame: &mut Frame,
    app: &App,
    hits: &mut Hits,
    area: Rect,
    fields: &[Input; 5],
    tags: &TagEdits,
    active: usize,
) {
    let theme = Theme::new(&app.workspace.settings);
    let left = area.x + 2;
    let width = area.width - 4;
    let notes_height = area.height - 13;
    let tags_row = area.y + 5 + notes_height;
    let left_width = (width - 2) / 2;
    let right = left + left_width + 2;
    let right_width = width - left_width - 2;
    let sections = [
        ("Title", "Card title", Rect::new(left, area.y + 3, width, 1)),
        (
            "Notes",
            "",
            Rect::new(left, area.y + 5, width, notes_height),
        ),
        (
            "Tags",
            "Choose up to 3 tags",
            Rect::new(left, tags_row + 1, width, 1),
        ),
        (
            "Due date",
            "YYYY-MM-DD",
            Rect::new(left, tags_row + 3, left_width, 1),
        ),
        (
            "Priority",
            "low / medium / high",
            Rect::new(right, tags_row + 3, right_width, 1),
        ),
    ];
    for (index, (name, placeholder, rect)) in sections.into_iter().enumerate() {
        let focused = index == active;
        let color = if focused { ACCENT } else { MUTED };
        let label = Rect::new(rect.x, rect.y - 1, rect.width, 1);
        let marker = if focused { "▸ " } else { "  " };
        text(
            frame,
            label,
            &format!("{marker}{name}"),
            pen(color, PANEL).add_modifier(theme.headings),
        );
        if index == 1 {
            draw_notes(frame, rect, &fields[index], focused);
        } else if index == 2 {
            frame.buffer_mut().set_style(rect, pen(TEXT, FIELD));
            let tag_rect = Rect::new(rect.x + 1, rect.y, rect.width - 2, 1);
            if let Some(chips) = tag_rows(&tags.labels, usize::from(tag_rect.width)).first() {
                let spans: Vec<_> = chips
                    .iter()
                    .flat_map(|tag| {
                        let color = tag_color(&tag.name, &app.workspace.tags, Some(&tags.updates));
                        [
                            Span::styled(
                                format!("{TAG_PADDING}{}{TAG_PADDING}", tag.text),
                                chip_style(color),
                            ),
                            Span::raw(" "),
                        ]
                    })
                    .collect();
                frame.render_widget(Line::from(spans), tag_rect);
            } else {
                text(frame, tag_rect, placeholder, pen(MUTED, FIELD));
            }
        } else {
            field_widget(frame, rect, &fields[index], placeholder, focused);
        }
        hits.push((
            Rect::new(label.x, label.y, label.width, rect.height + 1),
            if index == 2 {
                Action::OpenTags
            } else {
                Action::EditField(index)
            },
        ));
    }
    hint(
        frame,
        app,
        area,
        match active {
            1 => "Ctrl+J new line · Tab next",
            2 => "Enter or Ctrl+T picks tags",
            4 => "Low, medium, or high",
            _ => "Tab next · Enter saves",
        },
    );
    modal_buttons(
        frame,
        app,
        hits,
        area,
        &[
            ("[ Save · Ctrl+S ]", Action::SaveEdit),
            ("[ Esc ]", Action::Close),
        ],
    );
}

fn draw_commands(frame: &mut Frame, app: &App, hits: &mut Hits, selected: usize) {
    let width = 25;
    let area = Rect::new(
        frame.area().width - width - 1,
        2,
        width,
        COMMANDS.len() as u16 + 2,
    );
    panel(frame, area, " Menu ");
    let mut legend = None;
    let layout = format!("Layout · {}", app.board().axis.label());
    for (index, (label, key)) in COMMANDS.into_iter().enumerate() {
        let rect = Rect::new(area.x + 1, area.y + index as u16 + 1, area.width - 2, 1);
        let hovering = app.mouse.is_some_and(|position| rect.contains(position));
        let active = index == selected || hovering;
        let background = if active { BAR } else { PANEL };
        frame.buffer_mut().set_style(rect, pen(TEXT, background));
        let label = if key == 'v' { &layout } else { label };
        text(
            frame,
            rect,
            &format!(" {label:<19} {key} "),
            pen(if active { ACCENT } else { TEXT }, background),
        );
        hits.push((rect, Action::Command(index)));
        if key == 'i' && hovering {
            let anchor = if area.x >= 23 {
                Rect::new(area.x - 23, rect.y - 1, 23, 1)
            } else {
                Rect::new(
                    area.x,
                    (area.bottom() - 1).min(frame.area().height - Status::ALL.len() as u16 - 3),
                    area.width,
                    1,
                )
            };
            legend = Some(anchor);
        }
    }
    if let Some(anchor) = legend {
        draw_legend(frame, anchor, &app.workspace.settings);
    }
}

fn draw_settings(
    frame: &mut Frame,
    app: &App,
    hits: &mut Hits,
    area: Rect,
    settings: &SettingsDialog,
) {
    let x = area.x + 2;
    let width = area.width - 4;
    if let Some(picker) = &settings.picker {
        let channels = settings.color();
        let selected = rgb(channels);
        text(
            frame,
            Rect::new(x, area.y + 2, width, 1),
            settings.color_label(),
            bold(pen(selected, PANEL)),
        );
        for (row, label) in ["Red", "Green", "Blue"].into_iter().enumerate() {
            let line = Rect::new(x, area.y + 4 + row as u16, width, 1);
            text(
                frame,
                line,
                label,
                pen(if picker.row == row { ACCENT } else { TEXT }, PANEL),
            );
            slider(frame, hits, line, row, channels[row], 255);
        }
        let field = Rect::new(x, area.y + 8, width, 1);
        text(
            frame,
            field,
            "Hex",
            pen(if picker.row == 3 { ACCENT } else { TEXT }, PANEL),
        );
        let input = Rect::new(x + 8, field.y, width - 8, 1);
        hits.push((input, Action::SettingRow(3)));
        field_widget(frame, input, &picker.hex, "#RRGGBB", picker.row == 3);
        let preview = Rect::new(x, area.y + 10, width, 1);
        frame.render_widget(
            Line::from(vec![
                Span::styled("Preview ", pen(TEXT, PANEL)),
                Span::styled("        ", Style::new().bg(selected)),
                Span::styled("  ╭──╮", pen(selected, Color::Reset)),
            ]),
            preview,
        );
        hint(frame, app, area, "↑↓ fields  ·  ←→ adjust");
        modal_buttons(
            frame,
            app,
            hits,
            area,
            &[
                ("[ Use · Enter ]", Action::Save),
                ("[ Back · Esc ]", Action::Close),
            ],
        );
        return;
    }

    let row_rect = |row: usize| Rect::new(x, area.y + 2 + row as u16, width, 1);
    let preset = row_rect(THEME_ROW);
    text(
        frame,
        preset,
        &format!(" Theme       ‹ {} ›", settings.value.theme.label()),
        pen(
            if settings.row == THEME_ROW {
                ACCENT
            } else {
                TEXT
            },
            PANEL,
        ),
    );
    hits.push((preset, Action::SettingRow(THEME_ROW)));

    let list = row_rect(LIST_BACKGROUND_ROW);
    let list_color = settings.value.list_background();
    draw_color_row(
        frame,
        list,
        "List color",
        list_color,
        settings.row == LIST_BACKGROUND_ROW,
    );
    hits.push((list, Action::SettingRow(LIST_BACKGROUND_ROW)));

    let contrast = row_rect(CONTRAST_ROW);
    text(
        frame,
        contrast,
        "Contrast",
        pen(
            if settings.row == CONTRAST_ROW {
                ACCENT
            } else {
                TEXT
            },
            PANEL,
        ),
    );
    slider(
        frame,
        hits,
        contrast,
        CONTRAST_ROW,
        settings.value.contrast,
        100,
    );
    for (row, label, enabled) in [
        (COMPLETED_ROW, "Completed", settings.value.archive_done),
        (CANCELLED_ROW, "Cancelled", settings.value.archive_cancelled),
    ] {
        let line = row_rect(row);
        let value = if enabled { "Archive" } else { "Keep" };
        text(
            frame,
            line,
            &format!(" {label:<12} [{value}]"),
            pen(if settings.row == row { ACCENT } else { TEXT }, PANEL),
        );
        hits.push((line, Action::SettingRow(row)));
    }
    for (i, status) in Status::ALL.into_iter().enumerate() {
        let row = FIRST_STATUS_ROW + i;
        let line = row_rect(row);
        draw_color_row(
            frame,
            line,
            status.label(),
            settings.value.palette[i],
            settings.row == row,
        );
        hits.push((line, Action::SettingRow(row)));
    }
    hint(frame, app, area, "Enter changes  ·  r resets");
    modal_buttons(
        frame,
        app,
        hits,
        area,
        &[
            ("[ Save · Ctrl+S ]", Action::SaveSettings),
            ("[ Esc ]", Action::Close),
        ],
    );
}

fn draw_color_row(frame: &mut Frame, area: Rect, label: &str, color: Rgb, selected: bool) {
    let [r, g, b] = color;
    frame.render_widget(
        Line::from(vec![
            Span::styled(if selected { "▸ " } else { "  " }, pen(ACCENT, PANEL)),
            Span::styled(format!("{label:<12} "), pen(TEXT, PANEL)),
            Span::styled("  ", Style::new().bg(rgb(color))),
            Span::styled(format!(" #{r:02X}{g:02X}{b:02X}"), pen(MUTED, PANEL)),
        ]),
        area,
    );
}

fn slider(frame: &mut Frame, hits: &mut Hits, line: Rect, row: usize, value: u8, max: u8) {
    let start = line.x + 10;
    let width = line.width - 14;
    let thumb = (u16::from(value) * (width - 1) + u16::from(max) / 2) / u16::from(max);
    for i in 0..width {
        let area = Rect::new(start + i, line.y, 1, 1);
        let selected = thumb == i;
        text(
            frame,
            area,
            if selected { "●" } else { "─" },
            pen(if selected { ACCENT } else { QUIET }, PANEL),
        );
        let setting = (u16::from(max) * i + (width - 1) / 2) / (width - 1);
        hits.push((area, Action::Slider(row, setting as u8)));
    }
    text(
        frame,
        Rect::new(start + width + 1, line.y, 3, 1),
        &format!("{value:>3}"),
        pen(TEXT, PANEL),
    );
}

fn draw_prompt(
    frame: &mut Frame,
    app: &App,
    hits: &mut Hits,
    area: Rect,
    title: &str,
    overlay: &Overlay,
) -> Option<usize> {
    let Overlay::Prompt(prompt, input) = overlay else {
        return None;
    };
    panel(frame, area, &format!(" {title} "));
    let (placeholder, save, instruction) = match prompt {
        Prompt::Search => ("Words in title, notes or tags", "[ ✓ Search · Enter ]", ""),
        Prompt::Export(_) => (
            "Destination path",
            "[ Export · Enter ]",
            "Choose a new file path",
        ),
        _ => ("Name", "[ ✓ Save · Enter ]", ""),
    };
    field_widget(
        frame,
        Rect::new(area.x + 2, area.y + 2, area.width - 4, 1),
        input,
        placeholder,
        true,
    );
    hint(frame, app, area, instruction);
    modal_buttons(
        frame,
        app,
        hits,
        area,
        &[(save, Action::Save), ("[ × Esc ]", Action::Close)],
    );
    None
}

fn panel(frame: &mut Frame, area: Rect, title: &str) {
    frame.render_widget(Clear, area);
    frame.render_widget(
        Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .style(pen(TEXT, PANEL))
            .border_style(pen(QUIET, PANEL))
            .title(Line::styled(title, bold(pen(ACCENT, PANEL)))),
        area,
    );
}

fn hint(frame: &mut Frame, app: &App, area: Rect, default: &str) {
    let (value, color) = match &app.message {
        Some((message, true)) => (message.as_str(), WARNING),
        _ => (default, MUTED),
    };
    let width = area.width - 4;
    text(
        frame,
        Rect::new(area.x + 2, area.bottom() - 3, width, 1),
        &shorten(&single(value), usize::from(width)),
        pen(color, PANEL),
    );
}

fn modal_buttons(
    frame: &mut Frame,
    app: &App,
    hits: &mut Hits,
    area: Rect,
    labels: &[(&str, Action)],
) {
    let mut x = area.x + 2;
    for (label, action) in labels {
        let mut label = *label;
        if area.width < 38 && label.width() > 14 {
            label = match action {
                Action::Close => "[ Esc ]",
                Action::Update => "[ ✎ u ]",
                Action::Save => "[ ✓ Enter ]",
                _ => label,
            };
        }
        let width = label.width() as u16;
        if x + width > area.right() - 1 {
            break;
        }
        button(
            frame,
            app,
            hits,
            Rect::new(x, area.bottom() - 2, width, 1),
            label,
            *action,
        );
        x += width + 1;
    }
}

fn menu(
    frame: &mut Frame,
    app: &App,
    hits: &mut Hits,
    body: Rect,
    titles: impl Iterator<Item = String>,
    count: usize,
    row: usize,
) -> std::ops::Range<usize> {
    let rows = usize::from(body.height);
    let start = row
        .saturating_sub(rows.saturating_sub(1))
        .min(count.saturating_sub(rows));
    for (i, title) in titles.enumerate().skip(start).take(rows) {
        let rect = Rect::new(body.x, body.y + (i - start) as u16, body.width, 1);
        let highlighted = i == row || app.mouse.is_some_and(|position| rect.contains(position));
        let bg = if highlighted { BAR } else { PANEL };
        frame.buffer_mut().set_style(rect, pen(TEXT, bg));
        text(
            frame,
            rect,
            &shorten(&title, usize::from(body.width)),
            pen(if highlighted { ACCENT } else { TEXT }, bg),
        );
        hits.push((rect, Action::Menu(i)));
    }
    start..count.min(start + rows)
}

fn render_scrolled(frame: &mut Frame, area: Rect, lines: Vec<Line<'_>>, offset: usize) -> usize {
    let page = usize::from(area.height);
    let max = lines.len().saturating_sub(page);
    let top = offset.min(max);
    if max > 0 {
        let indicator = match top {
            0 => "↓",
            top if top == max => "↑",
            _ => "↕",
        };
        text(
            frame,
            Rect::new(area.right() - 1, area.bottom(), 1, 1),
            indicator,
            pen(MUTED, PANEL),
        );
    }
    for (i, line) in lines.into_iter().skip(top).take(page).enumerate() {
        frame.render_widget(line, Rect::new(area.x, area.y + i as u16, area.width, 1));
    }
    top
}

fn field_widget(frame: &mut Frame, area: Rect, field: &Input, placeholder: &str, focus: bool) {
    frame.buffer_mut().set_style(area, pen(TEXT, FIELD));
    let width = usize::from(area.width.saturating_sub(2));
    let (line, cursor) = if focus {
        input_window(field, width)
    } else {
        (field.text.as_str(), 0)
    };
    let line = if line.is_empty() { placeholder } else { line };
    text(
        frame,
        Rect::new(area.x + 1, area.y, width as u16, 1),
        &shorten(line, width),
        pen(if field.text.is_empty() { MUTED } else { TEXT }, FIELD),
    );
    if focus {
        frame.set_cursor_position((area.x + 1 + cursor as u16, area.y));
    }
}

fn draw_notes(frame: &mut Frame, area: Rect, field: &Input, focus: bool) {
    frame.buffer_mut().set_style(area, pen(TEXT, FIELD));
    if field.text.is_empty() {
        field_widget(frame, area, field, "Optional notes", focus);
        return;
    }
    let lines: Vec<_> = field.text.split('\n').collect();
    let before = &field.text[..field.cursor];
    let row = before.bytes().filter(|&byte| byte == b'\n').count();
    let col = before.rsplit('\n').next().unwrap_or_default().len();
    let start = if focus {
        row.saturating_sub(usize::from(area.height - 1))
    } else {
        0
    };
    for (i, line) in lines
        .iter()
        .enumerate()
        .skip(start)
        .take(usize::from(area.height))
    {
        let field = Input {
            text: (*line).into(),
            cursor: if i == row { col } else { 0 },
        };
        field_widget(
            frame,
            Rect::new(area.x, area.y + (i - start) as u16, area.width, 1),
            &field,
            "",
            focus && i == row,
        );
    }
}

fn input_window(input: &Input, width: usize) -> (&str, usize) {
    let mut cursor = input.text[..input.cursor].width();
    let mut start = 0;
    for (index, grapheme) in input.text[..input.cursor].grapheme_indices(true) {
        if cursor < width {
            break;
        }
        start = index + grapheme.len();
        cursor = cursor.saturating_sub(grapheme.width());
    }
    (&input.text[start..], cursor)
}

fn clip_left(line: &str, offset: usize) -> String {
    let mut cells = 0;
    for (i, grapheme) in line.grapheme_indices(true) {
        if cells >= offset {
            return line[i..].into();
        }
        cells += grapheme.width();
        if cells > offset {
            return format!(
                "{}{}",
                " ".repeat(cells - offset),
                &line[i + grapheme.len()..]
            );
        }
    }
    String::new()
}

fn text(frame: &mut Frame, area: Rect, value: &str, style: Style) {
    if area.width > 0 && area.height > 0 {
        frame.render_widget(Line::styled(value, style), area);
    }
}

type Shortcut = (&'static str, &'static str);

const HELP: &[(&str, &[Shortcut])] = &[
    (
        "Navigation",
        &[
            ("↑ ↓ ← → / h j k l", "Select a card or list"),
            ("Tab / Shift+Tab", "Next or previous list"),
            ("Alt+arrows", "Focus a neighboring list"),
            ("Ctrl+arrows", "Pan the board"),
            ("Shift+wheel", "Scroll the board sideways"),
            ("Alt+wheel", "Scroll the board vertically"),
            ("Home / g", "First card"),
            ("End / G", "Last card"),
            ("Page Up / Down", "Scroll one page in the list"),
        ],
    ),
    (
        "Cards",
        &[
            ("n", "Add a card inline"),
            ("Enter", "Open card details"),
            ("u / e", "Edit card details"),
            ("r / double-click", "Rename card inline"),
            ("Ctrl+T", "Pick tags while adding or editing"),
            ("Ctrl+K / Ctrl+S", "Color tags / apply tag changes"),
            ("p", "Pin or unpin a card ⚑"),
            ("1 / 2 / 3", "To do / In progress / Done"),
            ("4 / 5", "Halted / Cancelled"),
            ("i", "Toggle the status legend"),
            ("H / L / drag", "Move a card between lists"),
            ("Shift+↑↓ / J K", "Reorder cards in a list"),
            ("Alt+Shift+arrows", "Move card to a neighboring list"),
            ("a / A", "Archive card / open Archive"),
            ("x / Delete", "Delete the selected card"),
        ],
    ),
    (
        "Lists and layout",
        &[
            ("M / right-click", "Open list actions"),
            ("N / E / X", "Add / rename / delete a list"),
            ("{ / } / drag", "Reorder lists"),
            ("v", "Cycle horizontal, vertical, and grid layouts"),
            ("c", "Collapse or expand a list"),
            ("s", "Group lists in horizontal or vertical layout"),
            ("+ / − / drag edge", "Resize adjoining tiles horizontally"),
            ("Drag divider ↕", "Resize adjoining tiles vertically"),
            ("0", "Restore automatic width"),
            ("F / C", "Fit lists to screen / content"),
            ("P", "Pin or unpin a list ⚑"),
            ("V", "Choose visible lists"),
            (
                "Space / o / a",
                "In list picker, toggle / only this / show all",
            ),
            ("Enter", "In list picker, apply visibility"),
        ],
    ),
    (
        "Boards and settings",
        &[
            ("m", "Open the top menu"),
            ("B / b", "Open Boards / rename current board"),
            ("n / r / x", "In Boards, create / rename / delete"),
            ("Enter / z", "In Boards, open / restore deleted board"),
            ("Y / W", "Export Markdown / JSON"),
            ("Comma", "Open theme and archive settings"),
            ("/ / f", "Search cards / cycle status filter"),
            ("z / Z", "Undo / redo"),
            ("? / F1", "Show keyboard shortcuts"),
            ("Esc / q", "Close or clear filters / quit"),
        ],
    ),
];
