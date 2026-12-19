use crate::{
    app::{Action, App, ListCommand, Overlay, Prompt},
    model::{demo, Axis, Board, Store, Workspace},
    ui,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::{
    backend::TestBackend,
    layout::{Position, Rect},
    style::Color,
    Terminal,
};
use std::{
    fs, io,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

fn key(app: &mut App, screen: Rect, code: KeyCode) {
    app.key(KeyEvent::new(code, KeyModifiers::NONE), &app.view(screen));
    app.fit(&app.view(screen));
}

#[test]
fn adding_to_long_list_scrolls_and_cancel_keeps_board_intact() {
    let screen = Rect::new(0, 0, 34, 18);
    let mut app = App::new(demo(), None);
    let id = app.focus.unwrap();
    let old = app.board().clone();
    app.fit(&app.view(screen));
    key(&mut app, screen, KeyCode::Char('n'));
    app.paste("Draft title");
    assert_eq!(app.draft.as_ref().map(|draft| draft.list), Some(id));
    let view = app.view(screen);
    assert_eq!(
        app.lists[&id].top,
        view.stack(id).max_scroll(view.pane(id).unwrap())
    );
    assert_eq!(app.board(), &old);
    key(&mut app, screen, KeyCode::Esc);
    assert!(app.draft.is_none());
    assert_eq!(app.board(), &old);
    key(&mut app, screen, KeyCode::Char('n'));
    app.paste("Added");
    key(&mut app, screen, KeyCode::Enter);
    assert_eq!(app.board().lists[0].cards.last().unwrap().title, "Added");
    assert_eq!(app.lists[&id].row, old.lists[0].cards.len());
}

#[test]
fn pane_borders_share_edges_in_mixed_layout() -> io::Result<()> {
    let mut app = App::new(demo(), None);
    let current = app.workspace.current();
    let lists = &mut app.workspace.boards[current].lists;
    lists[1].stacked = true;
    let mut terminal = Terminal::new(TestBackend::new(100, 32))?;
    let view = app.view(Rect::new(0, 0, 100, 32));
    app.fit(&view);
    let [a, b, c] = [view.panes[0].area, view.panes[1].area, view.panes[2].area];
    assert_eq!(a.bottom(), b.y);
    assert_eq!(a.right(), c.x);
    terminal.draw(|frame| {
        ui::draw(frame, &mut app, &view);
    })?;
    let buf = terminal.backend().buffer();
    let divider = a.right() as u16;
    assert_eq!(view.width, 100);
    assert_eq!(buf.cell((0, view.area.y)).unwrap().symbol(), "╭");
    assert_eq!(buf.cell((divider, view.area.y)).unwrap().symbol(), "┬");
    assert_eq!(
        buf.cell((divider, view.area.y + b.y as u16))
            .unwrap()
            .symbol(),
        "┤"
    );
    app.workspace.boards[current].axis = Axis::Vertical;
    let view = app.view(Rect::new(0, 0, 100, 32));
    assert_eq!(view.panes[0].area.right(), view.panes[1].area.x);
    assert_eq!(view.panes[0].area.bottom(), view.panes[2].area.y);
    Ok(())
}

#[test]
fn legend_appears_on_hover_and_narrow_controls_fit() -> io::Result<()> {
    let mut app = App::new(demo(), None);
    let mut terminal = Terminal::new(TestBackend::new(34, 18))?;
    let view = app.view(Rect::new(0, 0, 34, 18));
    app.fit(&view);
    let screen = Rect::new(0, 0, 34, 18);
    terminal.draw(|frame| {
        let hits = ui::draw(frame, &mut app, &view);
        assert!(hits
            .iter()
            .any(|(_, action)| matches!(action, Action::TopMenu)));
        assert!(hits
            .iter()
            .any(|(_, action)| matches!(action, Action::Help)));
    })?;
    assert!(!format!("{}", terminal.backend()).contains("In progress"));
    key(&mut app, screen, KeyCode::Char('m'));
    terminal.draw(|frame| {
        let hits = ui::draw(frame, &mut app, &view);
        let legend = hits
            .iter()
            .find(|(_, action)| matches!(action, Action::Command(3)))
            .unwrap()
            .0;
        app.mouse = Some(Position::new(legend.x + 1, legend.y));
    })?;
    terminal.draw(|frame| {
        ui::draw(frame, &mut app, &view);
    })?;
    assert!(format!("{}", terminal.backend()).contains("In progress"));
    Ok(())
}

struct Temp(PathBuf);

impl Temp {
    fn new() -> io::Result<Self> {
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "terban-test-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn json_migrates_legacy_cards_and_reopens_the_latest_board() -> io::Result<()> {
    let root = Temp::new()?;
    let legacy = root.0.join("legacy.json");
    fs::write(
        &legacy,
        r#"{
        "title":"Legacy","lists":[
            {"id":1,"title":"Work","width":32,"cards":[{"id":2,"title":"Ship","status":"done","labels":null}]},
            {"id":3,"title":"Custom","width":50,"cards":[]}
        ],
        "archive":null
    }"#,
    )?;
    let path = root.0.join(".terban/boards.json");
    let (store, mut workspace) = Store::open(&path, Some(&legacy))?;
    assert_eq!(workspace.boards[0].lists[0].cards[0].title, "Ship");
    assert_eq!(workspace.boards[0].lists[0].fixed_width, None);
    assert_eq!(workspace.boards[0].lists[1].fixed_width, Some(50));
    assert_eq!(workspace.boards[0].visible_lists().count(), 2);
    assert!(Store::open(&path, None).is_err());
    let recent = workspace.add_board("Personal".into());
    workspace.recent = recent;
    workspace.settings.cycle_theme(1);
    workspace.settings.list_background = Some([46, 40, 35]);
    workspace.boards[0].lists[0].collapsed = true;
    let saved_settings = workspace.settings.clone();
    store.save(&workspace)?;
    drop(store);
    let (_, workspace) = Store::open(&path, Some(&legacy))?;
    assert_eq!(workspace.boards.len(), 2);
    assert_eq!(workspace.settings, saved_settings);
    assert!(workspace.boards[0].lists[0].collapsed);
    assert_eq!(workspace.boards[workspace.current()].title, "Personal");
    assert_eq!(workspace.boards[0].lists[1].fixed_width, Some(50));
    assert!(workspace.boards[workspace.current()].lists.is_empty());
    assert!(!fs::read_to_string(&legacy)?.contains("Personal"));
    Ok(())
}

#[test]
fn board_picker_mouse_actions_target_the_clicked_board_and_persist() -> io::Result<()> {
    let root = Temp::new()?;
    let path = root.0.join("boards.json");
    let (store, _) = Store::open(&path, None)?;
    let mut app = App::new(demo(), Some(store));
    let screen = Rect::new(0, 0, 34, 18);
    let mut terminal = Terminal::new(TestBackend::new(screen.width, screen.height))?;
    let mut click = |app: &mut App, matches: &dyn Fn(Action) -> bool| -> io::Result<()> {
        let view = app.view(screen);
        app.fit(&view);
        let mut hits = Vec::new();
        terminal.draw(|frame| hits = ui::draw(frame, app, &view))?;
        let (rect, _) = hits.iter().find(|(_, action)| matches(*action)).unwrap();
        app.mouse(
            mouse(MouseEventKind::Down(MouseButton::Left), (rect.x, rect.y)),
            &view,
            &hits,
            screen,
        );
        Ok(())
    };

    let original = app.board().clone();
    key(&mut app, screen, KeyCode::Char('B'));
    click(&mut app, &|action| matches!(action, Action::NewBoard))?;
    app.paste("Personal");
    key(&mut app, screen, KeyCode::Enter);
    let personal = app.board().id;
    assert_ne!(personal, original.id);
    assert!(app.board().lists.is_empty());

    key(&mut app, screen, KeyCode::Char('B'));
    click(&mut app, &|action| matches!(action, Action::RenameBoard(0)))?;
    assert!(matches!(
        app.overlay,
        Some(Overlay::Prompt(Prompt::RenameBoard(id), _)) if id == original.id
    ));
    app.key(
        KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        &app.view(screen),
    );
    app.paste("Renamed studio");
    click(&mut app, &|action| matches!(action, Action::Save))?;
    assert_eq!(app.board().id, personal);
    assert_eq!(app.workspace.boards[0].title, "Renamed studio");

    key(&mut app, screen, KeyCode::Char('B'));
    click(&mut app, &|action| matches!(action, Action::DeleteBoard(0)))?;
    assert_eq!(app.workspace.boards.len(), 1);
    assert_eq!(app.board().id, personal);
    key(&mut app, screen, KeyCode::Char('z'));
    assert_eq!(app.workspace.boards[0].lists, original.lists);
    click(&mut app, &|action| matches!(action, Action::Menu(0)))?;
    assert_eq!(app.board().id, original.id);
    key(&mut app, screen, KeyCode::Char('B'));
    click(&mut app, &|action| matches!(action, Action::DeleteBoard(0)))?;
    assert_eq!(app.board().id, personal);
    key(&mut app, screen, KeyCode::Char('z'));
    click(&mut app, &|action| matches!(action, Action::DeleteBoard(1)))?;
    assert_eq!(app.board().id, original.id);
    assert_eq!(app.workspace.boards.len(), 1);

    drop(app);
    let (store, reopened) = Store::open(&path, None)?;
    assert_eq!(reopened.recent, original.id);
    assert_eq!(reopened.boards.len(), 1);
    assert_eq!(reopened.boards[0].title, "Renamed studio");
    assert_eq!(reopened.boards[0].lists, original.lists);

    let mut app = App::new(reopened, Some(store));
    key(&mut app, screen, KeyCode::Char('B'));
    click(&mut app, &|action| matches!(action, Action::DeleteBoard(0)))?;
    assert_eq!(app.workspace.boards.len(), 1);
    assert_ne!(app.board().id, original.id);
    assert!(app.board().lists.is_empty());
    key(&mut app, screen, KeyCode::Char('z'));
    click(&mut app, &|action| matches!(action, Action::Menu(0)))?;
    assert_eq!(app.board().id, original.id);
    assert_eq!(app.board().lists, original.lists);
    Ok(())
}

#[test]
fn fresh_board_has_no_lists() {
    let app = App::new(Workspace::new(Board::new(1, "New".into())), None);
    assert!(app.board().lists.is_empty());
    assert!(app.focus.is_none());
}

#[test]
fn auto_widths_fill_the_terminal_and_overflow_pans() -> io::Result<()> {
    let screen = Rect::new(0, 0, 110, 24);
    let mut app = App::new(demo(), None);
    let view = app.view(screen);
    assert_eq!(view.width, 110);
    assert!(view.horizontal_scroll().is_none());
    let id = app.focus.unwrap();
    key(&mut app, screen, KeyCode::Char('+'));
    let fixed = app.view(screen).pane(id).unwrap().area.w;
    assert_eq!(fixed, view.pane(id).unwrap().area.w + 4);
    assert_eq!(
        app.view(Rect::new(0, 0, 160, 24)).pane(id).unwrap().area.w,
        fixed
    );
    key(&mut app, screen, KeyCode::Char('0'));
    assert_eq!(app.view(screen).width, 110);
    let current = app.workspace.current();
    for number in 1..=3 {
        app.workspace.boards[current].add_list(format!("List {number}"));
    }

    let view = app.view(screen);
    let bar = view.horizontal_scroll().unwrap();
    app.fit(&view);
    let mut terminal = Terminal::new(TestBackend::new(screen.width, screen.height))?;
    let mut hits = Vec::new();
    terminal.draw(|frame| {
        hits = ui::draw(frame, &mut app, &view);
    })?;
    let position = (bar.track.x + 1, bar.track.y);
    app.mouse(
        mouse(MouseEventKind::Down(MouseButton::Left), position),
        &view,
        &hits,
        screen,
    );
    app.mouse(
        mouse(
            MouseEventKind::Drag(MouseButton::Left),
            (bar.track.right(), position.1),
        ),
        &view,
        &hits,
        screen,
    );
    assert_eq!(app.pan.0, view.width - i32::from(screen.width));
    Ok(())
}

#[test]
fn cards_wrap_inside_single_status_borders_without_fill() -> io::Result<()> {
    let mut board = Board::new(1, "Board".into());
    board.add_list("List".into());
    for title in ["短 title", "With more card content"] {
        let id = board.id();
        board.lists[0].cards.push(crate::model::Card {
            id,
            title: title.into(),
            ..Default::default()
        });
    }
    board.lists[0].cards[0].labels = vec!["qa".into(), "ops".into()];
    board.lists[0].cards[1]
        .labels
        .push("release planning notes".into());
    board.lists[0].cards[1].expanded = true;
    board.lists[0].cards[1].status = crate::model::Status::Doing;
    board.lists[0].cards[1].notes =
        "First line\nSecond line with text that wraps on narrow terminals".into();
    let mut app = App::new(Workspace::new(board), None);
    let screen = Rect::new(0, 0, 55, 28);
    let initial = app.view(screen);
    let initially_collapsed = &initial.stack(initial.panes[0].id).items[1];
    assert_eq!(initially_collapsed.lines.tags.len(), 1);
    assert!(initially_collapsed.lines.body.is_empty());
    key(&mut app, screen, KeyCode::Down);
    let view = app.view(screen);
    let pane = view.panes[0];
    let stack = view.stack(pane.id);
    assert_eq!(stack.items[0].height, 3);
    assert_eq!(stack.items[1].height, 9);
    assert!(
        app.view(Rect::new(0, 0, 100, 24)).stack(pane.id).items[1].height < stack.items[1].height
    );
    app.fit(&view);
    let mut terminal = Terminal::new(TestBackend::new(screen.width, screen.height))?;
    let x = pane.body().x as u16;
    let y = pane.body().y as u16 + view.area.y;
    let list_background = Color::Rgb(28, 29, 33);
    terminal.draw(|frame| {
        ui::draw(frame, &mut app, &view);
        let trailing_cell = frame.buffer_mut().cell((x + 3, y + 1)).unwrap();
        assert_eq!(trailing_cell.bg, list_background);
    })?;
    let buf = terminal.backend().buffer();
    let right = pane.body().right() as u16;
    for (position, symbol) in [
        ((x, y), "╭"),
        ((right, y), "╮"),
        ((x, y + 1), "│"),
        ((right, y + 1), "│"),
        ((x, y + 2), "╰"),
        ((right, y + 2), "╯"),
    ] {
        let border = buf.cell(position).unwrap();
        assert_eq!(border.symbol(), symbol);
        assert_eq!(border.fg, Color::Rgb(139, 151, 166));
        assert_eq!(border.bg, list_background);
    }
    assert_eq!(buf.cell((x + 1, y + 1)).unwrap().symbol(), " ");
    let title = buf.cell((x + 2, y + 1)).unwrap();
    assert_eq!(title.symbol(), "短");
    assert_eq!(title.bg, list_background);
    assert_eq!(stack.items[1].start, stack.items[0].end());
    assert_eq!(buf.cell((x - 1, y + 1)).unwrap().symbol(), " ");
    let inline_x = right - 1 - 10;
    let inline = (inline_x..inline_x + 10)
        .map(|column| buf.cell((column, y + 1)).unwrap().symbol())
        .collect::<String>();
    assert_eq!(inline, " qa   ops ");
    assert_eq!(buf.cell((inline_x + 4, y + 1)).unwrap().bg, list_background);
    let tag_y = y + stack.items[1].start as u16 + 3;
    let chip = (x + 2..x + 26)
        .map(|column| {
            let cell = buf.cell((column, tag_y)).unwrap();
            assert_eq!(cell.bg, Color::Rgb(44, 46, 52));
            cell.symbol()
        })
        .collect::<String>();
    assert_eq!(chip, " release planning notes ");
    let cap = buf.cell((x + 2, tag_y - 1)).unwrap();
    assert_eq!(cap.symbol(), "▄");
    assert_eq!(cap.bg, list_background);
    assert_eq!(cap.fg, buf.cell((x + 2, tag_y)).unwrap().bg);
    assert_eq!(buf.cell((x + 2, tag_y - 2)).unwrap().symbol(), "W");
    let margin = buf.cell((x + 3, tag_y + 1)).unwrap();
    assert_eq!(margin.symbol(), " ");
    assert_eq!(margin.bg, list_background);
    assert_eq!(buf.cell((x - 1, y)).unwrap().bg, list_background);
    let bottom = y + stack.items[1].end() as u16;
    let border = buf.cell((x + 2, bottom - 1)).unwrap();
    assert_eq!(border.symbol(), "─");
    assert_eq!(border.fg, Color::Rgb(121, 158, 197));
    assert_eq!(border.bg, list_background);
    assert_eq!(buf.cell((x + 1, bottom)).unwrap().bg, list_background);
    assert_eq!(buf.cell((right + 1, y + 1)).unwrap().bg, list_background);
    assert_eq!(buf.cell((x - 1, tag_y - 2)).unwrap().symbol(), "▾");
    assert_eq!(buf.cell((0, screen.height - 1)).unwrap().bg, Color::Reset);
    assert_eq!(
        buf.cell((screen.width - 1, screen.height - 1))
            .unwrap()
            .symbol(),
        "┘"
    );
    key(&mut app, screen, KeyCode::Up);
    let collapsed = app.view(screen);
    assert_eq!(
        collapsed.stack(pane.id).items[1].height,
        initially_collapsed.height
    );
    terminal.draw(|frame| {
        ui::draw(frame, &mut app, &collapsed);
    })?;
    let buf = terminal.backend().buffer();
    assert_eq!(buf.cell((x + 2, tag_y - 2)).unwrap().symbol(), "W");
    assert_eq!(buf.cell((x + 2, tag_y - 1)).unwrap().symbol(), "▄");
    let chip = (x + 2..x + 26)
        .map(|column| buf.cell((column, tag_y)).unwrap().symbol())
        .collect::<String>();
    assert_eq!(chip, " release planning notes ");
    app.workspace.boards[0].lists[0].cards[1].notes =
        format!("{}Last line", "A scrollable line\n".repeat(24));
    key(&mut app, screen, KeyCode::Down);
    let view = app.view(screen);
    let pane = view.panes[0];
    let bottom = pane.scroll_button(true);
    app.mouse(
        mouse(
            MouseEventKind::Down(MouseButton::Left),
            (bottom.x as u16, view.area.y + bottom.y as u16),
        ),
        &view,
        &Vec::new(),
        screen,
    );
    app.fit(&app.view(screen));
    assert_eq!(
        app.lists[&pane.id].top,
        view.stack(pane.id).max_scroll(pane)
    );
    terminal.draw(|frame| {
        ui::draw(frame, &mut app, &view);
    })?;
    assert!(format!("{}", terminal.backend()).contains("Last line"));
    key(&mut app, screen, KeyCode::Home);
    key(&mut app, screen, KeyCode::End);
    assert_eq!(
        app.lists[&pane.id].top,
        view.stack(pane.id).max_scroll(pane)
    );
    Ok(())
}

#[test]
fn overflowing_card_expands_on_click_and_collapses_when_list_focus_moves() {
    let screen = Rect::new(0, 0, 100, 24);
    let mut workspace = demo();
    let title = "A long card title that needs more than one line";
    workspace.boards[0].lists[0].cards[0].title = "First".into();
    workspace.boards[0].lists[0].cards[1].title = title.into();
    workspace.boards[0].lists[1].cards[0].title = title.into();
    let mut app = App::new(workspace, None);
    let original = app.board().clone();
    let view = app.view(screen);
    app.fit(&view);
    let pane = view.panes[0];
    let other = view.panes[1];
    let compact = &view.stack(pane.id).items[1];
    assert!(compact.lines.title[0].ends_with('…'));
    let card = pane.card(compact.start, compact.height);
    let position = (card.x as u16 + 2, view.area.y + card.y as u16 + 1);
    for kind in [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    ] {
        app.mouse(
            mouse(kind, position),
            &app.view(screen),
            &Vec::new(),
            screen,
        );
        app.fit(&app.view(screen));
    }

    let selected = app.view(screen);
    let expanded = &selected.stack(pane.id).items[1];
    assert_eq!(expanded.lines.title.join(" "), title);
    assert_eq!(expanded.start, compact.start);
    assert!(expanded.height > compact.height);
    assert_eq!(selected.panes[0].area.w, pane.area.w);
    assert_eq!(selected.panes[1].area.w, other.area.w);
    assert!(!selected.stack(other.id).items[0].lines.expanded);

    key(&mut app, screen, KeyCode::Tab);
    let after_tab = app.view(screen);
    assert_eq!(after_tab.stack(pane.id).items[1].height, compact.height);
    assert_eq!(
        after_tab.stack(other.id).items[0].lines.title.join(" "),
        title
    );
    assert_eq!(app.board(), &original);
}

#[test]
fn clipped_tag_wraps_below_the_title_only_while_selected() {
    let screen = Rect::new(0, 0, 100, 24);
    let mut workspace = demo();
    let tag = "packaging and release coordination";
    let cards = &mut workspace.boards[0].lists[0].cards;
    cards[0].title = "First".into();
    cards[1].title = "Second".into();
    cards[1].labels = vec![tag.into()];
    let mut app = App::new(workspace, None);
    let compact = app.view(screen);
    let pane = compact.panes[0];
    let short = &compact.stack(pane.id).items[1];
    assert!(short.lines.tags[0][0].text.ends_with('…'));

    key(&mut app, screen, KeyCode::Down);
    let selected = app.view(screen);
    let stack = selected.stack(pane.id);
    let expanded = &stack.items[1];
    let fragments: Vec<_> = expanded.lines.tags.iter().flatten().collect();
    assert_eq!(expanded.lines.title, ["Second"]);
    assert_eq!(expanded.start, short.start);
    assert!(expanded.height > short.height);
    assert_eq!(stack.items[2].start, expanded.end());
    assert_eq!(selected.panes[0].area.w, pane.area.w);
    assert!(fragments.iter().all(|chip| chip.name == tag));
    assert_eq!(
        fragments
            .iter()
            .map(|chip| chip.text.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        tag
    );

    key(&mut app, screen, KeyCode::Up);
    let collapsed = app.view(screen);
    assert_eq!(collapsed.stack(pane.id).items[1].height, short.height);
}

#[test]
fn double_click_renames_only_the_title_and_keeps_drag_separate() {
    let screen = Rect::new(0, 0, 120, 30);
    let mut app = App::new(demo(), None);
    let view = app.view(screen);
    app.fit(&view);
    let pane = view.panes[0];
    let body = pane.body();
    let position = (body.x as u16 + 2, view.area.y + body.y as u16 + 1);
    let original = app.board().lists[0].cards[0].clone();
    for _ in 0..2 {
        app.mouse(
            mouse(MouseEventKind::Down(MouseButton::Left), position),
            &view,
            &Vec::new(),
            screen,
        );
        app.mouse(
            mouse(MouseEventKind::Up(MouseButton::Left), position),
            &view,
            &Vec::new(),
            screen,
        );
    }
    assert_eq!(app.draft.as_ref().unwrap().card, Some(original.id));
    assert!(app.overlay.is_none());
    app.key(
        KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        &view,
    );
    app.paste("Renamed");
    key(&mut app, screen, KeyCode::Enter);
    let mut expected = original;
    expected.title = "Renamed".into();
    assert_eq!(app.board().lists[0].cards[0], expected);
    assert!(app.draft.is_none());
    let view = app.view(screen);
    app.mouse(
        mouse(MouseEventKind::Down(MouseButton::Left), position),
        &view,
        &Vec::new(),
        screen,
    );
    app.mouse(
        mouse(
            MouseEventKind::Drag(MouseButton::Left),
            (position.0 + 2, position.1),
        ),
        &view,
        &Vec::new(),
        screen,
    );
    app.mouse(
        mouse(
            MouseEventKind::Up(MouseButton::Left),
            (position.0 + 2, position.1),
        ),
        &view,
        &Vec::new(),
        screen,
    );
    assert!(app.draft.is_none());

    let current = app.workspace.current();
    let list = &mut app.workspace.boards[current].lists[0];
    list.cards[0].labels = vec!["A long tag below the title".into()];
    list.cards[1].labels.clear();
    let target = list.cards[1].id;
    let view = app.view(screen);
    let row = view.stack(pane.id).items[1].end() - 1;
    let position = (body.x as u16 + 2, view.area.y + (body.y + row) as u16);
    for click in 0..2 {
        let view = app.view(screen);
        app.fit(&view);
        if click == 1 {
            assert_eq!(view.stack(pane.id).row_at(row), Some(1));
        }
        for kind in [
            MouseEventKind::Down(MouseButton::Left),
            MouseEventKind::Up(MouseButton::Left),
        ] {
            app.mouse(mouse(kind, position), &view, &Vec::new(), screen);
        }
    }
    assert_eq!(app.draft.as_ref().unwrap().card, Some(target));
}

fn mouse(kind: MouseEventKind, (column, row): (u16, u16)) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

#[test]
fn list_actions_target_the_opened_list_and_support_undo() -> io::Result<()> {
    let screen = Rect::new(0, 0, 100, 24);
    let mut app = App::new(demo(), None);
    let first = app.board().lists[0].id;
    let target = app.board().lists[1].id;
    let cards = app.board().lists[1].cards.clone();
    let mut terminal = Terminal::new(TestBackend::new(screen.width, screen.height))?;
    let mut click = |app: &mut App, matches: &dyn Fn(Action) -> bool| -> io::Result<()> {
        let view = app.view(screen);
        app.fit(&view);
        let mut hits = Vec::new();
        terminal.draw(|frame| hits = ui::draw(frame, app, &view))?;
        let (rect, _) = hits.iter().find(|(_, action)| matches(*action)).unwrap();
        app.mouse(
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                (rect.right() - 1, rect.y),
            ),
            &view,
            &hits,
            screen,
        );
        Ok(())
    };
    let open_target = |action| matches!(action, Action::OpenListActions(id) if id == target);

    assert_eq!(app.focus, Some(first));
    click(&mut app, &open_target)?;
    key(&mut app, screen, KeyCode::Enter);
    assert!(
        matches!(app.overlay, Some(Overlay::Prompt(Prompt::RenameList(id), _)) if id == target)
    );
    app.key(
        KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        &app.view(screen),
    );
    app.paste("Ready");
    key(&mut app, screen, KeyCode::Enter);
    assert_eq!(app.board().lists[1].title, "Ready");

    key(&mut app, screen, KeyCode::Char('M'));
    click(&mut app, &|action| {
        matches!(action, Action::RunListCommand(ListCommand::Pin))
    })?;
    assert!(app.board().lists[1].pinned);
    click(&mut app, &open_target)?;
    click(&mut app, &|action| {
        matches!(action, Action::RunListCommand(ListCommand::Collapse))
    })?;
    assert!(app.board().lists[1].collapsed);
    click(&mut app, &open_target)?;
    click(&mut app, &|action| {
        matches!(action, Action::RunListCommand(ListCommand::Collapse))
    })?;
    assert!(!app.board().lists[1].collapsed);
    click(&mut app, &open_target)?;
    click(&mut app, &|action| {
        matches!(action, Action::RunListCommand(ListCommand::Hide))
    })?;
    assert!(app.view(screen).pane(target).is_none());
    key(&mut app, screen, KeyCode::Char('z'));
    assert!(app.view(screen).pane(target).is_some());

    let view = app.view(screen);
    let title = view.pane(target).unwrap().area;
    let position = (
        (title.x + 4 - app.pan.0) as u16,
        view.area.y + (title.y + 1 - app.pan.1) as u16,
    );
    app.mouse(
        mouse(MouseEventKind::Down(MouseButton::Right), position),
        &view,
        &Vec::new(),
        screen,
    );
    click(&mut app, &|action| {
        matches!(action, Action::RunListCommand(ListCommand::Delete))
    })?;
    assert!(app.overlay.is_none());
    assert!(app.board().list(target).is_none());
    key(&mut app, screen, KeyCode::Char('z'));
    let restored = &app.board().lists[1];
    assert_eq!(restored.id, target);
    assert_eq!(restored.title, "Ready");
    assert!(restored.pinned);
    assert_eq!(restored.cards, cards);
    Ok(())
}

#[test]
fn fit_screen_clears_manual_widths_and_balances_lists() {
    let screen = Rect::new(0, 0, 120, 30);
    let mut app = App::new(demo(), None);
    key(&mut app, screen, KeyCode::Char('+'));
    let fixed = app.board().lists[0].fixed_width.unwrap();
    assert!(app.board().resize_layout.is_some());
    key(&mut app, screen, KeyCode::Char('C'));
    assert!(app.board().resize_layout.is_none());
    assert_eq!(app.board().lists[0].fixed_width, Some(fixed));
    assert_eq!(app.view(screen).panes[0].area.w, i32::from(fixed));
    key(&mut app, screen, KeyCode::Char('F'));
    assert!(app.board().resize_layout.is_none());
    assert!(app
        .board()
        .lists
        .iter()
        .all(|list| list.fixed_width.is_none()));
    let view = app.view(screen);
    let widths: Vec<_> = view.panes.iter().map(|pane| pane.area.w).collect();
    assert_eq!(view.width, i32::from(screen.width));
    assert!(widths.iter().max().unwrap() - widths.iter().min().unwrap() <= 1);
}

#[test]
fn stacked_lists_move_the_shared_divider_of_a_spanning_tile() {
    let screen = Rect::new(0, 0, 100, 30);
    let wider = Rect::new(0, 0, 104, 30);
    let mut workspace = demo();
    workspace.boards[0].lists[1].stacked = true;
    let mut app = App::new(workspace, None);
    let view = app.view(screen);
    let [a, b, c] = view.panes[..] else {
        panic!("expected two stacked lists and a neighboring column");
    };
    let auto = app.view(wider);
    let start = (b.resize().x as u16, view.area.y + b.area.y as u16 + 2);
    let end = (start.0 + 8, start.1);

    app.fit(&view);
    app.mouse(
        mouse(MouseEventKind::Down(MouseButton::Left), start),
        &view,
        &Vec::new(),
        screen,
    );
    app.mouse(
        mouse(MouseEventKind::Drag(MouseButton::Left), end),
        &view,
        &Vec::new(),
        screen,
    );
    let preview = app.view(screen);
    assert_eq!(preview.pane(a.id).unwrap().area.w, a.area.w + 8);
    assert_eq!(preview.pane(b.id).unwrap().area.w, b.area.w + 8);
    assert_eq!(preview.pane(c.id).unwrap().area.w, c.area.w - 8);
    assert_eq!(preview.width, i32::from(screen.width));
    assert_eq!(app.board().lists[1].fixed_width, None);
    app.mouse(
        mouse(MouseEventKind::Up(MouseButton::Left), end),
        &preview,
        &Vec::new(),
        screen,
    );
    assert_eq!(app.board().lists[1].fixed_width, Some(b.area.w as u16 + 8));
    assert_eq!(app.board().lists[0].fixed_width, Some(a.area.w as u16 + 8));

    let reflowed = app.view(wider);
    let top = reflowed.pane(a.id).unwrap().area;
    let bottom = reflowed.pane(b.id).unwrap().area;
    let neighbor = reflowed.pane(c.id).unwrap().area;
    assert_eq!(top.w, a.area.w + 8);
    assert_eq!(bottom.w, b.area.w + 8);
    assert_eq!(neighbor.w, c.area.w - 4);
    assert_eq!(top.x, bottom.x);
    assert_eq!(top.bottom(), bottom.y);
    assert_eq!(bottom.right(), neighbor.x);

    key(&mut app, wider, KeyCode::Char('0'));
    assert_eq!(
        app.view(wider).pane(b.id).unwrap().area.w,
        auto.pane(b.id).unwrap().area.w
    );
}

#[test]
fn matching_stacks_move_only_their_shared_divider_segment() {
    let screen = Rect::new(0, 0, 100, 30);
    let mut board = Board::new(1, "Stacks".into());
    for row in 0..4 {
        board.add_list(format!("List {row}"));
    }
    board.lists[1].stacked = true;
    board.lists[3].stacked = true;
    let mut app = App::new(Workspace::new(board), None);
    let initial = app.view(screen);
    let [a, b, c, d] = initial.panes[..] else {
        panic!("expected four tiles")
    };
    key(&mut app, screen, KeyCode::Tab);
    key(&mut app, screen, KeyCode::Char('+'));
    let resized = app.view(screen);
    assert_eq!(resized.pane(a.id).unwrap().area.w, a.area.w);
    assert_eq!(resized.pane(c.id).unwrap().area.x, c.area.x);
    assert_eq!(resized.pane(b.id).unwrap().area.w, b.area.w + 4);
    assert_eq!(resized.pane(d.id).unwrap().area.w, d.area.w - 4);
    assert_eq!(
        resized.pane(b.id).unwrap().area.right(),
        resized.pane(d.id).unwrap().area.x
    );
    assert_eq!(resized.width, i32::from(screen.width));

    // Once the width dividers are staggered, the horizontal divider spans both columns.
    let height_layout = resized.resize_height_layout(a.id, (a.area.h + 2) as u16);
    let vertically_resized = crate::layout::View::new(screen, app.board(), Some(&height_layout));
    for pane in [a, c] {
        assert_eq!(
            vertically_resized.pane(pane.id).unwrap().area.h,
            pane.area.h + 2
        );
    }
    for pane in [b, d] {
        assert_eq!(
            vertically_resized.pane(pane.id).unwrap().area.h,
            pane.area.h - 2
        );
    }
    for pane in &resized.panes {
        assert_eq!(
            vertically_resized.pane(pane.id).unwrap().area.w,
            pane.area.w
        );
    }

    // The right tile's keyboard resize uses its left divider.
    key(&mut app, screen, KeyCode::Tab);
    key(&mut app, screen, KeyCode::Tab);
    key(&mut app, screen, KeyCode::Char('+'));
    let restored = app.view(screen);
    assert_eq!(restored.pane(b.id).unwrap().area.w, b.area.w);
    assert_eq!(restored.pane(d.id).unwrap().area.w, d.area.w);
    for _ in 0..20 {
        key(&mut app, screen, KeyCode::Char('+'));
    }
    let resized = app.view(screen);
    assert_eq!(resized.pane(a.id).unwrap().area.w, a.area.w);
    assert_eq!(
        resized.pane(b.id).unwrap().area.w,
        i32::from(crate::model::MIN_WIDTH)
    );
    assert_eq!(
        resized.pane(b.id).unwrap().area.right(),
        resized.pane(d.id).unwrap().area.x
    );
    assert_eq!(resized.width, i32::from(screen.width));
}

#[test]
fn stacked_height_handle_resizes_adjacent_tiles_and_preserves_widths() -> io::Result<()> {
    let screen = Rect::new(0, 0, 100, 40);
    let root = Temp::new()?;
    let path = root.0.join("boards.json");
    let (store, _) = Store::open(&path, None)?;
    let mut board = Board::new(1, "Stacks".into());
    for index in 0..4 {
        board.add_list(format!("List {index}"));
    }
    board.lists[1].stacked = true;
    board.lists[3].stacked = true;
    let mut app = App::new(Workspace::new(board), Some(store));
    let view = app.view(screen);
    let [a, b, c, d] = view.panes[..] else {
        panic!("expected four tiles")
    };
    app.fit(&view);
    let rail = a.resize_height();
    let start = ((rail.x + rail.w / 2) as u16, view.area.y + rail.y as u16);
    let end = (start.0, start.1 + 4);
    let mut terminal = Terminal::new(TestBackend::new(screen.width, screen.height))?;
    let mut hits = Vec::new();
    terminal.draw(|frame| hits = ui::draw(frame, &mut app, &view))?;
    let buffer = terminal.backend().buffer();
    let height_arrow = buffer.cell((rail.x as u16, start.1)).unwrap();
    let width_rail = a.resize();
    let width_arrow = buffer
        .cell((width_rail.x as u16, view.area.y + width_rail.y as u16 + 1))
        .unwrap();
    assert_eq!(height_arrow.symbol(), "↕");
    assert_eq!(width_arrow.symbol(), "↔");
    assert_eq!(height_arrow.fg, width_arrow.fg);
    assert_eq!(height_arrow.modifier, width_arrow.modifier);
    assert_eq!(buffer.cell(start).unwrap().symbol(), "┈");
    assert_eq!(buffer.cell((start.0, start.1 + 1)).unwrap().symbol(), "─");
    let inactive_rail = c.resize_height();
    let inactive_start = (inactive_rail.x as u16, view.area.y + inactive_rail.y as u16);
    assert_eq!(buffer.cell(inactive_start).unwrap().symbol(), "┈");
    assert!(a.body().bottom() < rail.y);
    app.mouse = Some(Position::new(inactive_start.0, inactive_start.1));
    terminal.draw(|frame| hits = ui::draw(frame, &mut app, &view))?;
    assert_eq!(
        terminal
            .backend()
            .buffer()
            .cell(inactive_start)
            .unwrap()
            .symbol(),
        "↕"
    );
    assert!(!view.can_drag_height(b));

    app.mouse(
        mouse(MouseEventKind::Down(MouseButton::Left), start),
        &view,
        &hits,
        screen,
    );
    app.mouse(
        mouse(MouseEventKind::Drag(MouseButton::Left), end),
        &view,
        &hits,
        screen,
    );
    let preview = app.view(screen);
    assert_eq!(preview.pane(a.id).unwrap().area.h, a.area.h + 4);
    assert_eq!(preview.pane(b.id).unwrap().area.h, b.area.h - 4);
    assert_eq!(preview.pane(c.id).unwrap().area.h, c.area.h);
    assert_eq!(preview.pane(d.id).unwrap().area.h, d.area.h);
    assert!(app.board().resize_layout.is_none());
    app.mouse(
        mouse(MouseEventKind::Up(MouseButton::Left), end),
        &preview,
        &hits,
        screen,
    );
    let saved = app.view(screen);
    assert_eq!(
        saved.pane(a.id).unwrap().area.bottom(),
        saved.pane(b.id).unwrap().area.y
    );
    assert_eq!(saved.height, view.height);
    assert_eq!(saved.width, view.width);

    // Subsequent horizontal adjustments and width resets keep the chosen heights.
    key(&mut app, screen, KeyCode::Char('+'));
    let resized = app.view(screen);
    assert_eq!(resized.pane(a.id).unwrap().area.w, a.area.w + 4);
    assert_eq!(resized.pane(a.id).unwrap().area.h, a.area.h + 4);
    key(&mut app, screen, KeyCode::Char('0'));
    assert_eq!(app.view(screen).pane(b.id).unwrap().area.h, b.area.h - 4);

    drop(app);
    let (store, workspace) = Store::open(&path, None)?;
    let app = App::new(workspace, Some(store));
    let saved = app.view(screen);
    assert_eq!(saved.pane(a.id).unwrap().area.h, a.area.h + 4);
    assert_eq!(saved.pane(b.id).unwrap().area.h, b.area.h - 4);
    let bigger = app.view(Rect::new(0, 0, 100, 48));
    assert_eq!(
        bigger.pane(a.id).unwrap().area.bottom(),
        bigger.pane(b.id).unwrap().area.y
    );
    assert_eq!(bigger.pane(b.id).unwrap().area.bottom(), bigger.height - 1);
    Ok(())
}

#[test]
fn height_dividers_resize_whole_rows_without_changing_columns() {
    let screen = Rect::new(0, 0, 100, 40);
    for axis in [Axis::Vertical, Axis::Grid] {
        let mut board = Board::new(1, "Rows".into());
        for index in 0..4 {
            board.add_list(format!("List {index}"));
        }
        board.axis = axis;
        board.lists[1].stacked = true;
        board.lists[3].stacked = true;
        let mut app = App::new(Workspace::new(board), None);
        key(&mut app, screen, KeyCode::Char('+'));
        let view = app.view(screen);
        let [a, b, c, d] = view.panes[..] else {
            panic!("expected two rows")
        };
        let rail = a.resize_height();
        let start = (
            (rail.x + rail.w / 2) as u16,
            view.area.y + rail.bottom() as u16,
        );
        let end = (start.0, start.1 - 30_u16.min(start.1));
        app.mouse(
            mouse(MouseEventKind::Down(MouseButton::Left), start),
            &view,
            &Vec::new(),
            screen,
        );
        app.mouse(
            mouse(MouseEventKind::Drag(MouseButton::Left), end),
            &view,
            &Vec::new(),
            screen,
        );
        let preview = app.view(screen);
        for pane in [a, b] {
            let pane = preview.pane(pane.id).unwrap();
            assert_eq!(pane.area.h, crate::layout::MIN_LIST_HEIGHT);
            assert!(pane.scroll_button(true).bottom() < pane.resize_height().y);
        }
        for pane in [c, d] {
            assert_eq!(
                preview.pane(pane.id).unwrap().area.y,
                crate::layout::MIN_LIST_HEIGHT - 1
            );
            assert_eq!(
                preview.pane(pane.id).unwrap().area.bottom(),
                view.height - 1
            );
        }
        for pane in [a, b, c, d] {
            assert_eq!(preview.pane(pane.id).unwrap().area.x, pane.area.x);
            assert_eq!(preview.pane(pane.id).unwrap().area.w, pane.area.w);
        }
        app.mouse(
            mouse(MouseEventKind::Up(MouseButton::Left), end),
            &preview,
            &Vec::new(),
            screen,
        );
        assert_eq!(
            app.view(screen).pane(a.id).unwrap().area.h,
            crate::layout::MIN_LIST_HEIGHT
        );
        key(&mut app, screen, KeyCode::Char('z'));
        assert_eq!(app.view(screen).pane(a.id).unwrap().area.h, a.area.h);
    }
}

#[test]
fn mixed_height_stacks_tile_the_entire_scrollable_board() {
    let screen = Rect::new(0, 0, 100, 24);
    let mut board = Board::new(1, "Mixed".into());
    for row in 0..6 {
        board.add_list(format!("List {row}"));
    }
    for index in [2, 4, 5] {
        board.lists[index].stacked = true;
    }
    let mut app = App::new(Workspace::new(board), None);
    let check = |app: &App| {
        let view = app.view(screen);
        assert!(view.height > i32::from(view.area.height));
        for y in 0..view.height {
            for x in 0..view.width {
                assert!(
                    view.panes.iter().any(|pane| pane.area.contains(x, y)),
                    "gap at ({x}, {y})"
                );
                assert!(
                    view.panes
                        .iter()
                        .filter(|pane| {
                            x > pane.area.x
                                && x < pane.area.right()
                                && y > pane.area.y
                                && y < pane.area.bottom()
                        })
                        .count()
                        <= 1,
                    "overlap at ({x}, {y})"
                );
            }
        }
    };
    check(&app);
    key(&mut app, screen, KeyCode::Tab);
    key(&mut app, screen, KeyCode::Char('+'));
    check(&app);
    key(&mut app, screen, KeyCode::Char('c'));
    check(&app);
}

#[test]
fn grid_rows_resize_adjoining_tiles_independently() {
    let screen = Rect::new(0, 0, 100, 30);
    let mut board = Board::new(1, "Grid".into());
    for index in 1..=5 {
        board.add_list(format!("List {index}"));
    }
    let mut app = App::new(Workspace::new(board), None);
    for axis in [Axis::Vertical, Axis::Grid] {
        key(&mut app, screen, KeyCode::Char('v'));
        assert_eq!(app.board().axis, axis);
    }
    let view = app.view(screen);
    let [a, b, c, d, e] = view.panes[..] else {
        panic!("expected two grid rows");
    };
    assert_eq!(view.width, 100);
    assert_eq!(a.area.right(), b.area.x);
    assert_eq!(b.area.right(), c.area.x);
    assert_eq!(a.area.bottom(), d.area.y);
    assert_eq!(a.area.x, d.area.x);
    assert_eq!(d.area.right(), e.area.x);
    assert_eq!(e.area.right(), i32::from(screen.width) - 1);
    assert_eq!(view.adjacent(a.id, 0, 1), Some(d.id));

    key(&mut app, screen, KeyCode::Char('+'));
    let resized = app.view(screen);
    assert_eq!(resized.pane(a.id).unwrap().area.w, a.area.w + 4);
    assert_eq!(resized.pane(d.id).unwrap().area.w, d.area.w);
    assert_eq!(resized.pane(b.id).unwrap().area.x, b.area.x + 4);
    assert_eq!(resized.pane(b.id).unwrap().area.w, b.area.w - 4);
    assert_eq!(resized.pane(c.id).unwrap().area.x, c.area.x);
    assert_eq!(resized.pane(e.id).unwrap().area.x, e.area.x);
    assert!(resized.horizontal_scroll().is_none());

    for _ in 0..3 {
        key(&mut app, screen, KeyCode::Tab);
    }
    assert_eq!(app.focus, Some(d.id));
    key(&mut app, screen, KeyCode::Char('-'));
    let resized = app.view(screen);
    assert_eq!(resized.pane(d.id).unwrap().area.w, d.area.w - 4);
    assert_eq!(resized.pane(a.id).unwrap().area.w, a.area.w + 4);
    key(&mut app, screen, KeyCode::Char('0'));
    assert_eq!(app.board().lists[3].fixed_width, None);
    assert_eq!(app.view(screen).pane(a.id).unwrap().area.w, a.area.w + 4);
    assert_eq!(app.view(screen).pane(b.id).unwrap().area.w, b.area.w - 4);
    key(&mut app, screen, KeyCode::BackTab);
    key(&mut app, screen, KeyCode::BackTab);
    key(&mut app, screen, KeyCode::BackTab);
    assert_eq!(app.focus, Some(a.id));
    key(&mut app, screen, KeyCode::Char('0'));
    assert_eq!(app.view(screen).width, 100);
    let narrow = app.view(Rect::new(0, 0, 34, 18));
    assert!(narrow.panes.iter().all(|pane| pane.area.x == 0));
    assert!(narrow.clamp((0, 100)).1 > 0);

    // Older workspaces may have a manually widened row. Other rows tile the same scrollable width.
    let current = app.workspace.current();
    app.workspace.boards[current].lists[0].fixed_width = Some(100);
    app.workspace.boards[current].resize_layout = None;
    let overflow = app.view(screen);
    assert!(overflow.horizontal_scroll().is_some());
    assert_eq!(
        overflow.pane(c.id).unwrap().area.right(),
        overflow.width - 1
    );
    assert_eq!(
        overflow.pane(e.id).unwrap().area.right(),
        overflow.width - 1
    );
}

#[test]
fn list_picker_filters_by_board_and_saves_the_selection() -> io::Result<()> {
    let root = Temp::new()?;
    let path = root.0.join("boards.json");
    let (store, _) = Store::open(&path, None)?;
    let mut workspace = demo();
    let other = workspace.add_board("Other".into());
    workspace
        .boards
        .iter_mut()
        .find(|board| board.id == other)
        .unwrap()
        .add_list("Always visible".into());
    let mut app = App::new(workspace, Some(store));
    let screen = Rect::new(0, 0, 34, 18);
    let first = app.board().lists[0].id;
    let second = app.board().lists[1].id;
    let third = app.board().lists[2].id;
    let mut terminal = Terminal::new(TestBackend::new(screen.width, screen.height))?;
    let click = |app: &mut App,
                 terminal: &mut Terminal<TestBackend>,
                 matching: fn(Action) -> bool|
     -> io::Result<()> {
        let view = app.view(screen);
        app.fit(&view);
        let mut hits = Vec::new();
        terminal.draw(|frame| hits = ui::draw(frame, app, &view))?;
        let (target, _) = hits.iter().find(|(_, action)| matching(*action)).unwrap();
        app.mouse(
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                (target.x, target.y),
            ),
            &view,
            &hits,
            screen,
        );
        Ok(())
    };
    click(&mut app, &mut terminal, |action| {
        matches!(action, Action::ListVisibility)
    })?;
    click(&mut app, &mut terminal, |action| {
        matches!(action, Action::VisibilityChoice(1))
    })?;
    assert_eq!(app.view(screen).panes.len(), 3);
    click(&mut app, &mut terminal, |action| {
        matches!(action, Action::ApplyVisibility)
    })?;
    let view = app.view(screen);
    assert_eq!(
        view.panes.iter().map(|pane| pane.id).collect::<Vec<_>>(),
        [first, third]
    );
    key(&mut app, screen, KeyCode::Tab);
    assert_eq!(app.focus, Some(third));
    key(&mut app, screen, KeyCode::Char('V'));
    key(&mut app, screen, KeyCode::Char('o'));
    key(&mut app, screen, KeyCode::Esc);
    assert_eq!(app.view(screen).panes.len(), 2);
    key(&mut app, screen, KeyCode::Char('V'));
    key(&mut app, screen, KeyCode::Char('o'));
    key(&mut app, screen, KeyCode::Enter);
    assert_eq!(app.view(screen).panes[0].id, third);
    key(&mut app, screen, KeyCode::Char('V'));
    key(&mut app, screen, KeyCode::Char(' '));
    key(&mut app, screen, KeyCode::Enter);
    assert!(app.view(screen).panes.is_empty());
    assert_eq!(app.focus, None);
    key(&mut app, screen, KeyCode::Char('z'));
    assert_eq!(app.view(screen).panes[0].id, third);
    key(&mut app, screen, KeyCode::Char('v'));
    key(&mut app, screen, KeyCode::Char('v'));
    assert_eq!(app.board().lists[1].id, second);
    drop(app);

    let (store, workspace) = Store::open(&path, None)?;
    let mut app = App::new(workspace, Some(store));
    assert_eq!(app.focus, Some(third));
    assert_eq!(app.board().axis, Axis::Grid);
    let other_board = app
        .workspace
        .boards
        .iter()
        .find(|board| board.id == other)
        .unwrap();
    assert_eq!(other_board.visible_lists().count(), 1);
    key(&mut app, screen, KeyCode::Char('V'));
    key(&mut app, screen, KeyCode::Char('a'));
    key(&mut app, screen, KeyCode::Enter);
    assert_eq!(app.view(screen).panes.len(), 3);
    Ok(())
}

#[test]
fn help_aligns_shortcuts_and_pins_use_the_same_marker() -> io::Result<()> {
    let screen = Rect::new(0, 0, 80, 26);
    let mut terminal = Terminal::new(TestBackend::new(screen.width, screen.height))?;
    let mut app = App::new(demo(), None);
    key(&mut app, screen, KeyCode::Char('p'));
    key(&mut app, screen, KeyCode::Char('P'));
    let view = app.view(screen);
    let pane = view.panes[0];
    terminal.draw(|frame| {
        ui::draw(frame, &mut app, &view);
    })?;
    let buf = terminal.backend().buffer();
    let title_y = view.area.y + pane.area.y as u16 + 1;
    let card = pane.card(0, view.stack(pane.id).items[0].height);
    assert_eq!(
        buf.cell((pane.area.x as u16 + 2, title_y))
            .unwrap()
            .symbol(),
        "⚑"
    );
    let (x, y) = (card.x as u16 + 2, view.area.y + card.y as u16 + 1);
    let prefix = (x..x + 3)
        .map(|x| buf.cell((x, y)).unwrap().symbol())
        .collect::<String>();
    assert_eq!(prefix, "⚑ O");

    key(&mut app, screen, KeyCode::Char('c'));
    let view = app.view(screen);
    terminal.draw(|frame| {
        ui::draw(frame, &mut app, &view);
    })?;
    let buf = terminal.backend().buffer();
    let x = pane.area.x as u16 + 1;
    let bookmark = (x..x + 3)
        .map(|x| buf.cell((x, title_y + 1)).unwrap().symbol())
        .collect::<String>();
    assert_eq!(bookmark, "⚑ B");

    key(&mut app, screen, KeyCode::Char('V'));
    let view = app.view(screen);
    let mut hits = Vec::new();
    terminal.draw(|frame| hits = ui::draw(frame, &mut app, &view))?;
    let (row, _) = hits
        .iter()
        .find(|(_, action)| matches!(action, Action::VisibilityChoice(0)))
        .unwrap();
    let buf = terminal.backend().buffer();
    let choice = (row.x..row.x + 7)
        .map(|x| buf.cell((x, row.y)).unwrap().symbol())
        .collect::<String>();
    assert_eq!(choice, "[✓] ⚑ B");
    key(&mut app, screen, KeyCode::Esc);

    for screen in [screen, Rect::new(0, 0, 34, 18)] {
        let mut terminal = Terminal::new(TestBackend::new(screen.width, screen.height))?;
        key(&mut app, screen, KeyCode::Char('?'));
        let view = app.view(screen);
        terminal.draw(|frame| {
            ui::draw(frame, &mut app, &view);
        })?;
        let buf = terminal.backend().buffer();
        let header = (0..screen.height)
            .map(|y| {
                (0..screen.width)
                    .map(|x| buf.cell((x, y)).unwrap().symbol())
                    .collect::<String>()
            })
            .find(|row| row.contains("Keys") && row.contains("Action"));
        assert!(header.is_some_and(|row| row.contains('│')));
        key(&mut app, screen, KeyCode::Esc);
    }
    Ok(())
}

#[test]
fn automatic_archive_transition_preserves_undo() {
    let screen = Rect::new(0, 0, 100, 30);
    let mut app = App::new(demo(), None);
    app.workspace.settings.archive_done = true;
    app.filter = Some(crate::model::Status::Todo);
    let before = app.board().lists[0].cards.len();
    key(&mut app, screen, KeyCode::Char('3'));
    assert_eq!(app.board().lists[0].cards.len(), before);
    assert_eq!(
        app.board().lists[0].cards[0].status,
        crate::model::Status::Done
    );
    let view = app.view(screen);
    let first = app.board().lists[0].id;
    assert_eq!(view.stack(first).items[0].index, Some(0));
    assert!(!app.finish_archive(false));
    assert!(app.finish_archive(true));
    assert_eq!(app.board().lists[0].cards.len(), before - 1);
    key(&mut app, screen, KeyCode::Char('z'));
    assert_eq!(app.board().lists[0].cards.len(), before);
}

#[test]
fn cards_keep_all_tags_visible_in_both_modes() {
    use crate::{layout::CardLines, model::Card};
    let mut card = Card {
        title: "A card with a title long enough to wrap".into(),
        notes: "Only shown when expanded".into(),
        labels: vec![
            "ops".into(),
            "qa".into(),
            "ui".into(),
            "old fourth label".into(),
        ],
        ..Card::default()
    };
    for selected in [false, true] {
        let wide = CardLines::new(&card, 90, selected, false);
        assert_eq!(wide.inline_tags.len(), 4);
        assert_eq!(wide.title, [card.title.as_str()]);
        assert!(wide.tags.is_empty());

        let narrow = CardLines::new(&card, 30, selected, false);
        assert!(narrow.inline_tags.is_empty());
        assert_eq!(narrow.title.len() > 1, selected);
        let labels: Vec<_> = narrow
            .tags
            .iter()
            .flatten()
            .map(|chip| &chip.name)
            .collect();
        assert_eq!(labels, card.labels.iter().collect::<Vec<_>>());
        assert!(narrow.tags.len() > 1);
        if selected {
            assert_eq!(narrow.body, ["Only shown when expanded"]);
        } else {
            assert!(narrow.body.is_empty());
        }
    }

    card.labels.truncate(3);
    card.notes.clear();
    card.title = "Fits".into();
    let exact_fit = CardLines::new(&card, 20, true, false);
    assert_eq!(exact_fit.inline_tags.len(), 3);
    assert!(exact_fit.tags.is_empty());
    let just_under = CardLines::new(&card, 19, true, false);
    assert!(just_under.inline_tags.is_empty());
    assert_eq!(just_under.tags[0].len(), 3);
    assert!(!just_under.expandable && !just_under.expanded);

    card.pinned = true;
    let pinned = CardLines::new(&card, 20, true, false);
    assert_eq!(pinned.title, ["Fits"]);
    assert!(pinned.inline_tags.is_empty());
    assert_eq!(pinned.tags[0].len(), 3);
}

#[test]
fn pinned_entries_keep_their_slots_during_reordering() {
    let mut board = demo().boards.remove(0);
    let original_cards: Vec<_> = board.lists[0].cards.iter().map(|card| card.id).collect();
    board.lists[0].cards[0].pinned = true;
    board.lists[0].cards[1].pinned = true;
    assert!(!board.move_card(0, 0, 0, 3));
    assert!(!board.move_card(0, 2, 0, 0));
    assert!(board.move_card(0, 0, 0, 2));
    let cards: Vec<_> = board.lists[0].cards.iter().map(|card| card.id).collect();
    assert_eq!(
        cards,
        [original_cards[1], original_cards[0], original_cards[2]]
    );

    let original_lists: Vec<_> = board.lists.iter().map(|list| list.id).collect();
    board.lists[1].pinned = true;
    assert!(!board.move_list(1, 2));
    assert!(board.move_list(0, 2));
    let lists: Vec<_> = board.lists.iter().map(|list| list.id).collect();
    assert_eq!(
        lists,
        [original_lists[2], original_lists[1], original_lists[0]]
    );
}

#[test]
fn pinning_moves_cards_to_the_top_and_keeps_selection() {
    let screen = Rect::new(0, 0, 100, 30);
    let mut app = App::new(demo(), None);
    let ids: Vec<_> = app.board().lists[0]
        .cards
        .iter()
        .map(|card| card.id)
        .collect();
    key(&mut app, screen, KeyCode::Down);
    key(&mut app, screen, KeyCode::Char('p'));
    assert_eq!(app.board().lists[0].cards[0].id, ids[1]);
    key(&mut app, screen, KeyCode::Char('p'));
    assert!(!app.board().lists[0].cards[0].pinned);
    key(&mut app, screen, KeyCode::Down);
    key(&mut app, screen, KeyCode::Char('p'));
    key(&mut app, screen, KeyCode::Down);
    key(&mut app, screen, KeyCode::Char('p'));
    assert_eq!(
        app.board().lists[0]
            .cards
            .iter()
            .map(|card| card.id)
            .collect::<Vec<_>>(),
        [ids[0], ids[1], ids[2]]
    );
    key(&mut app, screen, KeyCode::Char('K'));
    assert_eq!(
        app.board().lists[0]
            .cards
            .iter()
            .map(|card| card.id)
            .collect::<Vec<_>>(),
        [ids[1], ids[0], ids[2]]
    );
}
