# Grids of cells

Workspaces come in two levels: a **grid** is a context (one
project, one kind of work), and a **cell** of the grid is what a display shows.
Most work fits in one grid; more grids keep separate contexts apart.

## Terms

The same as subline's: a bar on top (macOS's menu bar here), the grid, its
cells, and the tiles in a cell. Upstream's names stay in upstream's code, its
settings and its menus; the fork's own code, commands and settings use these.

| Term | Means | In upstream's terms |
| --- | --- | --- |
| **Grid** | `rows` x `columns` cells, each called by its place, x,y from the middle cell ([Cell places](#cell-places)); one context (a project, a kind of work). Every grid has the same size | a run of workspaces in a display's list |
| **Cell** | What a display shows; one at a time | one virtual workspace |
| **Current cell** | The cell on screen; each grid remembers its own, the center cell until then (`current_cell`, `grid_current_cell`) | the active workspace |
| **Tile** | A window's place in a cell's layout | a node of the layout tree, a column |
| **Overview** | The grid from above: the current cell and its neighbours, then the whole grid | Mission Control (`show_mission_control_*`, `[settings.ui.mission_control]`) |
| **Whole grid** | The Overview's second stage, every cell at once (`overview_whole`, `[settings.grid.overview] fit`) | — |

The commands follow subline's actions: `focus` (tile beside, or the next cell
past the edge), `move_tile`, `go_to_cell`, `focus_default_cell`, `grid`,
`send_to_grid`, `overview_whole`. The settings are `[settings.grid]`; the
settings app shows them as subline's does: the Grid, Cells and Focus pages,
and a Grid section on the Overview (after the transitions), Mouse & Trackpad
(after the workspace swipes) and Menu Bar pages.

## Model

Rift's virtual workspaces are a list per display. `[settings.grid] rows` and
`columns` turn it into grids, as subline's `[grid]`: odd numbers from 1 to 9,
an even number read as the next odd one, so every grid has a center cell, its
default cell. 0 for both (the default) keeps upstream's line. Each display gets
9 grids of `rows x columns` cells, 81 workspaces at 3x3; grid g (1-based) is
the `rows x columns` workspaces after the first g-1 grids', read row by row
from the top left. As subline's, `names` names grid 1's cells row by row and
`names_2` to `names_9` the other grids'; a cell without a name is its place,
and its workspace is called "grid·name" ("2·-1,1", "2·Mail"). Upstream's
`[virtual_workspaces] default_workspace` and `workspace_names` are not used
with a grid.

`start` is where each display starts: `"default"` (the default), grid 1's
center, until the displays are settled below (a second display moves on to
grid 2); `"last"`, the cell it showed when rift-grid last ran. Windows go back
to their cells either way. Names must differ within a grid, and a grid has no
more names than cells.

The shape takes effect when rift-grid starts: a reload with other rows or
columns applies the rest and keeps the running shape, and windows' remembered
cells from a grid of another shape are not used.
Settings' Grid page says so while the
shape running is not the one set, and has a button that restarts rift-grid.

A grid belongs to one display at a time, as a workspace does in Hyprland: the
display that shows it, or else the one whose cells of it hold windows. Each
display has room for all nine, but uses only the grids that are on it, so grid
N means one place whichever display the focus is on.

- **Alt+N** shows grid N on the display it is on and moves the focus there. A grid on no display
  yet (no windows, not shown) comes up on the focused display. An empty grid
  that leaves the screen is on no display again.
- **Alt+Ctrl+N** sends the window to grid N on its display. When that display
  shows grid N, the focus goes along with the window; otherwise the focus stays.
- **Alt+Ctrl+IJKL** (`focus_display`) moves the focus to the display in that
  direction: the window last focused in the cell it shows, or that empty cell,
  the pointer going along.
- **Alt+Ctrl+Shift+IJKL** (`move_window_to_display`) carries the window into the
  cell on screen on the display in that direction.
- When the displays change (login, plugging one in), a display showing an empty
  grid that a display before it shows too is moved to the first grid on no
  display: the main display starts on grid 1, the next on grid 2.

- **Handing a grid over**: in the overview, dragging a grid button onto
  another display's row (or `move_grid_to_display`, `rift-grid-cli execute layout
  move-grid-to-display <N> --uuid <display>`) gives the grid to that display.
  Each cell goes as it is, its windows and layout, and the receiving display
  shows the grid at its current cell. If the giving display was showing it, it
  shows its next grid with windows, or else a free one. The focus stays on the
  giving display. A grid can't go to a display whose cells of it hold windows.

- **Renumbering a grid**: in the overview, right-clicking a grid button (or
  `rift-grid-cli execute layout renumber-grid <N> <TO>`) gives the grid
  another number. A grid that had that number takes the old one: the two
  trade. Nothing moves: each display keeps its windows, cells and layouts,
  and only the numbers change, so Alt+N, app rules' `grid` and cell names
  (`[settings.grid] names` goes by number) follow the new numbers.

Two displays can show the same number only when both hold windows in it, as
state from before this model may.

When the focused window closes, or its app quits, and its cell is left empty,
the display stays on that cell, as in subline. macOS would give the keyboard to
a window in another cell (another window of the app, or the next app's), and
upstream would follow it there. In an empty cell an invisible window of
rift-grid's own has the keyboard, so typed keys are not sent to a window off
the screen, and rift-grid is the app in front (its menu bar shows) until a
window takes the focus. Choosing an app from the Dock, Cmd+Tab or home still
goes to its window's cell. A window that opens in the cell takes the focus.
Going to an empty cell works the same way (before, it gave the focus to the
desktop, which can bring a Finder window of another cell forward). The code is
`actor/reactor/cell_focus.rs` and `ui/home/holder.rs`.

Closed with `close_window`, Cmd+W or its close button, a window gives the
keyboard away before macOS's accessibility API reports it gone. rift-grid holds
the cell from the `close_window` command on, and otherwise from the moment the
keyboard leaves a window that is fading out (WindowServer's alpha below 1),
which only a closing window does. A window an app makes translucent as a whole
would be taken for a closing one.

When rift-grid restarts, windows go back to their cells, in the arrangement
each cell had, and with `start = "last"` each display shows the cell it showed.
rift-grid keeps all three in `~/.rift-grid/cells.json`, written whenever they change, so a crash
leaves it as current as a clean exit. Windows are known by their process and
window number, which hold for the login session; after a reboot nothing
matches and windows start in the shown cell. The file also keeps when each
process started, and on reading it a window whose process is gone, or whose pid
now names another process, is dropped: kept, it would hold an empty tile in its
cell's tree, bending the splits around it, for good.

A cell's arrangement comes back as its windows do, whatever order their apps
are found in. It is put back only into the layout mode it was made in. If a
window rift-grid does not remember (a new one, or one of an app it had not
attached) comes into the cell first, the others go after their old neighbors
instead, as a window back from the Dock does when its cell changed meanwhile.

## Cell places

As subline's, a cell is called by where it is from the middle cell: the
middle is `0,0`, `x` grows to the right and `y` upward, as on a graph. Three by
three runs from `-1,1` at the top left to `1,-1` at the bottom right; five by
five from `-2,2`. The middle is `0,0` whatever the grid's size, which is why
sides are odd.

```
-1,1   0,1   1,1
-1,0   0,0   1,0
-1,-1  0,-1  1,-1
```

The same place names a cell everywhere: the workspace's name ("1·-1,0"), the
binding `{ cell = [x, y] }`, the CLI's `layout cell X,Y` and `window move --cell X,Y`, an app rule's
`cell = [x, y]`, and `query workspaces`, which gives each cell's `grid`
(1-based) and `cell` (`[x, y]`). Names in a file are still read row by row.

## Moving

| Key (seed config) | Command | What it does |
| --- | --- | --- |
| Alt+1..9 | `grid = N` | Show grid N at its current cell, on the display it is on, and focus that display |
| Alt+Ctrl+1..9 | `send_to_grid = N` | Send the focused window to grid N's current cell; focus stays unless grid N is on screen on another display |
| Alt+IJKL / arrows | `focus` | Tile beside, or the next cell of this grid past its edge |
| Alt+Shift+IJKL / arrows | `move_tile` | Swap with the tile beside, or carry the window into the next cell |
| Alt+Cmd+IJKL | `go_to_cell` | Next cell of this grid |
| Alt+H | `focus_default_cell` | The default cell, the center of the grid on screen |
| — | `cell = [x, y]` | The cell at that place of the grid on screen; `cell = { at = [x, y], grid = N }` of grid N, on the display it is on, as `grid` |
| — | `send_to_cell = { cell = [x, y] }` | Send the focused window to the cell at that place, or `window_id` (its `idx`) another; `cell = { at = [x, y], grid = N }` for grid N, on the display it is on. The view stays |
| Alt+Ctrl+IJKL / arrows | `focus_display` | The display in that direction, as subline's Mod+Ctrl |
| Alt+Ctrl+Shift+IJKL / arrows | `move_window_to_display` | Carry the window to the display in that direction |
| Alt+O | `show_mission_control_all` | Overview; again for the whole grid, again to close |
| Alt+Tab | `overview_whole` | Overview straight on the whole grid; again to close |
| — | `focus_recent_window` | The window focused before this one, whichever cell or grid it is in; again goes back (unbound: Cmd+Tab does the same) |

Cells never lead into another grid: moving past the grid's edge stops, and the edge lights up (`edge_glow`).

Trackpad swipes are a table, as subline's `[gestures]`: what each swipe of
three fingers (`[settings.grid.gestures.three]`) and of four
(`[settings.grid.gestures.four]`) does, `left`, `right`, `up` and `down`, on the
focused display, one step a swipe. The content follows the fingers, as in macOS
and subline. The defaults:

| Swipe | Three fingers | Four fingers |
| --- | --- | --- |
| Left | `go_to_cell_right` | `next_grid` (on this display, round the end) |
| Right | `go_to_cell_left` | `previous_grid` |
| Up | `go_to_cell_down` | `overview`: opens it, again steps out to the whole grid |
| Down | `go_to_cell_up` | `home` ([home.md](home.md)) |

A swipe can also be `focus_left` .. `focus_down` (tile or cell, as `focus`),
`focus_default_cell`, `focus_recent_window` or `focus_display_left` ..
`focus_display_down`, or `home`. In the Overview, the way opposite the swipe
bound to `overview` steps back in a stage, and out, as Esc, whatever it is
bound to: four fingers down is `home` while the Overview is closed. A way left out of a table keeps its default; `"none"` leaves it to
macOS. The settings app shows the
table on the Mouse & Trackpad page.

Rift takes a finger count before macOS while one of its swipes has an action,
so its own swipes between Spaces, Mission Control and App Exposé don't come
with it then; a swipe with no action stays macOS's. The swipes stay on while
the Overview is open; upstream's are off there. The swipe distance and haptics
are `[settings.gestures]`'s.

## App rules

`grid = N` (1-based) in an app rule sends the window to grid N's current cell on
the display the window opens on, even when grid N is on another display.
`cell = [x, y]` sends it to the cell at that place: of grid N with `grid`, else
of the grid on screen on that display. A place outside the grid is a config
error. `workspace` keeps its meaning (a cell by its index in the display's
list, or by name); `cell` wins over `grid`'s current cell, and both over
`workspace`.

From the command line, `rift-grid-cli execute layout cell -1,1` goes to the top
left cell of the grid on screen, and `--grid N` to grid N's.
`rift-grid-cli execute window move --cell -1,1 [--grid N] [--window IDX]` sends a
window there, the focused one by default, and leaves the view where it is.

## Menu bar

`[settings.grid] grid_map`:

- `"all"` (default): a map per grid, side by side, each after its number,
  for the grids that have windows plus the grid on screen. The grid on screen, number and map, is drawn at full strength.
- `"displays"`: as `"all"`, and with more than one display each display's
  maps sit in a frame of their own, after the display's number ("D1", "D2",
  counted from the left as the displays are arranged), in place of the line
  between displays: `[D1 1 2] [D2 3 4]`. With one display to draw (the only
  one, or `current_display_only`) it draws as `"all"`. Taller grids' maps are
  drawn smaller, so the frame stays within the bar.
- `"current"`: one map, the grid on screen, after its number when more than one
  grid has windows.

Clicking the item opens rift's menu; its Workspace submenu lists grids 1 to 9
with their window counts and keys, the grid on screen checked, and picking one
shows it. Stepping through workspaces one by one is left out of that menu.

## Overview

Every display has its own overview, of the grid it shows, whatever
`[virtual_workspaces] mode` is: grids are each display's own. Each follows its
grid as it changes: focus
moves, windows that open or close, and grids that are switched to or filled.
Its window previews are live. They are captured at most 1024×768 but for the
selected window; `[settings.grid.overview] full_resolution = true` captures
each at the size it shows at, at the display's resolution, and raises cgs's
capture memory limits for it (`cgs/`, below).

Under the menu bar, grid buttons list each display's grids, a row per display
with its name: the grid shown (filled on this display, outlined on another)
and those holding windows. This display's row ends in "+", the first grid on
no display yet. The cells sit below the buttons.

- Clicking a button, or pressing Alt+N while the overview is open, switches to
  that grid and the overview stays open on it.
- Dragging a button onto another display's row hands the grid to that display
  (above); the overview stays open on the result.
- Dropping a window's tile on a button sends the window to that grid's current
  cell, as Alt+Ctrl+N does; the overview stays where it is.
- Right-clicking a button opens the numbers 1 to 9 under the bar: the grid's
  own lit, those of other grids in use outlined. Clicking one, or pressing its
  number key (top row or keypad), renumbers the grid (above), trading with the
  grid that had it; a click elsewhere or Esc closes them.

Stages: the overview opens on the current cell at `zoom` with
its neighbours around it; opening it again shows the whole grid, and a third time
closes it. Esc steps back out a stage at a time: from the whole grid to the cell
stage, from there out of the overview. `fit = true` makes the whole grid the
only stage.

When the current cell changes in the first stage, the camera moves as
`[settings.grid.overview] follow` says: `"reveal"` (default) moves only as far as it takes to show the current cell whole, a gap
from the edges; `"center"` centers the current cell every time.

Each window's tile carries a row across its top (`labels`, on by
default): the app's icon, the window's title, and a close button at the end,
which asks the window to close, as its own close button would; the overview
stays open. The row is the tile's width and 24 points high, and is left out on
a tile too small for it.

The overview closes when a display comes or goes, moves, or shows another
Space; other display updates, such as windows moving between displays, leave it
open.

## Showing moves

`[settings.grid.moves]` shows where a move went, and where one could not go.
`[settings.grid] motion` sets how much the slides, the map, the edge light and
the window borders move: `"system"` (default) is full, or reduced while Reduce
motion is on in the Accessibility settings; `"reduced"` takes a third of the
time and does not draw back between cells; `"off"` shows everything at once.

- `pan`: the screen slides to the cell moved to, diagonally when the move
  skips across, over `duration_ms` (240, up to 10000). A window carried along
  by `move_tile` stays in place while the cells slide past it. Moving to another
  grid fades to it instead. The slide is drawn from screen captures on an overlay
  while rift moves the windows under it, so it needs Screen Recording access;
  without it, or while the Overview is open, moves show at once.
  - `easing`: how the slide gathers speed and slows down. `"glide"` (default)
    starts quickly and settles gently, `"smooth"` is slow at both ends,
    `"snappy"` leaves at once and lands softly, `"overshoot"` runs a little
    past the cell and comes back, `"spring"` settles with a small bounce, and
    `"custom"` takes `curve`, a cubic Bézier curve written as in CSS's
    `cubic-bezier()`: `curve = "0.2, 0.8, 0.2, 1"`.
  - `zoom`: how far the screen draws back between cells, e.g. `0.15`; 0
    (default) keeps it flat. Zoomed, the screen draws back over
    `zoom_out_time` of the slide's time (0.25), slides across while drawn
    back, and comes in again over `zoom_in_time` (0.3). The slide across
    starts near the end of drawing back and ends halfway through coming in.
- `map`: a small map of the grid, its number beside it, for `map_ms` (700)
  after the last move. As subline's, each cell draws its tiles as they lie,
  and a ring round the current cell glides from the cell left to the cell
  arrived at.
- `edge_glow`: when a move finds no cell beyond the grid's end, by key or by
  swipe, the screen's edge on that side lights up for a moment, under the menu
  bar; a swipe also ticks, with the workspace swipes' haptics. On by default.
- `full_resolution`: capture windows for the slide at the display's
  resolution rather than one pixel a point (default). Twice as sharp on a
  Retina display, for four times the pixels to capture and hold.

A move made while a slide is still playing carries the slide on from where it
has got to.
