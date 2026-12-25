//! The Grid page: the grids' size and where a display starts. rift-grid takes a
//! new size only when it starts, so the page says when the size running is
//! another one, and can restart rift-grid.

use std::process::Command;

use cgs::ui::controls::Button;
use cgs::ui::layout::{HStack, Spacer, VStack};
use cgs::ui::settings::{Section, SettingsPage, SettingsRow, ValidationMessage};
use cgs::ui::text::{Caption, Label};
use cgs::ui::window::Alert;
use objc2_app_kit::{NSAlertFirstButtonReturn, NSLayoutAttribute};

use super::*;
use crate::common::config::{GRID_COUNT, GridSettings};

/// Rows and columns, none without a grid.
pub type Shape = Option<(usize, usize)>;

pub(super) fn grid(ui: Ui, model: &Rc<Model>) -> Page {
    let mut f = FormBuilder::new(ui, model);
    f.tooltips = true;
    let rows = side_popup(&mut f, "rows", |grid| grid.rows, GridSettings::set_rows);
    let columns = side_popup(&mut f, "columns", |grid| grid.columns, GridSettings::set_columns);
    let start = f.field("start", |s| &s.settings.grid, |s| &mut s.settings.grid);
    let size = Rc::new(Caption::new(&ui, ""));
    f.sync_when(
        &size,
        |s| s.settings.grid.shape(),
        |size, shape| size.set_text(&size_text(*shape)),
    );
    let notice = restart_notice(&mut f, ui, model);
    let section = Section::new(&ui, "Grid")
        .description(
            "A grid is a block of cells, and each cell is a workspace. Each of the number \
             keys 1 to 9 has its own grid, and all nine have the rows and columns set here. \
             Sides are odd, so every grid has a center cell. Cells are named in the config \
             file ([settings.grid] names, names_2 to names_9); upstream's default workspace \
             and workspace names are not used.",
        )
        .row(rows)
        .row(columns.description_view(size))
        .row(start)
        .footer(notice);
    f.finish(SettingsPage::new(&ui, "").section(section))
}

/// Rows or columns: only the sizes a grid can have. Off, for either, is no grid.
fn side_popup(
    f: &mut FormBuilder,
    key: &'static str,
    get: fn(&GridSettings) -> usize,
    set: fn(&mut GridSettings, usize),
) -> SettingsRow {
    let field = GridSettings::field(key).expect("a setting of the grid");
    let labels: Vec<_> = GridSettings::sides()
        .map(|n| (if n == 0 { "Off".into() } else { n.to_string() }, n))
        .collect();
    let row = f.popup(
        field.title,
        labels.iter().map(|(label, n)| (label.as_str(), *n)).collect(),
        move |s| GridSettings::side(get(&s.settings.grid)),
        move |s, n| set(&mut s.settings.grid, n),
    );
    f.schema_metadata(row, field, |s| &s.settings.grid)
}

fn name(shape: Shape) -> String {
    shape.map_or("no grid".into(), |(rows, columns)| format!("{rows} × {columns}"))
}

fn size_text(shape: Shape) -> String {
    match shape {
        Some((rows, columns)) => {
            let cells = rows * columns;
            format!(
                "{} cells: {cells} in each grid, {} on each display.",
                name(shape),
                cells * GRID_COUNT
            )
        }
        None => "No grid: upstream's line of workspaces.".into(),
    }
}

/// What to say when the size running is not the one set.
fn pending_text(running: Option<Shape>, set: Shape) -> Option<String> {
    let running = running.filter(|running| *running != set)?;
    Some(format!(
        "Not in use yet: rift-grid is running with {}. Restart it to change to {}.",
        name(running),
        name(set)
    ))
}

/// Shown while the size running is not the one set.
fn restart_notice(f: &mut FormBuilder, ui: Ui, model: &Rc<Model>) -> Rc<VStack> {
    let message = Rc::new(ValidationMessage::new(&ui));
    let text = Rc::new(Label::new(&ui, "").wrapping());
    let button = Button::new(&ui, "Restart rift-grid…").push();
    let anchor = objc2::rc::Weak::new(button.ns_button());
    let (env, error) = (Rc::downgrade(&model.env), Rc::downgrade(&message));
    let button = button.on_click(move || {
        let Some(window) = anchor.load().and_then(|button| button.window()) else {
            return;
        };
        let (env, error) = (env.clone(), error.clone());
        Alert::new(
            &ui,
            "Restart rift-grid to change the grid’s size?",
            "Windows don’t go back to the cells they are in: the places remembered for a \
             grid of another size aren’t used. Settings closes.",
        )
        .button("Restart")
        .button("Cancel")
        .show_sheet(&window, move |response| {
            if response == NSAlertFirstButtonReturn
                && let Some(env) = env.upgrade()
            {
                env.send(Action::Restart, Box::new(move |result| report(&error, &result)));
            }
        });
    });
    let notice = Rc::new(
        VStack::new(&ui)
            .spacing(6.0)
            .alignment(NSLayoutAttribute::Leading)
            .push(text.clone())
            .push(HStack::new(&ui).push(button).push(Spacer::new(&ui)))
            .push(message),
    );
    notice.set_hidden(true);
    let env = Rc::downgrade(&model.env);
    f.sync(&notice, move |notice, source| {
        let running = env.upgrade().and_then(|env| env.running_grid.get());
        let pending = pending_text(running, source.settings.grid.shape());
        notice.set_hidden(pending.is_none());
        if let Some(pending) = pending {
            text.set_text(&pending);
        }
    });
    notice
}

/// Have launchd restart rift-grid, this process's parent, whichever job it runs
/// as. The job's processes end with it, this one too, so only a failure returns.
pub(super) fn restart_parent() -> Result<(), String> {
    const BY_HAND: &str =
        "rift-grid wasn’t started by launchd here. Quit it and start it again yourself.";
    let label = std::env::var("XPC_SERVICE_NAME").map_err(|_| BY_HAND)?;
    let target = format!("gui/{}/{label}", nix::unistd::getuid());
    let launchctl = |args: &[&str]| {
        Command::new("/bin/launchctl")
            .args(args)
            .output()
            .map_err(|error| format!("Couldn’t run launchctl: {error}"))
    };
    // The name is inherited: a rift-grid started from a terminal has the terminal's.
    let job = launchctl(&["print", &target])?;
    if job_pid(&String::from_utf8_lossy(&job.stdout)) != Some(std::os::unix::process::parent_id()) {
        return Err(BY_HAND.into());
    }
    let restart = launchctl(&["kickstart", "-k", &target])?;
    if restart.status.success() {
        return Ok(());
    }
    Err(format!(
        "launchctl couldn’t restart rift-grid: {}",
        String::from_utf8_lossy(&restart.stderr).trim()
    ))
}

/// The process of the job `launchctl print` describes.
fn job_pid(printed: &str) -> Option<u32> {
    printed
        .lines()
        .find_map(|line| line.strip_prefix("\tpid = ")?.trim().parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_restart_is_asked_for_only_while_another_size_runs() {
        assert_eq!(
            pending_text(None, Some((5, 5))),
            None,
            "rift-grid has not answered"
        );
        assert_eq!(pending_text(Some(Some((5, 5))), Some((5, 5))), None);
        assert_eq!(pending_text(Some(None), None), None);
        let text = pending_text(Some(Some((3, 3))), Some((5, 7))).unwrap();
        assert!(text.contains("3 × 3") && text.contains("5 × 7"), "{text}");
        assert!(pending_text(Some(Some((3, 3))), None).unwrap().contains("no grid"));
    }

    #[test]
    fn the_size_is_described_as_set() {
        assert_eq!(
            size_text(Some((5, 3))),
            "5 × 3 cells: 15 in each grid, 135 on each display."
        );
        assert!(size_text(None).starts_with("No grid"));
    }

    #[test]
    fn the_job_is_known_by_its_own_pid() {
        let printed =
            "gui/501/x = {\n\tstate = running\n\n\tpid = 838\n\tendpoints = {\n\t\tpid = 9\n";
        assert_eq!(job_pid(printed), Some(838));
        assert_eq!(
            job_pid("gui/501/x = {\n\tstate = not running\n\t\tpid = 9\n"),
            None
        );
    }
}
