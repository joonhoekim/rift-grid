//! The grid buttons of a grid Overview, under the menu bar: a row per display,
//! its name and then the grids on it. Dragging a button onto another display's
//! row hands the grid to that display. Right-clicking one opens a row of the
//! numbers 1 to 9 under the bar, to give the grid another number.

use cgs::compositor::with_disabled_actions;

use super::*;

/// Whether a grid is on screen, and where.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shown {
    /// On the display this bar is drawn on.
    Here,
    /// On another display.
    Elsewhere,
    No,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BarButton {
    /// 0-based.
    pub(crate) grid: usize,
    pub(crate) shown: Shown,
    /// "+": a grid on no display yet, to come up on this display.
    pub(crate) new: bool,
}

/// A display's grids.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BarGroup {
    pub(crate) display: String,
    pub(crate) name: String,
    pub(crate) buttons: Vec<BarButton>,
}

const BUTTON: CGSize = CGSize { width: 34.0, height: 26.0 };
const BUTTON_GAP: f64 = 6.0;
const ROW_GAP: f64 = 4.0;
const PAD: f64 = 5.0;
const NAME_WIDTH: f64 = 150.0;
/// Below the menu bar.
const TOP_GAP: f64 = 10.0;
/// How far beside the bar a dropped button still counts as on a row.
const DROP_SLACK: f64 = 24.0;

/// The bar's frame in a parent `width` wide with `top` free at the top, and
/// within it each row's frame and its buttons' frames, for rows of `counts`
/// buttons.
fn layout(width: f64, top: f64, counts: &[usize]) -> (CGRect, Vec<CGRect>, Vec<Vec<CGRect>>) {
    let widest = counts.iter().copied().max().unwrap_or(0) as f64;
    let inner = NAME_WIDTH + widest * (BUTTON.width + BUTTON_GAP);
    let mut rows = Vec::new();
    let mut buttons = Vec::new();
    for (i, &count) in counts.iter().enumerate() {
        let y = PAD + i as f64 * (BUTTON.height + ROW_GAP);
        rows.push(rect(
            PAD / 2.0,
            y - ROW_GAP / 2.0,
            inner + PAD,
            BUTTON.height + ROW_GAP,
        ));
        buttons.push(
            (0..count)
                .map(|j| {
                    rect(
                        PAD + NAME_WIDTH + j as f64 * (BUTTON.width + BUTTON_GAP),
                        y,
                        BUTTON.width,
                        BUTTON.height,
                    )
                })
                .collect(),
        );
    }
    let height = 2.0 * PAD + counts.len() as f64 * (BUTTON.height + ROW_GAP) - ROW_GAP;
    let bar_width = inner - BUTTON_GAP + 2.0 * PAD;
    let bar = rect(
        ((width - bar_width) / 2.0).round(),
        top + TOP_GAP,
        bar_width,
        height,
    );
    (bar, rows, buttons)
}

/// How much of the top of a parent the bar takes, menu bar included, for
/// `rows` displays.
pub(crate) fn bar_bottom(top: f64, rows: usize) -> f64 {
    top + TOP_GAP + 2.0 * PAD + rows as f64 * (BUTTON.height + ROW_GAP) - ROW_GAP
}

pub(crate) struct GridBar {
    groups: Vec<BarGroup>,
    frame: CGRect,
    rows: Vec<CGRect>,
    frames: Vec<Vec<CGRect>>,
    layer: Retained<CALayer>,
    cells: Vec<Vec<Retained<CALayer>>>,
    target: Retained<CALayer>,
    ghost: Option<Retained<CALayer>>,
    /// A button pressed: its row and place, where the pointer went down, and
    /// whether it has moved far enough to be a drag.
    pressed: Option<((usize, usize), CGPoint, bool)>,
    /// A button right-clicked: its row and place, and where the pointer went down.
    secondary: Option<((usize, usize), CGPoint)>,
    picker: Option<Picker>,
    scale: f64,
}

/// The numbers a grid can take, under the bar. While there is one, the number
/// keys pick from it.
struct Picker {
    /// The grid (0-based) being renumbered.
    grid: usize,
    layer: Retained<CALayer>,
    /// Each number's frame, in the bar.
    frames: Vec<CGRect>,
}

impl Drop for Picker {
    fn drop(&mut self) { crate::ui::grid_motion::set_grid_numbers_open(false); }
}

const PICK: CGSize = CGSize { width: 28.0, height: 24.0 };
const PICK_GAP: f64 = 4.0;

/// Where the numbers go for a button at `button`, in a bar `bar` in its
/// parent: under the bar, centered on the button, kept in the parent `width`
/// wide. The row's frame and each number's, in the bar.
fn picker_layout(bar: CGRect, button: CGRect, width: f64) -> (CGRect, Vec<CGRect>) {
    let count = GRID_COUNT as f64;
    let row_width = 2.0 * PAD + count * PICK.width + (count - 1.0) * PICK_GAP;
    let mid = button.origin.x + button.size.width / 2.0;
    let x = (mid - row_width / 2.0)
        .min(width - bar.origin.x - row_width - PAD)
        .max(PAD - bar.origin.x);
    let row = rect(x, bar.size.height + 6.0, row_width, PICK.height + 2.0 * PAD);
    let frames = (0..GRID_COUNT)
        .map(|i| {
            rect(
                PAD + i as f64 * (PICK.width + PICK_GAP),
                PAD,
                PICK.width,
                PICK.height,
            )
        })
        .collect();
    (row, frames)
}

/// How far the pointer goes before pressing a button becomes dragging it.
const DRAG_START: f64 = 4.0;

impl GridBar {
    /// Draw `groups` in `parent`, a layer with its origin at the top left,
    /// below the first `top` points.
    pub(crate) fn new(parent: &CALayer, top: f64, groups: Vec<BarGroup>, scale: f64) -> Self {
        let counts: Vec<_> = groups.iter().map(|g| g.buttons.len()).collect();
        let (frame, rows, frames) = layout(parent.bounds().size.width, top, &counts);
        let layer = CALayer::layer();
        let target = CALayer::layer();
        let mut cells = Vec::new();
        with_disabled_actions(|| {
            layer.setFrame(frame);
            layer.setContentsScale(scale);
            layer.setZPosition(20.0);
            layer.setCornerRadius(10.0);
            layer.setBackgroundColor(Some(&color(0.06, 0.06, 0.08, 0.78)));
            target.setCornerRadius(8.0);
            target.setBackgroundColor(Some(&color(1.0, 1.0, 1.0, 0.16)));
            target.setOpacity(0.0);
            layer.addSublayer(&target);
            for (group, (row, frames)) in groups.iter().zip(rows.iter().zip(&frames)) {
                let name = label(
                    &layer,
                    &group.name,
                    rect(
                        PAD + 4.0,
                        row.origin.y + (row.size.height - 16.0) / 2.0,
                        NAME_WIDTH - 12.0,
                        16.0,
                    ),
                    scale,
                );
                unsafe {
                    name.setAlignmentMode(objc2_quartz_core::kCAAlignmentLeft);
                    name.setTruncationMode(objc2_quartz_core::kCATruncationEnd);
                }
                name.setFontSize(12.0);
                name.setForegroundColor(Some(&color(1.0, 1.0, 1.0, 0.7)));
                let row: Vec<_> = group
                    .buttons
                    .iter()
                    .zip(frames)
                    .map(|(button, &frame)| {
                        let cell = button_layer(button, frame, scale);
                        layer.addSublayer(&cell);
                        cell
                    })
                    .collect();
                cells.push(row);
            }
            parent.addSublayer(&layer);
        });
        Self {
            groups,
            frame,
            rows,
            frames,
            layer,
            cells,
            target,
            ghost: None,
            pressed: None,
            secondary: None,
            picker: None,
            scale,
        }
    }

    pub(crate) fn groups(&self) -> &[BarGroup] { &self.groups }

    pub(crate) fn remove(&self) { with_disabled_actions(|| self.layer.removeFromSuperlayer()); }

    /// Whether `local`, a point in the parent, is on the bar or its numbers.
    pub(crate) fn contains(&self, local: CGPoint) -> bool {
        contains(self.frame, local) || self.picker_frame().is_some_and(|f| contains(f, local))
    }

    /// The numbers' row, in the parent.
    fn picker_frame(&self) -> Option<CGRect> {
        let frame = self.picker.as_ref()?.layer.frame();
        Some(rect(
            frame.origin.x + self.frame.origin.x,
            frame.origin.y + self.frame.origin.y,
            frame.size.width,
            frame.size.height,
        ))
    }

    /// Note a right-click going down at `local`: false when it is on no
    /// grid's button.
    pub(crate) fn press_secondary(&mut self, local: CGPoint) -> bool {
        let Some(button) =
            self.button_at(local).filter(|&b| self.button(b).is_some_and(|b| !b.new))
        else {
            return false;
        };
        self.secondary = Some((button, local));
        true
    }

    pub(crate) fn is_pressed_secondary(&self) -> bool { self.secondary.is_some() }

    /// Let a right-click go at `local`: on the button it went down on, that
    /// grid's numbers open.
    pub(crate) fn release_secondary(&mut self, local: CGPoint) {
        let Some((from, start)) = self.secondary.take() else {
            return;
        };
        if (local.x - start.x).hypot(local.y - start.y) > DRAG_START
            || self.button_at(local) != Some(from)
        {
            return;
        }
        let Some(grid) = self.button(from).map(|b| b.grid) else {
            return;
        };
        self.open_picker(grid, self.frames[from.0][from.1]);
    }

    /// Show the numbers grid `grid` (0-based) can take, under its button at
    /// `button`: its own lit, those other grids have outlined, as a number taken
    /// is traded.
    fn open_picker(&mut self, grid: usize, button: CGRect) {
        self.close_picker();
        let parent_width = self.layer.superlayer().map_or(0.0, |p| p.bounds().size.width);
        let (row, frames) = picker_layout(self.frame, button, parent_width);
        let taken: Vec<usize> = self
            .groups
            .iter()
            .flat_map(|g| &g.buttons)
            .filter(|b| !b.new)
            .map(|b| b.grid)
            .collect();
        let layer = CALayer::layer();
        with_disabled_actions(|| {
            layer.setFrame(row);
            layer.setContentsScale(self.scale);
            layer.setCornerRadius(10.0);
            layer.setBackgroundColor(Some(&color(0.06, 0.06, 0.08, 0.9)));
            for (number, &frame) in frames.iter().enumerate() {
                let shown = if number == grid {
                    Shown::Here
                } else if taken.contains(&number) {
                    Shown::Elsewhere
                } else {
                    Shown::No
                };
                let button = BarButton {
                    grid: number,
                    shown,
                    new: false,
                };
                layer.addSublayer(&button_layer(&button, frame, self.scale));
            }
            self.layer.addSublayer(&layer);
        });
        self.picker = Some(Picker { grid, layer, frames });
        crate::ui::grid_motion::set_grid_numbers_open(true);
    }

    /// The grid (0-based) whose numbers are open.
    pub(crate) fn picker_grid(&self) -> Option<usize> { self.picker.as_ref().map(|p| p.grid) }

    pub(crate) fn has_picker(&self) -> bool { self.picker.is_some() }

    pub(crate) fn close_picker(&mut self) {
        if let Some(picker) = self.picker.take() {
            with_disabled_actions(|| picker.layer.removeFromSuperlayer());
        }
    }

    /// The grid being renumbered and the number (both 0-based) at `local`.
    pub(crate) fn picked(&self, local: CGPoint) -> Option<(usize, usize)> {
        let picker = self.picker.as_ref()?;
        let frame = self.picker_frame()?;
        let p = CGPoint::new(local.x - frame.origin.x, local.y - frame.origin.y);
        let number = picker.frames.iter().position(|f| contains(*f, p))?;
        Some((picker.grid, number))
    }

    /// How deep the top edge that pans the overview under a dragged window is
    /// at `x`, for an edge `edge` deep elsewhere.
    pub(crate) fn top_pan_edge(&self, x: f64, edge: f64) -> f64 {
        top_pan_edge(self.frame, x, edge)
    }

    fn within(&self, local: CGPoint) -> CGPoint {
        CGPoint::new(local.x - self.frame.origin.x, local.y - self.frame.origin.y)
    }

    /// The button at `local`: its row and place.
    pub(crate) fn button_at(&self, local: CGPoint) -> Option<(usize, usize)> {
        let p = self.within(local);
        self.frames.iter().enumerate().find_map(|(row, frames)| {
            frames.iter().position(|f| contains(*f, p)).map(|index| (row, index))
        })
    }

    pub(crate) fn button(&self, (row, index): (usize, usize)) -> Option<&BarButton> {
        self.groups.get(row)?.buttons.get(index)
    }

    /// The row under `local`, give or take a little beside the bar.
    pub(crate) fn row_at(&self, local: CGPoint) -> Option<usize> {
        let p = self.within(local);
        if p.x < -DROP_SLACK || p.x > self.frame.size.width + DROP_SLACK {
            return None;
        }
        self.rows
            .iter()
            .position(|r| p.y >= r.origin.y && p.y <= r.origin.y + r.size.height)
    }

    /// Outline the button of grid `grid`, where a dragged window would go.
    pub(crate) fn outline(&self, grid: Option<usize>) {
        with_disabled_actions(|| {
            for (cell, button) in
                self.cells.iter().flatten().zip(self.groups.iter().flat_map(|g| &g.buttons))
            {
                let on = Some(button.grid) == grid;
                cell.setBorderWidth(if on || button.shown == Shown::Elsewhere {
                    1.5
                } else {
                    0.0
                });
                if on {
                    cell.setBorderColor(Some(&color(1.0, 1.0, 1.0, 0.9)));
                } else {
                    cell.setBorderColor(Some(&NSColor::controlAccentColor().CGColor()));
                }
            }
        });
    }

    /// Note a button pressed at `local`; false when there is none.
    pub(crate) fn press(&mut self, local: CGPoint) -> bool {
        let Some(button) = self.button_at(local) else {
            return false;
        };
        self.pressed = Some((button, local, false));
        true
    }

    pub(crate) fn is_pressed(&self) -> bool { self.pressed.is_some() }

    /// Carry the pressed button to `local`, showing the row it would go to.
    pub(crate) fn drag(&mut self, local: CGPoint) {
        let Some((from, start, moved)) = self.pressed.as_mut() else {
            return;
        };
        *moved |= (local.x - start.x).hypot(local.y - start.y) > DRAG_START;
        if !*moved {
            return;
        }
        let from = *from;
        let Some(button) = self.button(from).cloned() else {
            return;
        };
        let p = self.within(local);
        let target = self.row_at(local).filter(|&r| r != from.0 && !button.new);
        with_disabled_actions(|| {
            let ghost = self.ghost.get_or_insert_with(|| {
                let ghost =
                    button_layer(&button, rect(0.0, 0.0, BUTTON.width, BUTTON.height), self.scale);
                ghost.setZPosition(10.0);
                ghost.setOpacity(0.9);
                self.layer.addSublayer(&ghost);
                if let Some(cell) = self.cells.get(from.0).and_then(|row| row.get(from.1)) {
                    cell.setOpacity(0.35);
                }
                ghost
            });
            ghost.setFrame(rect(
                p.x - BUTTON.width / 2.0,
                p.y - BUTTON.height / 2.0,
                BUTTON.width,
                BUTTON.height,
            ));
            match target {
                Some(r) => {
                    self.target.setFrame(self.rows[r]);
                    self.target.setOpacity(1.0);
                }
                None => self.target.setOpacity(0.0),
            }
        });
    }

    /// Let go of the pressed button at `local`: the button, and the display it
    /// was dropped on when it was dragged to another row.
    pub(crate) fn release(&mut self, local: CGPoint) -> Option<(BarButton, Option<String>)> {
        let (from, _, moved) = self.pressed.take()?;
        with_disabled_actions(|| {
            if let Some(ghost) = self.ghost.take() {
                ghost.removeFromSuperlayer();
            }
            self.target.setOpacity(0.0);
            for cell in self.cells.iter().flatten() {
                cell.setOpacity(1.0);
            }
        });
        let button = self.button(from)?.clone();
        let to = moved
            .then(|| self.row_at(local))
            .flatten()
            .filter(|&r| r != from.0 && !button.new)
            .map(|r| self.groups[r].display.clone());
        // A drag that comes back to no other row is no click either.
        if moved && to.is_none() {
            return None;
        }
        Some((button, to))
    }
}

fn button_layer(button: &BarButton, frame: CGRect, scale: f64) -> Retained<CALayer> {
    let cell = layer(frame, scale);
    cell.setCornerRadius(6.0);
    match button.shown {
        Shown::Here => {
            cell.setBackgroundColor(Some(&NSColor::controlAccentColor().CGColor()));
        }
        Shown::Elsewhere => {
            cell.setBackgroundColor(Some(&color(1.0, 1.0, 1.0, 0.1)));
            cell.setBorderWidth(1.5);
            cell.setBorderColor(Some(&NSColor::controlAccentColor().CGColor()));
        }
        Shown::No => cell.setBackgroundColor(Some(&color(1.0, 1.0, 1.0, 0.1))),
    }
    let text = if button.new {
        "+".to_owned()
    } else {
        (button.grid + 1).to_string()
    };
    let number = label(
        &cell,
        &text,
        rect(0.0, (frame.size.height - 16.0) / 2.0, frame.size.width, 16.0),
        scale,
    );
    unsafe { number.setAlignmentMode(objc2_quartz_core::kCAAlignmentCenter) };
    number.setFontSize(13.0);
    let alpha = if button.shown == Shown::Here {
        1.0
    } else {
        0.85
    };
    number.setForegroundColor(Some(&color(1.0, 1.0, 1.0, alpha)));
    cell
}

/// Over the bar and a little beside it, only the strip above the bar pans, so
/// that a window carried up to a grid button does not pan the overview away.
fn top_pan_edge(bar: CGRect, x: f64, edge: f64) -> f64 {
    if x < bar.origin.x - DROP_SLACK || x > bar.origin.x + bar.size.width + DROP_SLACK {
        edge
    } else {
        edge.min(bar.origin.y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn displays_stack_in_rows_under_the_menu_bar() {
        let (bar, rows, buttons) = layout(1000.0, 30.0, &[3, 2]);
        assert!(
            (bar.origin.x + bar.size.width / 2.0 - 500.0).abs() <= 0.5,
            "centered"
        );
        assert_eq!(bar.origin.y, 30.0 + TOP_GAP);
        assert!((bar.origin.y + bar.size.height - bar_bottom(30.0, 2)).abs() < 1e-9);
        assert_eq!((buttons[0].len(), buttons[1].len()), (3, 2));
        assert!(rows[0].origin.y + rows[0].size.height <= rows[1].origin.y + 1e-9);
        assert_eq!(buttons[0][0].origin.x, buttons[1][0].origin.x, "buttons line up");
        let last = buttons[0][2];
        assert!((bar.size.width - (last.origin.x + last.size.width) - PAD).abs() < 1e-9);
    }

    #[test]
    fn the_numbers_open_under_the_bar_and_stay_on_screen() {
        let (bar, _, buttons) = layout(1000.0, 30.0, &[3]);
        let (row, frames) = picker_layout(bar, buttons[0][1], 1000.0);
        assert_eq!(frames.len(), GRID_COUNT);
        assert!(row.origin.y >= bar.size.height, "under the bar");
        let mid = |r: CGRect| r.origin.x + r.size.width / 2.0;
        assert!((mid(row) - mid(buttons[0][1])).abs() < 1e-9, "under the button");
        let last = frames[GRID_COUNT - 1];
        assert!((row.size.width - (last.origin.x + last.size.width) - PAD).abs() < 1e-9);

        // On a narrow parent the row is pushed back in from either edge.
        let (bar, _, buttons) = layout(320.0, 30.0, &[1]);
        let (row, _) = picker_layout(bar, buttons[0][0], 320.0);
        assert!(bar.origin.x + row.origin.x >= PAD - 1e-9);
        let (row, _) = picker_layout(bar, buttons[0][0], 200.0);
        assert!(bar.origin.x + row.origin.x >= PAD - 1e-9, "the left edge wins");
    }

    #[test]
    fn only_the_strip_above_the_bar_pans_over_it() {
        let (bar, _, _) = layout(1000.0, 30.0, &[3]);
        let edge = 64.0;
        let middle = bar.origin.x + bar.size.width / 2.0;
        assert_eq!(top_pan_edge(bar, middle, edge), bar.origin.y);
        assert_eq!(top_pan_edge(bar, bar.origin.x - DROP_SLACK, edge), bar.origin.y);
        assert_eq!(top_pan_edge(bar, bar.origin.x - DROP_SLACK - 1.0, edge), edge);
        assert_eq!(
            top_pan_edge(bar, bar.origin.x + bar.size.width + DROP_SLACK + 1.0, edge),
            edge
        );
    }
}
