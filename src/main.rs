mod app;
mod export;
mod layout;
mod model;
mod ui;

use app::{App, Hits};
use crossterm::{
    cursor::Show,
    event::{
        self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
        Event, KeyCode, KeyEventKind, KeyModifiers, MouseEventKind,
    },
    execute,
    style::force_color_output,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, layout::Rect, Terminal};
use std::{env, ffi::OsString, io, path::PathBuf, process::ExitCode, time::Duration};

struct Screen;

impl Screen {
    fn enter() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        let screen = Self;
        execute!(
            io::stdout(),
            EnterAlternateScreen,
            EnableMouseCapture,
            EnableBracketedPaste
        )?;
        Ok(screen)
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let _ = execute!(
            io::stdout(),
            DisableBracketedPaste,
            DisableMouseCapture,
            LeaveAlternateScreen,
            Show
        );
        let _ = terminal::disable_raw_mode();
    }
}

enum Mode {
    File(PathBuf),
    Default,
    Help,
    Version,
}

fn args() -> io::Result<Mode> {
    let argv: Vec<OsString> = env::args_os().skip(1).collect();
    let mode = match argv.as_slice() {
        [] => Mode::Default,
        [flag] if flag == "--help" || flag == "-h" => Mode::Help,
        [flag] if flag == "--version" || flag == "-V" => Mode::Version,
        [flag, path] if flag == "--file" => Mode::File(PathBuf::from(path)),
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "usage: terban [--file PATH | --help]",
            ))
        }
    };
    Ok(mode)
}

fn run() -> io::Result<()> {
    let (store, workspace) = match args()? {
        Mode::Help => {
            println!(
                "Terban {}

Usage: terban [--file PATH]
  --file PATH  Save to PATH instead of ~/.terban/boards.json",
                env!("CARGO_PKG_VERSION")
            );
            return Ok(());
        }
        Mode::Version => {
            println!("terban {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Mode::File(path) => {
            let (store, workspace) = model::Store::open(&path, None)?;
            (Some(store), workspace)
        }
        Mode::Default => {
            let (path, legacy) = model::default_paths()?;
            let (store, workspace) = model::Store::open(&path, Some(&legacy))?;
            (Some(store), workspace)
        }
    };

    // Preserve the board palette in terminals supporting true color.
    force_color_output(true);
    let _screen = Screen::enter()?;
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    let mut app = App::new(workspace, store);
    let mut redraw = true;
    let mut hits = Hits::new();
    let mut screen = Rect::default();
    let mut view = app.view(screen);
    while !app.quit {
        if redraw {
            terminal.draw(|frame| {
                screen = frame.area();
                view = app.view(screen);
                app.fit(&view);
                hits = ui::draw(frame, &mut app, &view);
            })?;
            redraw = false;
        }
        if event::poll(Duration::from_millis(110))? {
            let event = event::read()?;
            let interacts = matches!(&event, Event::Key(_) | Event::Paste(_))
                || matches!(&event, Event::Mouse(mouse) if !matches!(mouse.kind, MouseEventKind::Moved));
            if interacts && app.finish_archive(true) {
                view = app.view(screen);
                app.fit(&view);
                redraw = true;
            }
            match event {
                Event::Key(key)
                    if matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) =>
                {
                    if screen.width >= layout::MIN_TERMINAL.0
                        && screen.height >= layout::MIN_TERMINAL.1
                    {
                        app.key(key, &view);
                    } else if (key.code == KeyCode::Char('c')
                        && key.modifiers.contains(KeyModifiers::CONTROL))
                        || (key.code == KeyCode::Char('q')
                            && app.draft.is_none()
                            && app.overlay.is_none())
                    {
                        app.quit = true;
                    }
                    redraw = true;
                }
                Event::Mouse(event) => {
                    app.mouse(event, &view, &hits, screen);
                    redraw = true;
                }
                Event::Resize(_, _) => {
                    app.resized();
                    redraw = true;
                }
                Event::Paste(text) => {
                    app.paste(&text);
                    redraw = true;
                }
                _ => {}
            }
        } else if app.tick(&view) {
            redraw = true;
        }
        redraw |= app.finish_archive(false);
    }
    app.finish_archive(true);
    Ok(())
}

fn main() -> ExitCode {
    if let Err(err) = run() {
        eprintln!("terban: {err}");
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests;
