# Terban

A Rust terminal Kanban board with multiple boards, adjustable list widths, and mouse and keyboard controls.

## Run

Use a recent stable Rust toolchain on Linux or macOS. A true-color terminal and at least 34 columns by 18 rows give you the intended layout and status colors.

```sh
cargo run
cargo run -- --file /path/to/boards.json
```

Terban autosaves to `~/.terban/boards.json` and reopens the last board you used. Each new board starts with zero lists. On first launch Terban copies existing board data from `$XDG_DATA_HOME/kanban/board.json` or `~/.local/share/kanban/board.json` into the new workspace.

## Board controls

| Action | Mouse | Keyboard |
| --- | --- | --- |
| Create or switch boards | **Menu → Boards** | `B`, then `n` to create or `Enter` to open |
| Add a list | **Menu → New list** | `N` |
| Open list actions | Click **⋯** or right-click the list header or bookmark | `M`, then select an action with the arrow keys and `Enter` |
| Rename or delete a list | **⋯ → Rename list** or **⋯ → Delete list** | `E` or `X` |
| Add a card | **[+]** on the list or **Create** in the footer | `n`, type the title, then `Enter` to save or `Esc` to cancel |
| Rename a card inline | Double-click a card | `r`, then `Enter` to save or `Esc` to cancel |
| Choose or color tags | **Tags** when creating or editing | `Ctrl+T` to pick, `Ctrl+K` to color, `Ctrl+S` to apply |
| Select and expand a card | Click the card | `↑` / `↓` or `k` / `j` |
| Pin or unpin an item (⚑) | **⋯ → Pin list** or **⋯ → Unpin list** | `p` for the selected card, `P` for the selected list |
| Update or delete a card | **Update** or **Delete** in the footer | `u` or `e` to update, `x` or `Delete` to delete |
| Set card status | Hover over **Status legend** in the menu | `i` opens the legend. `1` To do, `2` In progress, `3` Done, `4` Halted, `5` Cancelled |
| Move cards or lists | Drag a card or a list header | `H` / `L` move between lists, `J` / `K` reorder cards, `{` / `}` reorder lists |
| Resize the selected list | Drag anywhere along its right edge | `+` / `-` to resize, `0` for automatic width |
| Set automatic list sizing | **Menu → Fit screen** or **Menu → Fit content** | `F` / `C` |
| Collapse or expand a list | Click **‹** or its bookmark | `c` |
| Cycle horizontal, vertical, and grid layouts | **Menu → Layout** | `v` |
| Show or hide lists | **Lists** in the top bar | `V`, then `Space` to toggle, `o` for only this list, `a` for all lists, or `Enter` to apply |
| Group with the preceding list | | `s` in horizontal or vertical layout |
| First or last card | **▲** or **▼** on the list scrollbar | `Home` / `g` or `End` / `G` |
| Scroll the board sideways | Drag the bottom scrollbar or use Shift+wheel | Ctrl+Left / Ctrl+Right |
| Export all boards | **Menu → Export Markdown** or **Menu → Export JSON** | `Y` / `W` |
| Settings and archive | **Menu → Settings** or **Menu → Archive** | `,` opens settings, `A` opens the archive |
| Browse shortcuts | **Help** in the footer | `?` or `F1` |

### Exporting

**Export Markdown** creates a single Obsidian note with all boards, lists, cards, and archives. Enter a path in your vault to save it there. **Export JSON** includes the workspace settings as well, and the exported file can be opened with `terban --file`. Each export requires a new file path.
