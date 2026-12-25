# Upstream notes

Where the fork meets upstream rift, for merging `upstream/main` and for
contributing back. The fork keeps upstream's code as it is unless upstream has a
defect the fork cannot live with; what follows is noted here rather than
changed.

## Hooks in upstream files

New code lives in fork modules; upstream files only call into them.

| Upstream file | What the fork adds |
| --- | --- |
| `actor/reactor.rs` | Three `Event` variants (`BorderSettle`, `WindowsReordered`, `GridMotion`); in `handle_event_inner`, the border, grid motion and grid display handlers, `grid_motion_before`/`after`, `settle_display_grids` after a display change, and `update_borders`; `save_cells` last in `handle_event_inner` |
| `actor/reactor/query.rs`, `model/server.rs` | The grid fields of `RuntimeWorkspaceData` (`grid_cell`, `grid`, `grid_elsewhere`, `layout_focus`); `GridsElsewhere` works `grid_elsewhere` out once a grid for the query |
| `actor/reactor/events/command.rs` | The list of grid commands and their arm in the command-kind `match`, and switch tracking for commands that change cells only when they cross an edge |
| `layout_engine/engine.rs` | Grid commands in `handle_command` and `handle_virtual_workspace_command`; `grid: GridState` (`engine/grid.rs`: the recent window list, and the grid's end a command ran into), made empty in `persistence/snapshot.rs` too; `return_to_remembered_cell` beside the persistence match in `assign_window_with_app_info`, `put_back_layouts` first on `SpaceExposed` and `cells.forget_app` on `AppTerminated` (`engine/cells.rs`); in `WindowAdded`, a window placed in a cell not shown reports a change, so it is moved off screen |
| `model/virtual_workspace.rs` | `grid_current`; `shown_before`, which `ensure_space_initialized` shows first; the settings kept as `grid::effective_settings` (a workspace for every cell, named by grid and cell) in `new_with_config`, `plan_settings_names` and `apply_settings`; `remember_grid_cell` in `set_active_workspace`; `remap_grid_cells` in `remap_space`; app rules' `grid` through `rule_workspace` in `apply_app_rule_decision`; `grid::workspace_cap` in place of `MAX_WORKSPACES` in `plan_settings_names`' scope check and `ensure_space_initialized`'s count, since nine grids of up to 9x9 cells pass upstream's 128; in `plan_settings_names`, `validate()` runs on the settings as configured, before `effective_settings` (whose workspace count is the grids'), then `check_grid_shape`, which refuses a restored layout counted in another grid shape |
| `actor/reactor/events/command.rs` | `keep_grid_shape` first in `apply_config`: a reload keeps the running rows and columns until a restart (`grid_displays.rs`) |
| `common/config/types.rs` | `grid_layout` (from `[settings.grid]`'s rows, columns, names and start, skipped by serde), app rules' `grid`, `validate_grid`; `Settings.grid`, the fork's `[settings.grid]` (`common/config/grid.rs`, re-exported in `common/config/mod.rs`) |
| `common/config/parse.rs` | `with_grid` where `Config` is built from the file and from a snapshot: the workspace store reads the grid (`grid_layout`: shape, names, start) from `virtual_workspaces` |
| `ui/mission_control.rs`, `actor/mission_control.rs` | Upstream's Overview is one spatial scene seen through a camera; the grid places each cell's region at its row and column (`place_grid_cells`, `sync_grid_layers`), and `default_camera` takes `grid_camera`: the current cell at `[settings.grid.overview] zoom`, then the whole grid. `step_back`/`step_in` move between the two; `ToggleWhole`, `Changed` and `Step` events, Esc stepping in before it closes; `follow_grid` on refresh; `grid_input` first in `OverviewSession::input` (label close buttons, drops on grid buttons, `grid_bar_input`, arrows and Tab as `GridFocus`); in `drop_target`, the grid cell's workspace; window shadows slid in `apply_camera`; `set_capture_limits` first in `OverviewSession::new`; in `update_focus_ring`, the ring goes around a selected empty cell (`grid_empty_selection`); no pixel cap in `update_sources_at` with `full_resolution`. The top edge that pans under a dragged window is `top_pan_edge` deep, only the strip above the grid buttons over them, so a window can reach a button; on the whole grid (`edge_pans`) the edges do not pan. The grid's settings reach the Overview through `set_grid_settings`, which the reactor calls with the rest of `[settings.grid]` |
| `ui/menu_bar.rs`, `actor/menu_bar.rs` | Grid maps and the grid entries of the Workspace menu; the grid fields in the settings preview's `Workspace`; `set_grid_maps` before each `update_config` |
| `actor/gesture.rs` | `ActionConfig::grid`; the grid's actions in `Settings` (first in `action_for`, and `consume` while they are on); `DeviceSession` keeps `settings` and `mode` in place of upstream's `alternate`, so a late finger can pick any action; a `Lifecycle::Grid` variant, and one call to `grid_swipe` for a grid action's swipe frames; `GridSwipe` and `GridAction` re-exported from `gesture/grid.rs` |
| `sys/gesture.rs`, `actor/input.rs` | `Filter::vertical`: with a vertical grid swipe on, vertical Dock swipes (Mission Control, App Exposé) go through arbitration too |
| `actor/input.rs` (gesture `configure`) | Gestures stay on while the Overview is open when the grid's are; `Control::set_overview` after `configure`, and `action_for` then gives only grid actions |
| `actor/wm_controller.rs`, `actor/mission_control.rs` | `WmEvent::OverviewStep` passed on as `mission_control::Event::Step`, handled by `overview_step` |
| `actor/reactor/gesture.rs` | `Lifecycle::Grid` goes to `grid_gestures.rs`; `gesture_space_active` is `pub(super)` |
| `sys/mach.rs`, `sys/service.rs`, `common/config/types.rs`, `crates/rift-client/src/lib.rs`, `Cargo.toml`, `assets/Info.plist`, `rift.default.toml` | The fork's names (`crates/rift-protocol/src/names.rs`): the Mach service and launchd label, the binary looked up on `PATH`, the log paths, the config and data directories, the default layout folder, the `[[bin]]` names, the bundle id; clap's `name` in both binaries |
| `bin/rift.rs` | The Overview's `shared` is `shared_across_displays()` (never with a grid), in `actor/wm_controller.rs`'s `ConfigUpdated` too; `load_cells` after the layout engine is made; the home actor made and run (`actor/home.rs`) |
| `actor/reactor.rs` (home) | `handle_event_inner` is `home_before`, then the old body (now `handle_event_body`), then `home_after` (`reactor/grid_home.rs`), which closes home when a display's cell changed; the `ReactorCommand::Home` arm; home closed when macOS's Mission Control becomes active (`set_mission_control_active`) |
| `actor/reactor.rs` (empty cells) | `cell_focus` (`reactor/cell_focus.rs`): its field, and `cell_focus_before`/`cell_focus_after` around `handle_event_body` in `handle_event_inner`; in `focus_desktop_if_active_workspace_empty`, `CellFocus::take_focus` in place of `focus_desktop_window`, which in grid mode gives the keyboard to the holder (`ui/home/holder.rs`, run by the home actor). In `reactor/testing.rs`, the test apps take `Request::CloseWindow` without closing, the test saying how the window goes |
| `crates/rift-protocol/src/commands.rs`, `bin/rift-cli.rs` | `ReactorCommand::Home`; `rift-grid-cli home` |
| `actor/wm_controller.rs` (home) | `WmEvent::Home` passed to the Overview as `DismissThenHome` (or straight to home without one); `ConfigUpdated` gives home its settings |
| `actor/mission_control.rs` (home) | `DismissThenHome` and `home_after`: home opens from `close()`, once the input tap has let the Overview's keys go; `open` closes home |
| `actor/config.rs` | `Event::Edit`: a change to the source in place, without a revision or an answer, for home's "Hide from Home" |
| `sys/window_server.rs` | `is_ignored_own_window` keeps home's window, so the pointer stops at it; `window_alpha` (and its test override), which `cell_focus` reads to tell a closing window |
| `common/config/parse.rs` | `grid_home::add_spotlight_key` once the keymaps are read: `Cmd + Space` opens home while `[settings.grid.home] take_spotlight` is on |
| `actor/gesture.rs`, `sys/gesture.rs`, `actor/input.rs` (home) | `ActionConfig::pinch_home`, `grid::add_pinch` in `Settings::new`, a `PinchWatch` in `DeviceSession` checked in `frame` before the recognizer's result; `Filter::pinch`, set beside `vertical`, lets Dock pinches (motion 3) into arbitration |
| `model/app_rules.rs` | `grid` and `cell` in `AppRuleDecision`. Upstream takes each property from the first matching rule that has it; a rule's `workspace`, `grid` and `cell` name one place, so `evaluate_observation` takes the three together |
| `ui/settings/editors.rs` | `application_picker` and `application_icons` are `pub(super)`, for the Home page's hidden apps |
| `Cargo.toml` | `objc2-screen-capture-kit`, which upstream dropped with its screenshot previews: the grid's slides capture windows with it |
| `ui/settings/*` | The Grid, Cells, Focus (`Borders`) and Home categories (`Category`, `CATEGORIES`, `sidebar.rs`'s badge match, the page match in `pages.rs`, one block each in `search.rs`'s `MANUAL` and catalog), their pages in `grid_pages.rs`; `sidebar.rs` takes its order and groups from `grid_sidebar.rs` (subline's sections; `Category`'s order stays upstream's), and `search.rs`'s `grouped` heads results in that order; a grid section each on the Overview page (after the transitions, so its first field stays the one `native_tests.rs` edits), the Mouse & Trackpad page (after the workspace swipes) and the Menu Bar page; in `mod.rs`, `EndEditing` (`settings/editing.rs`), which ends a field's editing on a click elsewhere or when the window loses key, checked in `native_tests.rs` |
| `ui/mission_control.rs` (wallpaper) | `DesktopBackgrounds::sync` drops a capture when the screen's picture is another one, and takes a new one, the old still showing, when `ui/wallpaper.rs` finds it stale, also at `Event::WallpaperChanged`. Upstream (after 0.8.6) compares the picture's URL too |

## cgs

`cgs/` is cgs as published on crates.io, used through `[patch.crates-io]` in
`Cargo.toml` (upstream keeps a `cgs` directory out of the workspace for the
same). It is 0.7.2 with two fork changes:

- The capture memory limits, constants in
  `src/screencapture/preview/capture.rs`, can be set with
  `screencapture::preview::set_capture_limits` (full-resolution previews need
  more).
- `ShortcutRow::with_controls` (`src/ui/settings/shortcut.rs`), split out of
  `ShortcutRow::new`, makes a row with any controls in place of the single
  recorder: the Keyboard page's row shows every key of a command
  (`ui/settings/key_chips.rs`).

When upstream takes a newer cgs:

1. Replace `cgs/` with the new version from `~/.cargo/registry/src/*/cgs-<ver>`,
   or from its `.crate` on crates.io, without its `Cargo.lock`.
2. Put the changes on again (`git log -- cgs`).

## Where merges conflict most

These could shrink the fork's footprint in upstream files. None is a defect.

- The grid commands are listed in three places: `command.rs` and twice in
  `engine.rs`. A `LayoutCommand::is_grid()` in the protocol crate would leave
  one. Their `#[command(...)]` attributes put the ones that take no number in
  the settings app's command list; the rest are `skip`, since the list would
  offer workspace names for a grid number.
- The settings app's category list, page match and search catalog: upstream
  reorganizes these often, and each time the fork's Grid, Cells and Focus
  entries conflict. Upstream's Overview, Mouse & Trackpad and Menu Bar pages
  carry one grid section each.
- `reactor.rs` has seven separate hook calls. One `Event::Fork` variant with a
  hook before and after handling would make it two.

## Drag and drop: replaced rather than hooked

Here the fork does depart from the rule above. Upstream's targeting for dragging
a tile into place had grown layers (stickiness at zone edges, the nearest tile
across gaps, keyboard-style moves off the dragged tile's own edges, retrying the
next candidate when the layout refused one, turning an insert that kept its slot
into the center action), and the fork replaced it with the model of VS Code's
editor groups, in every layout:

- Only the tile under the pointer is a target, in one of five zones
  (`classify_zone`): an edge inserts on that side, the middle swaps (always;
  `drag_drop.drop_action` is still parsed but nothing reads it). A tile owns its
  left and top edges only. Over the dragged window's own tile there is no
  target, only the home preview. The targeting is `actor/drag/dock.rs`.
- The preview is where the window will land: `drop_preview_frame` runs every
  action, Swap included, on a copy of the layout. A refused drop shows nothing
  and is not asked again while the pointer stays in that zone
  (`TargetState::Rejected`).
- The Overview uses the same targeting (`hit_test_projected`). It swaps only
  within a cell, outlining the tile; the middle of a tile in another cell moves
  the window into that cell, as the cell's empty space does. A drop that keeps
  the window's slot is taken, as on the screen.

- Targets are on the display under the pointer, as upstream has them since
  #709: the scene is that display's (`move_drag_scene`).

Upstream's code for all this is deleted, not bypassed, in `actor/drag.rs`
(`hit_test_available`, hysteresis, the retry list), `model/drag.rs`
(`source_neighbors`), `actor/reactor.rs` (`resolve_drag_preview`'s retry
loop), `layout_engine/engine.rs` (`DropPreview`, `source_move_neighbors`, the
same-slot refusal in `relocate_window_with_drop`), the layouts'
`can_move_window` that only `source_move_neighbors` asked and `ui/mission_control.rs`
(`move_drag`). When a
merge conflicts there, keep the fork's side and carry over only what upstream
fixed. `WindowDropAction::Move` is no longer produced by a drag; the layouts
still handle it.

Left as upstream has them: in the scrolling layout a swap carries each window's
height weight into the other column, so after a vertical resize a window can
come out 0 px tall (the preview now shows it); master_stack takes inserts that
its next normalization undoes.

## Upstream behavior that meets the grid

- `next_workspace`/`prev_workspace`, and the trackpad swipes that use them, walk
  all of a display's workspaces in a line, so they cross from one row or grid into the next.
- The grid's swipes take their finger counts from upstream's workspace and
  Scrolling layout swipes while the grid is on: `[settings.gestures]` still
  gives them their distance, vertical tolerance and haptics.
- `cargo test --lib` aborts now and then (about 1 run in 10 to 20, on macOS 27)
  with `Cannot form weak reference to instance ... of class
  SLSWindowManagementFallbackBridge` and SIGABRT, before and after the fork's
  2026-10-20 changes alike: a SkyLight crash while tests touch the
  WindowServer, not a failing test. Run it again.
- `move_workspace_to_display` reorders workspaces, while the grid takes a
  workspace's grid and cell from its position. Not yet checked with grids on.
- `VirtualWorkspaceSettings::validate` checks `default_workspace` and
  `workspace_names` against `default_workspace_count`, which grids ignore: they
  have `9 × rows × columns` workspaces, start on grid 1's center and take their
  names from `[settings.grid]`. The store keeps the grid's own count, start and
  names (`grid::effective_settings`), so upstream's naming and repair code sees
  them as configured.
- `activate_workspace` reports the space it shows in `workspace_space`, and the
  reactor then makes that the command display. Handing a grid to another
  display clears it, so the focus stays where it was.
- The workspace mode `global` (#603) puts each workspace on one display at a
  time, as grids are under `grid_displays.rs`. The grid has not been tried with
  it; it is meant for `per_display`, the default.
- `named_pin_reload_moves_immediately_without_growing_catalog` fails on
  upstream (`3114cc5`, `adca720`) on a Mac with windows open, and passes on
  upstream's CI. With no override, `try_space_window_list_for_connection` asks
  the real WindowServer, and the tests' Space 1 is a real desktop: its window
  list holds the machine's windows and not the test's, so the test's window is
  marked hidden after its first move and `can_place_window` refuses the second.
  Neither the toolchain (1.96, nightly 1.101), nextest's one process per test,
  nor the cursor changes it. The fork makes the function never ask the
  WindowServer in tests (an empty list unless a test sets one), in a commit of
  its own (`cba2ab5`) to send upstream as is; that also covers the case below.
- Upstream is formatted with nightly rustfmt (`rustfmt.toml` sets unstable
  options). Stable `cargo fmt` rewrites much of upstream, so format the fork's
  own files only, with nightly when available.
- `empty_active_space_membership_during_wake_race_does_not_blank_known_active_windows`
  fails on upstream on a Mac with windows open. The test fixture
  `forwarded_space_state` asks the real WindowServer which windows are on space
  1, which is a real desktop, so the "empty" membership the test means to
  simulate is not empty. The fork sets the test's empty window-list override
  before the setup call instead of after it, in a commit of its own, to send
  upstream as is. If upstream fixes it another way, take upstream's version in
  the merge.
- On macOS 27 the unit tests abort now and then (about one run in five, mostly
  the first after a build) with `Cannot form weak reference to instance of
  class SLSWindowManagementFallbackBridge`, inside SkyLight. Run them again.

- The Overview waits for a capture of a window on screen before it zooms out,
  up to two seconds. On an empty workspace no window is on screen, so it
  waited the full two seconds and looked as if it did not open. The fork
  takes no window on screen as ready (`ui/mission_control.rs`, the opening's
  `ready`); a fix to send upstream as is.

- Settings text fields save when editing ends, which AppKit does on Return or
  Tab only: a value typed and left there is saved when the page changes or
  the window closes. The fork's `settings/editing.rs` also ends it on a click
  elsewhere in the window and when the window goes to the back, and could go
  upstream as is.

- A window minimized, hidden with its app or put in native fullscreen keeps
  its place: upstream's #647, which superseded the fork's #595, keeps such a
  window in its layouts without taking part in them. `engine/cells.rs` uses the
  same for a cell's layouts kept across a restart: its windows are put back
  dormant (`initialize_dormant_windows`) and each takes part again as it comes.
- Upstream's workspace mode defaults to `global` since 0.8.0. Grids ignore it:
  `grid::effective_settings` sets `per_display`, and `grid_displays.rs` gives
  each grid one display.

## App lifecycle fixes to send

Fixes of upstream code, each its own commit so a pull request can take it
as is. Each was reproduced before the fix; the first two were also checked
live after it.

- `c165ce1` *drop apps that quit, whose pid Carbon can no longer read*:
  `kEventAppTerminated` arrives after `GetProcessPID` stops resolving the
  process, so upstream never terminates an app; every quit app stays in
  `rift-grid-cli query applications` with its actor and AX observer.
- `c9eba46` *manage an app whose window shows before it turns regular*: taken
  upstream as #642.
- `66eb1af` *attach again a running app whose actor gave up*: an app busy when its
  actor starts (seen with Chrome and Brave as rift restarted) refuses AX
  requests for the two seconds `init` waits, the actor exits, and only
  activating the app attaches it again. Its windows stay where the last rift
  parked them, so nothing shows it to activate. `AppLifecycle::sync` now
  matches actors to the running apps in both directions (the existing check
  for quit apps is its other half), run on app activation and deactivation and
  on space state updates, and after a failure with a retry that doubles from 2
  seconds to 5 minutes. With tests in `wm_controller.rs`
  (`app_lifecycle_tests`) that do not build without the fix.

## Display move fixes

`994c7d5` and `89385be` fixed #601's revisioned space state for
`move_window_to_display`: a window's own change of Space revoked its resize,
and a repeat of the accepted revision ended animations. Upstream fixed both
its own way in 0.8.x (`SpaceSnapshot::presentation_changed`), and the merge
took upstream's code.

## Gesture changes to propose

The grid's trackpad swipes hook into upstream's gesture code in several
places (see the table above). These upstream changes would remove most of
those hooks, and are useful upstream on their own. None has been proposed yet.

- **Swipes bound to commands, by finger count and direction.** Upstream's
  gestures are two fixed actions: horizontal workspace switching and the
  Scrolling layout strip. A table like `[gestures] three.left = "..."` (as in
  subline) binding any command to three or four fingers in each direction
  would make the cell swipe plain configuration (`go_to_cell`), leaving the
  fork only its grid and Overview commands. (The fork has such a table for
  the grid: `[settings.grid.gestures.three/four]`, `grid_gestures.rs`.) It needs two changes the fork
  already carries: vertical Dock swipes (Mission Control, App Exposé) going
  through the event tap's arbitration (`Filter::vertical`), and a late finger
  picking any configured action (`action_for(mode, count)` in place of the
  two-action `alternate`). Worth sending as a feature pull request.
- **Gestures while the Overview is open.** Upstream turns gesture recognition
  off while the Overview is open, so with `consume_dock_swipe = true` a
  three-finger swipe over the Overview still switches macOS Spaces, and four
  fingers up open Mission Control. Recognizing the swipes there, at least to
  keep them from macOS, is a bug fix of its own. Fix it in the fork first and
  send the same commit, as with the test fixes.
- **A command to step the Overview's stages.** The reactor has no way to the
  Overview actor, so the fork added `WmEvent::OverviewStep`. A command for
  stepping out and in would serve keys, the CLI and gestures alike. The stages
  themselves (Esc stepping) are the fork's, so this waits
  for the first item.

## Settings app changes to propose

- **One row per command on the Keyboard page, with all its keys.** Upstream's
  page (`ui/settings/commands.rs`) gives every key its own row: a command
  bound to two keys, as `focus = "down"` on Alt+K and Alt+Down, shows twice,
  each with its own argument popup, and the rows sort by key, so an action's
  arguments come out jumbled (Down, Up, Left, Down, ...). Any keymap that binds
  letters and arrows alike meets it. The fork makes it one row per command:
  the argument once, a key chip for each key, and "+" to record another; a
  changed argument rebinds every key of the row. It changes the page's row
  model and recorder, a large diff in a file upstream reworks often, so it is
  worth proposing before the fork carries it long: an issue first, with
  screenshots of both, then the pull request if the maintainer wants it.

- **The installed-apps scan does not follow linked folders.**
  `sys/installed_apps.rs` reads `~/Applications` with
  `entry.file_type().is_dir()`, which is false for a link, so a folder of apps
  that is a link (Home Manager's `~/Applications/Home Manager Apps`, a link
  into the Nix store) is never read and its apps are missing from the
  pickers. Following links needs a guard against loops (a folder already read,
  by its real path). Home's own list (`ui/home/apps.rs`) does both; a small
  pull request.

## Contributing back

See [FORK.md](../FORK.md#upstream-candidates): each candidate goes as a pull
request from a fresh branch off `upstream/main`.
