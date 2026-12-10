//! The workspace grid's commands: moving focus and windows between tiles, and
//! past a cell's edge into the next cell. Where a direction leads comes from
//! `common::grid_nav`.

use objc2_core_foundation::{CGPoint, CGRect, CGSize};

use super::{EventResponse, LayoutCommand, LayoutEngine, WindowRelocation};
use crate::actor::app::WindowId;
use crate::common::grid_nav;
use crate::layout_engine::Direction;
use crate::layout_engine::systems::{LayoutEdit, LayoutSystem};
use crate::model::VirtualWorkspaceId;
use crate::model::window_store::WindowStore;
use crate::sys::screen::SpaceId;

/// What the grid commands keep between commands.
#[derive(Default)]
pub(super) struct GridState {
    /// Windows by when they last had the focus, for `focus_recent_window`.
    pub(super) recent: RecentWindows,
    /// The display and direction of the last grid command that found no cell
    /// beyond the grid's end.
    edge: Option<(SpaceId, Direction)>,
}

/// Windows by when they last had the focus, the latest first.
#[derive(Default)]
pub(super) struct RecentWindows(std::collections::VecDeque<WindowId>);

impl RecentWindows {
    const KEEP: usize = 64;

    pub(super) fn focused(&mut self, wid: WindowId) {
        if self.0.front() == Some(&wid) {
            return;
        }
        self.0.retain(|&w| w != wid);
        self.0.push_front(wid);
        self.0.truncate(Self::KEEP);
    }
}

impl LayoutEngine {
    /// The grid (0-based) shown on `space`.
    pub(crate) fn active_grid(&self, space: SpaceId) -> Option<usize> {
        let active = self.workspaces.active_workspace(space)?;
        let index = self.workspaces.workspace_ids(space).iter().position(|&id| id == active)?;
        self.workspaces.grid_of(index)
    }

    /// The display and direction of the grid's end the last grid command ran
    /// into, once.
    pub(crate) fn take_grid_edge(&mut self) -> Option<(SpaceId, Direction)> {
        self.grid.edge.take()
    }

    pub(super) fn handle_grid_command(
        &mut self,
        window_store: &mut WindowStore,
        space: SpaceId,
        command: &LayoutCommand,
    ) -> EventResponse {
        self.grid.edge = None;
        match *command {
            LayoutCommand::Focus(direction) => self.focus_tile(window_store, space, direction),
            LayoutCommand::MoveTile(direction) => self.move_tile(window_store, space, direction),
            LayoutCommand::GoToCell(direction) => {
                let Some(current) = self.workspaces.active_workspace(space) else {
                    return EventResponse::default();
                };
                match self.workspaces.grid_neighbor(space, current, direction) {
                    Some(target) => self.activate_workspace(window_store, space, target, None),
                    None => {
                        self.grid.edge = Some((space, direction));
                        EventResponse::default()
                    }
                }
            }
            LayoutCommand::FocusDefaultCell => {
                let Some(grid) = self.active_grid(space) else {
                    return EventResponse::default();
                };
                match self.workspaces.grid_center_cell(space, grid) {
                    Some(target) if Some(target) != self.workspaces.active_workspace(space) => {
                        self.activate_workspace(window_store, space, target, None)
                    }
                    _ => EventResponse::default(),
                }
            }
            LayoutCommand::Grid(grid) => {
                let target = grid
                    .checked_sub(1)
                    .and_then(|grid| self.workspaces.grid_current_cell(space, grid));
                match target {
                    Some(target) if Some(target) != self.workspaces.active_workspace(space) => {
                        self.activate_workspace(window_store, space, target, None)
                    }
                    _ => EventResponse::default(),
                }
            }
            LayoutCommand::Cell(rift_protocol::CellTarget { at, grid }) => {
                let grid = match grid {
                    Some(grid) => grid.checked_sub(1),
                    None => self.active_grid(space),
                };
                match grid.and_then(|grid| self.workspaces.grid_cell_at(space, grid, at)) {
                    Some(target) if Some(target) != self.workspaces.active_workspace(space) => {
                        self.activate_workspace(window_store, space, target, None)
                    }
                    _ => EventResponse::default(),
                }
            }
            LayoutCommand::SendToGrid(grid) => self.send_to_grid(window_store, space, grid, None),
            LayoutCommand::SendToCell {
                cell: rift_protocol::CellTarget { at, grid },
                window_id,
            } => {
                let grid = match grid {
                    Some(grid) => grid.checked_sub(1),
                    None => self.active_grid(space),
                };
                match grid.and_then(|grid| self.workspaces.grid_cell_at(space, grid, at)) {
                    Some(target) => self.send_to_workspace(window_store, space, target, window_id),
                    None => EventResponse::default(),
                }
            }
            LayoutCommand::SendWindowToGrid { window_id, grid } => {
                self.send_to_grid(window_store, space, grid, Some(window_id))
            }
            LayoutCommand::FocusRecentWindow => self.focus_recent_window(window_store),
            _ => EventResponse::default(),
        }
    }

    /// Send a window, the focused one when no index is given, to grid N's
    /// (1-based) current cell; focus stays.
    fn send_to_grid(
        &mut self,
        window_store: &mut WindowStore,
        space: SpaceId,
        grid: usize,
        window_id: Option<u32>,
    ) -> EventResponse {
        let Some(target) = grid
            .checked_sub(1)
            .and_then(|grid| self.workspaces.grid_current_cell(space, grid))
        else {
            return EventResponse::default();
        };
        self.send_to_workspace(window_store, space, target, window_id)
    }

    /// Send a window, the focused one when no index is given, to the workspace
    /// `target` on `space`; focus stays.
    fn send_to_workspace(
        &mut self,
        window_store: &mut WindowStore,
        space: SpaceId,
        target: VirtualWorkspaceId,
        window_id: Option<u32>,
    ) -> EventResponse {
        let Some(index) = self.workspaces.workspace_ids(space).iter().position(|&id| id == target)
        else {
            return EventResponse::default();
        };
        self.handle_virtual_workspace_command(
            window_store,
            space,
            &LayoutCommand::MoveWindowToWorkspace {
                workspace: crate::common::config::WorkspaceSelector::Index(index),
                follow: false,
                window_id,
            },
        )
    }

    /// Hand grid `grid` (0-based) from `source` to `target`, a display of
    /// `target_size`, which then shows it at its current cell. The focus stays
    /// where it is. Returns the windows moved, or `None` when the grid can't go.
    /// Give grid `a` (0-based) number `b` and grid `b` number `a`; what is on
    /// screen stays. False when nothing changed.
    pub(crate) fn swap_grids(&mut self, a: usize, b: usize) -> bool {
        if !self.workspaces.swap_grids(a, b) {
            return false;
        }
        let (rows, columns) = self.workspaces.grid_shape();
        self.cells.swap_grids(a, b, rows * columns);
        true
    }

    pub(crate) fn move_grid_to_space(
        &mut self,
        window_store: &mut WindowStore,
        source: SpaceId,
        target: SpaceId,
        grid: usize,
        target_size: objc2_core_foundation::CGSize,
    ) -> Option<(EventResponse, Vec<WindowId>)> {
        let (moved, _) = self.workspaces.move_grid(window_store, source, target, grid)?;
        for &wid in &moved {
            self.floating.remove_active_for_window(wid);
        }
        self.ensure_workspace_layouts(target, target_size);
        let cell = self.workspaces.grid_current_cell(target, grid)?;
        // Showing the grid there must not take the focus to that display.
        let mut response = self.activate_workspace(window_store, target, cell, None);
        response.focus_window = None;
        response.workspace_space = None;
        self.update_active_floating_windows(window_store, source);
        Some((response, moved))
    }

    /// Focus the window that had the focus before the focused one, showing its
    /// cell first when it is in another one.
    fn focus_recent_window(&mut self, window_store: &mut WindowStore) -> EventResponse {
        let current = self.focused_window;
        let target =
            self.grid.recent.0.iter().copied().filter(|&wid| Some(wid) != current).find_map(
                |wid| {
                    let workspace = window_store.workspace_for_window(wid)?;
                    Some((wid, self.workspaces.workspace_space(workspace)?, workspace))
                },
            );
        let Some((wid, target_space, workspace)) = target else {
            return EventResponse::default();
        };
        if self.workspaces.active_workspace(target_space) == Some(workspace) {
            // `changed`, or the reactor drops a grid command's response unused.
            return EventResponse {
                focus_window: Some(wid),
                changed: true,
                ..EventResponse::default()
            };
        }
        self.activate_workspace(window_store, target_space, workspace, Some(wid))
    }

    fn focused_tile(&self, space: SpaceId) -> Option<WindowId> {
        self.focused_window.filter(|&wid| {
            !self.floating.is_floating(wid) && self.space_with_window(wid) == Some(space)
        })
    }

    /// Where a cell's tiles lie, each as shares of the cell from its top left
    /// corner, for the grid map.
    pub(crate) fn cell_tile_shares(
        &self,
        space: SpaceId,
        workspace: VirtualWorkspaceId,
    ) -> Vec<CGRect> {
        let Some((area, tiles)) = self.cell_tiles(space, workspace) else {
            return Vec::new();
        };
        let (w, h) = (area.w.max(1.0), area.h.max(1.0));
        tiles
            .into_iter()
            .map(|(_, t)| {
                CGRect::new(CGPoint::new(t.x / w, t.y / h), CGSize::new(t.w / w, t.h / h))
            })
            .collect()
    }

    /// A cell's tiles at the cell's own size, from its top left corner. There are no
    /// gaps, so tiles beside each other share their sides.
    fn cell_tiles(
        &self,
        space: SpaceId,
        workspace: VirtualWorkspaceId,
    ) -> Option<(grid_nav::Rect, Vec<(WindowId, grid_nav::Rect)>)> {
        let size = self.workspaces[workspace].layout_state.active_size()?;
        let layout = self.workspaces.active_layout(space, workspace)?;
        let tiles = self.project_arrangement(
            &self.workspaces[workspace].layout_system,
            layout,
            CGRect::new(CGPoint::new(0.0, 0.0), size),
            &crate::common::config::GapSettings::default(),
            crate::common::config::StackLineReserve::default(),
        );
        let rect =
            |f: CGRect| grid_nav::Rect::new(f.origin.x, f.origin.y, f.size.width, f.size.height);
        Some((
            grid_nav::Rect::new(0.0, 0.0, size.width, size.height),
            tiles.into_iter().map(|(wid, frame)| (wid, rect(frame))).collect(),
        ))
    }

    /// Focus the tile beside the focused one in the current cell, or past the cell's
    /// edge, the tile on the near side of the next cell level with the one left.
    fn focus_tile(
        &mut self,
        window_store: &mut WindowStore,
        space: SpaceId,
        direction: Direction,
    ) -> EventResponse {
        let Some((ws_id, layout)) = self.workspaces.active_layout_for_space(space) else {
            return EventResponse::default();
        };
        let dir = crate::model::virtual_workspace::grid_dir(direction);
        let mut along = None;
        if let Some(focused) = self.focused_tile(space)
            && let Some((_, tiles)) = self.cell_tiles(space, ws_id)
            && let Some(from) = tiles.iter().position(|(wid, _)| *wid == focused)
        {
            let rects: Vec<_> = tiles.iter().map(|(_, r)| *r).collect();
            if let Some(next) = grid_nav::neighbor(&rects, from, dir) {
                let next = tiles[next].0;
                let response = EventResponse {
                    changed: true,
                    focus_window: Some(next),
                    raise_windows: vec![next],
                    ..EventResponse::default()
                };
                self.apply_focus_response(window_store, space, ws_id, layout, &response);
                return response;
            }
            let r = rects[from];
            along = Some(if dir.horizontal() {
                r.y + r.h / 2.0
            } else {
                r.x + r.w / 2.0
            });
        }
        let Some(target) = self.workspaces.grid_neighbor(space, ws_id, direction) else {
            self.grid.edge = Some((space, direction));
            return EventResponse::default();
        };
        let entry = self.cell_tiles(space, target).and_then(|(area, tiles)| {
            let rects: Vec<_> = tiles.iter().map(|(_, r)| *r).collect();
            let along = along.unwrap_or(if dir.horizontal() {
                area.h / 2.0
            } else {
                area.w / 2.0
            });
            let wid = tiles[grid_nav::entered(&rects, area, dir, along)?].0;
            (window_store.workspace_for_window(wid) == Some(target)).then_some(wid)
        });
        let response = self.activate_workspace(window_store, space, target, entry);
        self.record_grid_focus(space, target, &response);
        response
    }

    /// Note the focus a cell switch asks for right away, so the overview and the
    /// next grid command see it before the system reports the focus change.
    fn record_grid_focus(
        &mut self,
        space: SpaceId,
        workspace: VirtualWorkspaceId,
        response: &EventResponse,
    ) {
        if let Some(wid) = response.focus_window {
            self.focused_window = Some(wid);
            self.workspaces.set_last_focused_window(space, workspace, Some(wid));
        }
    }

    /// Swap with the neighboring tile in the current cell, or past the cell's edge,
    /// carry the window into the neighboring cell and follow it.
    fn move_tile(
        &mut self,
        window_store: &mut WindowStore,
        space: SpaceId,
        direction: Direction,
    ) -> EventResponse {
        let Some((ws_id, layout)) = self.workspaces.active_layout_for_space(space) else {
            return EventResponse::default();
        };
        let Some(wid) = self.focused_tile(space) else {
            return EventResponse::default();
        };
        let moved = self.workspaces[ws_id]
            .layout_system
            .edit(layout, LayoutEdit::Move {
                direction,
                has_display_neighbor: false,
            })
            .changed();
        if moved {
            return EventResponse {
                changed: true,
                focus_window: Some(wid),
                ..EventResponse::default()
            };
        }
        let Some(target) = self.workspaces.grid_neighbor(space, ws_id, direction) else {
            self.grid.edge = Some((space, direction));
            return EventResponse::default();
        };
        if !self.relocate_window_to_workspace(
            window_store,
            ws_id,
            (space, target),
            wid,
            WindowRelocation::Directional(direction),
        ) {
            return EventResponse::default();
        }
        self.workspaces.set_last_focused_window(space, ws_id, None);
        let response = self.activate_workspace(window_store, space, target, Some(wid));
        self.record_grid_focus(space, target, &response);
        response
    }
}

#[cfg(test)]
mod tests {
    use objc2_core_foundation::{CGPoint, CGRect, CGSize};

    use super::*;
    use crate::common::config::{LayoutMode, LayoutSettings, VirtualWorkspaceSettings};
    use crate::layout_engine::{LayoutEvent, WindowLayoutInfo};

    /// A window the store admits, observed on `space`.
    fn observe(engine: &mut LayoutEngine, store: &mut WindowStore, space: SpaceId, wid: WindowId) {
        let frame = CGRect::new(CGPoint::ZERO, CGSize::new(400.0, 300.0));
        let mut state: crate::model::reactor::WindowState =
            crate::actor::reactor::testing::make_window_info(frame, None, "Window", None).into();
        state.is_manageable = true;
        store.insert_window(wid, state);
        let info = window_layout_info(wid, frame.size);
        let _ = engine.handle_event(
            store,
            LayoutEvent::windows_observed(space, wid.pid, vec![info], None),
        );
    }

    fn window_layout_info(window_id: WindowId, current_size: CGSize) -> WindowLayoutInfo {
        WindowLayoutInfo {
            window_id,
            title: None,
            ax_role: None,
            ax_subrole: None,
            is_resizable: true,
            current_size,
            min_size: None,
            max_size: None,
        }
    }

    #[test]
    fn grid_commands_cross_cell_edges() {
        let settings = VirtualWorkspaceSettings {
            default_workspace_count: 9,
            grid_layout: Some(crate::common::config::GridLayout::new(3, 3)),
            default_workspace: 4,
            ..Default::default()
        };
        let layout_settings = LayoutSettings {
            mode: LayoutMode::Bsp,
            ..Default::default()
        };
        let mut engine = LayoutEngine::new(&settings, &layout_settings);
        let mut window_store = WindowStore::default();
        let space = SpaceId::new(90);
        let screen = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(1920.0, 1080.0));
        let _ =
            engine.handle_event(&mut window_store, LayoutEvent::SpaceExposed(space, screen.size));
        let cell = |engine: &mut LayoutEngine, index: usize| {
            engine.workspaces_mut().workspace_id_at(space, Some(index)).unwrap()
        };
        let center = cell(&mut engine, 4);
        assert_eq!(engine.workspaces().active_workspace(space), Some(center));

        let left = WindowId::new(90, 1);
        let right = WindowId::new(90, 2);
        for wid in [left, right] {
            observe(&mut engine, &mut window_store, space, wid);
        }
        let _ = engine.handle_event(&mut window_store, LayoutEvent::WindowFocused(space, left));
        let grid = |engine: &mut LayoutEngine, store: &mut WindowStore, command| {
            engine.handle_virtual_workspace_command(store, space, &command)
        };

        // The map draws the cell's two tiles as its halves.
        let mut shares = engine.cell_tile_shares(space, center);
        shares.sort_by(|a, b| a.origin.x.total_cmp(&b.origin.x));
        assert_eq!(shares.len(), 2);
        assert_eq!((shares[0].origin.x, shares[0].size.width), (0.0, 0.5));
        assert_eq!((shares[1].origin.x, shares[1].size.height), (0.5, 1.0));
        let corner = cell(&mut engine, 0);
        assert!(
            engine.cell_tile_shares(space, corner).is_empty(),
            "an empty cell"
        );

        // Inside the cell, focus moves between tiles.
        let response = grid(
            &mut engine,
            &mut window_store,
            LayoutCommand::Focus(Direction::Right),
        );
        assert_eq!(response.focus_window, Some(right));
        assert_eq!(engine.workspaces().active_workspace(space), Some(center));

        // Past the cell's edge, it moves to the neighboring cell.
        let response = grid(
            &mut engine,
            &mut window_store,
            LayoutCommand::Focus(Direction::Right),
        );
        assert!(response.changed);
        assert_eq!(
            engine.workspaces().active_workspace(space),
            Some(cell(&mut engine, 5))
        );
        assert_eq!(response.focus_window, None, "the neighboring cell is empty");

        // Coming back enters on the near edge: the right tile.
        let response = grid(
            &mut engine,
            &mut window_store,
            LayoutCommand::Focus(Direction::Left),
        );
        assert_eq!(engine.workspaces().active_workspace(space), Some(center));
        assert_eq!(response.focus_window, Some(right));
        let _ = engine.handle_event(&mut window_store, LayoutEvent::WindowFocused(space, right));

        // Carrying the window: first it swaps within the cell, then it leaves.
        let response = grid(
            &mut engine,
            &mut window_store,
            LayoutCommand::MoveTile(Direction::Left),
        );
        assert_eq!(response.focus_window, Some(right));
        assert_eq!(engine.workspaces().active_workspace(space), Some(center));
        let response = grid(
            &mut engine,
            &mut window_store,
            LayoutCommand::MoveTile(Direction::Left),
        );
        let west = cell(&mut engine, 3);
        assert_eq!(engine.workspaces().active_workspace(space), Some(west));
        assert_eq!(response.focus_window, Some(right));
        assert_eq!(window_store.workspace_for_window(right), Some(west));
        assert_eq!(window_store.workspace_for_window(left), Some(center));

        // The grid does not wrap.
        let response = grid(
            &mut engine,
            &mut window_store,
            LayoutCommand::GoToCell(Direction::Left),
        );
        assert!(!response.changed);
        assert_eq!(engine.workspaces().active_workspace(space), Some(west));
        let _ = grid(
            &mut engine,
            &mut window_store,
            LayoutCommand::GoToCell(Direction::Up),
        );
        let response = grid(
            &mut engine,
            &mut window_store,
            LayoutCommand::GoToCell(Direction::Up),
        );
        assert!(!response.changed);
        assert_eq!(
            engine.workspaces().active_workspace(space),
            Some(cell(&mut engine, 0))
        );
    }

    #[test]
    fn focus_enters_the_next_cell_level_with_the_tile_left() {
        let settings = VirtualWorkspaceSettings {
            default_workspace_count: 9,
            grid_layout: Some(crate::common::config::GridLayout::new(3, 3)),
            default_workspace: 4,
            ..Default::default()
        };
        let layout_settings = LayoutSettings {
            mode: LayoutMode::Bsp,
            ..Default::default()
        };
        let mut engine = LayoutEngine::new(&settings, &layout_settings);
        let mut store = WindowStore::default();
        let space = SpaceId::new(91);
        let screen = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(1920.0, 1080.0));
        let _ = engine.handle_event(&mut store, LayoutEvent::SpaceExposed(space, screen.size));
        let open = |engine: &mut LayoutEngine, store: &mut WindowStore, idx: u32| {
            let wid = WindowId::new(91, idx);
            observe(engine, store, space, wid);
            let _ = engine.handle_event(store, LayoutEvent::WindowFocused(space, wid));
            wid
        };
        let grid = |engine: &mut LayoutEngine, store: &mut WindowStore, command| {
            engine.handle_virtual_workspace_command(store, space, &command)
        };
        let cell = |engine: &mut LayoutEngine, index: usize| {
            engine.workspaces_mut().workspace_id_at(space, Some(index)).unwrap()
        };

        // Above: a | b.
        let _ = grid(&mut engine, &mut store, LayoutCommand::GoToCell(Direction::Up));
        let a = open(&mut engine, &mut store, 1);
        let b = open(&mut engine, &mut store, 2);
        // The center: d | (e / f), each new window halving the focused tile.
        let _ = grid(&mut engine, &mut store, LayoutCommand::GoToCell(Direction::Down));
        let d = open(&mut engine, &mut store, 3);
        let e = open(&mut engine, &mut store, 4);
        let f = open(&mut engine, &mut store, 5);
        let center = cell(&mut engine, 4);
        let focus = |engine: &mut LayoutEngine, store: &mut WindowStore, wid| {
            let _ = engine.handle_event(store, LayoutEvent::WindowFocused(space, wid));
        };

        // Inside the cell, by the tiles' sides.
        focus(&mut engine, &mut store, e);
        let response = grid(&mut engine, &mut store, LayoutCommand::Focus(Direction::Down));
        assert_eq!(response.focus_window, Some(f));
        let response = grid(&mut engine, &mut store, LayoutCommand::Focus(Direction::Left));
        assert_eq!(response.focus_window, Some(d));
        assert_eq!(engine.workspaces().active_workspace(space), Some(center));

        // Up from the left tile comes into the left one above; from the right, the right.
        let response = grid(&mut engine, &mut store, LayoutCommand::Focus(Direction::Up));
        assert_eq!(
            engine.workspaces().active_workspace(space),
            Some(cell(&mut engine, 1))
        );
        assert_eq!(response.focus_window, Some(a));
        let _ = grid(&mut engine, &mut store, LayoutCommand::GoToCell(Direction::Down));
        focus(&mut engine, &mut store, e);
        let response = grid(&mut engine, &mut store, LayoutCommand::Focus(Direction::Up));
        assert_eq!(response.focus_window, Some(b));
    }

    #[test]
    fn grids_hold_cells_and_remember_where_they_were() {
        let settings = VirtualWorkspaceSettings {
            grid_layout: Some(crate::common::config::GridLayout::new(3, 3)),
            default_workspace: 4,
            workspace_names: Vec::new(),
            ..Default::default()
        };
        let layout_settings = LayoutSettings {
            mode: LayoutMode::Bsp,
            ..Default::default()
        };
        let mut engine = LayoutEngine::new(&settings, &layout_settings);
        let mut store = WindowStore::default();
        let space = SpaceId::new(92);
        let screen = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(1920.0, 1080.0));
        let _ = engine.handle_event(&mut store, LayoutEvent::SpaceExposed(space, screen.size));
        let cell = |engine: &mut LayoutEngine, index: usize| {
            engine.workspaces_mut().workspace_id_at(space, Some(index)).unwrap()
        };
        let run = |engine: &mut LayoutEngine, store: &mut WindowStore, command| {
            engine.handle_virtual_workspace_command(store, space, &command)
        };
        let active = |engine: &LayoutEngine| engine.workspaces().active_workspace(space);

        assert_eq!(
            engine.workspaces_mut().list_workspaces(space).len(),
            81,
            "9 grids of 9 cells"
        );
        assert_eq!(engine.workspaces_mut().list_workspaces(space)[13].1, "2·0,0");
        assert_eq!(active(&engine), Some(cell(&mut engine, 4)), "grid 1, center");

        // Cells never lead into the next grid.
        let _ = run(
            &mut engine,
            &mut store,
            LayoutCommand::GoToCell(Direction::Right),
        );
        assert_eq!(active(&engine), Some(cell(&mut engine, 5)));
        assert_eq!(engine.take_grid_edge(), None, "a move that went somewhere");
        let edge = run(
            &mut engine,
            &mut store,
            LayoutCommand::GoToCell(Direction::Right),
        );
        assert!(!edge.changed, "grid 1's right edge, not grid 2");
        assert_eq!(engine.take_grid_edge(), Some((space, Direction::Right)));
        assert_eq!(engine.take_grid_edge(), None, "told once");

        // A grid opens at its center, and comes back to the cell it was left on.
        let _ = run(&mut engine, &mut store, LayoutCommand::Grid(2));
        assert_eq!(active(&engine), Some(cell(&mut engine, 13)));
        let _ = run(&mut engine, &mut store, LayoutCommand::GoToCell(Direction::Up));
        assert_eq!(active(&engine), Some(cell(&mut engine, 10)));
        let _ = run(&mut engine, &mut store, LayoutCommand::Grid(1));
        assert_eq!(
            active(&engine),
            Some(cell(&mut engine, 5)),
            "grid 1 where it was left"
        );
        let _ = run(&mut engine, &mut store, LayoutCommand::Grid(2));
        assert_eq!(active(&engine), Some(cell(&mut engine, 10)));
        let _ = run(&mut engine, &mut store, LayoutCommand::FocusDefaultCell);
        assert_eq!(
            active(&engine),
            Some(cell(&mut engine, 13)),
            "this grid's center"
        );
        let nothing = run(&mut engine, &mut store, LayoutCommand::Grid(10));
        assert!(!nothing.changed, "there are nine grids");

        // A cell by its place: x,y from the middle, y upward, in the grid on
        // screen or in another.
        let at = |x, y, grid| {
            LayoutCommand::Cell(rift_protocol::CellTarget {
                at: rift_protocol::CellAt::new(x, y),
                grid,
            })
        };
        let _ = run(&mut engine, &mut store, at(1, -1, None));
        assert_eq!(
            active(&engine),
            Some(cell(&mut engine, 17)),
            "grid 2's bottom right"
        );
        let _ = run(&mut engine, &mut store, at(-1, 1, Some(1)));
        assert_eq!(active(&engine), Some(cell(&mut engine, 0)), "grid 1's top left");
        let _ = run(&mut engine, &mut store, at(1, 0, None));
        assert_eq!(active(&engine), Some(cell(&mut engine, 5)), "now in grid 1");
        let outside = run(&mut engine, &mut store, at(2, 0, None));
        assert!(!outside.changed, "past the grid's edge");
        let _ = run(&mut engine, &mut store, at(0, 0, Some(2)));
        assert_eq!(active(&engine), Some(cell(&mut engine, 13)));

        // A window sent to a grid lands on that grid's current cell; focus stays.
        let wid = WindowId::new(92, 1);
        observe(&mut engine, &mut store, space, wid);
        let _ = engine.handle_event(&mut store, LayoutEvent::WindowFocused(space, wid));
        let _ = run(&mut engine, &mut store, LayoutCommand::SendToGrid(1));
        assert_eq!(store.workspace_for_window(wid), Some(cell(&mut engine, 5)));
        assert_eq!(
            active(&engine),
            Some(cell(&mut engine, 13)),
            "focus stays in grid 2"
        );

        // A window sent to a cell by its place goes there; the view stays.
        let send = |x, y, grid, window_id| LayoutCommand::SendToCell {
            cell: rift_protocol::CellTarget {
                at: rift_protocol::CellAt::new(x, y),
                grid,
            },
            window_id,
        };
        let _ = run(
            &mut engine,
            &mut store,
            send(-1, -1, Some(3), Some(wid.idx.get())),
        );
        assert_eq!(
            store.workspace_for_window(wid),
            Some(cell(&mut engine, 24)),
            "grid 3's bottom left"
        );
        assert_eq!(active(&engine), Some(cell(&mut engine, 13)), "the view stays");
        let outside = run(&mut engine, &mut store, send(0, 2, Some(1), Some(wid.idx.get())));
        assert!(!outside.changed, "past the grid's edge");
        assert_eq!(store.workspace_for_window(wid), Some(cell(&mut engine, 24)));
        let _ = run(&mut engine, &mut store, send(1, 0, Some(1), Some(wid.idx.get())));
        assert_eq!(
            store.workspace_for_window(wid),
            Some(cell(&mut engine, 5)),
            "back for what follows"
        );

        // The window focused before is reached wherever it is, and back again.
        let other = WindowId::new(92, 2);
        observe(&mut engine, &mut store, space, other);
        let _ = engine.handle_event(&mut store, LayoutEvent::WindowFocused(space, other));
        let back = run(&mut engine, &mut store, LayoutCommand::FocusRecentWindow);
        assert_eq!(
            active(&engine),
            Some(cell(&mut engine, 5)),
            "the sent window's cell"
        );
        assert_eq!(back.focus_window, Some(wid));
        let _ = engine.handle_event(&mut store, LayoutEvent::WindowFocused(space, wid));
        let again = run(&mut engine, &mut store, LayoutCommand::FocusRecentWindow);
        assert_eq!(active(&engine), Some(cell(&mut engine, 13)));
        assert_eq!(again.focus_window, Some(other));

        // In the same cell too.
        let third = WindowId::new(93, 3);
        observe(&mut engine, &mut store, space, third);
        let _ = engine.handle_event(&mut store, LayoutEvent::WindowFocused(space, other));
        let _ = engine.handle_event(&mut store, LayoutEvent::WindowFocused(space, third));
        let same = run(&mut engine, &mut store, LayoutCommand::FocusRecentWindow);
        assert_eq!(active(&engine), Some(cell(&mut engine, 13)));
        assert_eq!((same.focus_window, same.changed), (Some(other), true));
    }
}
