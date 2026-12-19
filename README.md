# Terban

Terminal Kanban boards with keyboard and mouse controls.

## Usage

Download the [latest Debian package](https://github.com/Akshat-Sabharwal/terban/releases/latest) and install it on amd64 Linux with glibc 2.39 or newer.

```sh
sudo apt install ./terban_0.2.0_amd64.deb
terban
terban --file /path/to/boards.json
```

Build from source with a recent stable Rust toolchain on Linux or macOS.

```sh
cargo run --release
```

Terban saves automatically to `~/.terban/boards.json`. Use a true-color terminal of at least 34 × 18 cells. Existing Kanban data is imported on first launch.

## Controls

| Action | Keyboard or mouse |
| --- | --- |
| Boards | `B`, then `n` create, `Enter` open, `r` rename, `x` delete, `z` restore |
| Lists | `N` add, `E` rename, `X` delete, `M` actions, `c` collapse |
| Cards | `n` add, `r` rename, `u` edit, `x` delete, `Enter` details |
| Select | Arrow keys, `h j k l`, `Tab`, or click |
| Move | Drag cards or list headers, `H` / `L` move cards, `J` / `K` reorder |
| Resize | Drag shared rails, `+` / `-` adjust width, `0` reset width |
| Layout | `v` cycle, `s` group, `V` choose visible lists, `F` / `C` fit screen / content |
| Status | `1` to do, `2` in progress, `3` done, `4` halted, `5` cancelled |
| Tags | `Ctrl+T` choose, `Ctrl+K` color, `Ctrl+S` apply |
| Pin and archive | `p` card, `P` list, `a` archive card, `A` open archive |
| Search and history | `/` search, `f` filter, `z` / `Z` undo / redo |
| Pan | `Ctrl+arrows`, Shift+wheel horizontally, Alt+wheel vertically |
| Export | `Y` Markdown, `W` JSON |
| Other | `,` settings, `?` / `F1` help, `q` quit |

## Features

- Multiple boards, lists, cards, and archives.
- Tiled horizontal, vertical, and grid layouts with draggable shared dividers.
- Selected cards expand vertically to show their contents.
- Status colors, tags, priorities, due dates, pins, and themes.
- Search, filtering, undo, redo, and optional automatic archiving.
- Markdown and JSON export.
