# Terban

A Rust terminal Kanban board with multiple boards, adjustable list widths, and mouse and keyboard controls.

## Run

Use a recent stable Rust toolchain on Linux or macOS. A true-color terminal and at least 34 columns by 18 rows give you the intended layout and status colors.

```sh
cargo run
cargo run -- --file /path/to/boards.json
```

Terban autosaves to `~/.terban/boards.json` and reopens the last board you used. Each new board starts with zero lists. On first launch Terban copies existing board data from `$XDG_DATA_HOME/kanban/board.json` or `~/.local/share/kanban/board.json` into the new workspace.

## Debian package

Download the latest Debian package from [GitHub Releases](https://github.com/Akshat-Sabharwal/terban/releases/latest), then install it with `sudo apt install ./terban_0.1.1_amd64.deb`. The provided amd64 package requires glibc 2.39 or newer.

On Debian or Ubuntu, install Rust, Python 3, `dpkg-dev` and `binutils`, then run `./packaging/build-deb.sh`. The package is written to `target/dist/` for the build machine's architecture. Install it with `sudo apt install ./target/dist/terban_0.1.1_amd64.deb`, using the actual package filename, and launch it with `terban`.

The package can be published in an APT repository for installation via `apt install terban`. Repository hosting, package signing and the user's APT source configuration are handled by the repository publisher.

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

Automatic widths can fit the screen or the content (up to 80 columns). Fit screen clears manual widths and divides the available space evenly among list columns. Fit content keeps manual widths until reset with `0`. The bottom scrollbar appears when the lists overflow. Horizontal layout stacks grouped lists in a column. Vertical layout places grouped lists side by side in a row. Grid arranges visible lists in aligned columns based on terminal width. Resizing a grid list resizes its column. Pan through tall grids with Ctrl+Up and Ctrl+Down or Alt+wheel.

Use the checkboxes in **Lists** to choose which lists appear. **Only** shows the highlighted list, and **All** brings back every list. Apply saves the selection for that board. Use **⋯ → Hide list** to hide one list directly. Hidden lists keep their cards and board order. Use Tab to cycle through visible lists. **Delete list** removes the list and its cards immediately. Press `z` to undo it during the session.

New cards scroll into view while you type. The selected card grows vertically within its list to show the full title, notes, priority, and due date. It collapses when selection moves away. All tags are visible on collapsed and expanded cards. Tags sit together beside the title when there is room for both, or wrap below it with a half-cell of visual spacing. The picker supports up to three tags per card. Tag names and colors are shared across the workspace and save with the card. Pinned cards stay above unpinned cards and can be reordered within their group. Pinned lists preserve their slots. Use Update to edit notes, tags, a due date, and priority. Search with `/` or filter by status with `f`. Press `a` to archive a card, `A` to open the archive, and `z` / `Z` to undo or redo your board edits during the session. Press `z` in the Boards menu to restore a board deleted during the current session.

Card borders show the status color, while card interiors match the list background. Tags appear as colored chips. In **Settings**, choose Obsidian, Sepia, Graphite, or Monokai, then customize the list background, contrast, or status colors. Selecting a preset loads its status palette. Press `r` on the list color to restore the preset background. The preview updates as you adjust RGB or enter a valid hex color. Ctrl+S saves settings with the workspace. Collapsed lists reopen as bookmarks.

Automatic archiving is off by default. Enable it separately for completed and cancelled cards. Saving a newly enabled rule moves matching cards from all boards into their respective archives. When a card is marked done or cancelled, its new status remains visible briefly before it disappears; the archive is saved immediately. Further input completes the transition early. Restore a card from **Archive** with Enter. If its status still has automatic archiving enabled, it returns as To do.

### Exporting

**Export Markdown** creates a single Obsidian note with all boards, lists, cards, and archives. Enter a path in your vault to save it there. **Export JSON** includes the workspace settings as well, and the exported file can be opened with `terban --file`. Each export requires a new file path.
