use std::io::{self, Write};
use std::path::PathBuf;
use std::process::{self};

use clap::{Args, Parser, Subcommand, ValueEnum};
use rift_protocol::{EventKind, RiftRequest, RiftResponse};
use rift_wm::actor::reactor::{self, DisplaySelector};
use rift_wm::common::agent_setup;
use rift_wm::common::config::{LayoutMode, WorkspaceSelector};
use rift_wm::ipc::RiftMachClient;
use rift_wm::layout_engine::{self as layout, LayoutCommand};
use rift_wm::sys::window_server::WindowServerId;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

#[path = "cli/desktop.rs"]
mod desktop;

#[derive(Parser)]
#[command(version = env!("RIFT_VERSION"))]
#[command(name = "rift-grid-cli")]
#[command(about = "Control the rift-grid window manager. Start with query desktop or skill show.")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

enum CliCommand {
    Reactor(reactor::Command),
    Config(rift_wm::common::config::ConfigCommand),
}

#[derive(Subcommand)]
enum Commands {
    /// Open Rift’s native Settings window
    Settings,
    /// Open home, the app grid, on the focused display, or close it
    Home,
    /// Query information from rift
    Query {
        #[command(subcommand)]
        query: QueryCommands,
    },
    /// Execute commands in rift
    Execute {
        #[command(subcommand)]
        command: ExecuteCommands,
    },
    /// Event subscription commands
    Subscribe {
        #[command(subcommand)]
        subscribe: SubscribeCommands,
    },
    /// Manage the launchd service for rift
    Service {
        #[command(subcommand)]
        service: ServiceCommands,
    },
    /// A short name for this command, as a link beside it (rgc by default)
    Alias {
        #[command(subcommand)]
        action: AliasCommands,
    },
    /// The agent skill for driving rift-grid, linked where agents read skills
    Skill {
        #[command(subcommand)]
        action: SkillCommands,
    },
}

#[derive(Subcommand)]
enum AliasCommands {
    /// Link NAME to this command in its directory
    Install {
        #[arg(default_value = agent_setup::DEFAULT_ALIAS)]
        name: String,
    },
    /// Take the link NAME away, if it is one to this command
    Remove {
        #[arg(default_value = agent_setup::DEFAULT_ALIAS)]
        name: String,
    },
}

#[derive(Subcommand)]
enum SkillCommands {
    /// Write the skill to ~/.rift-grid/skills/rift-grid and link it into DIR
    /// (~/.claude/skills by default); again brings it up to date
    Install {
        /// The skills directory of another agent
        #[arg(long, value_name = "DIR")]
        to: Option<PathBuf>,
    },
    /// Take the link away from DIR (~/.claude/skills by default)
    Remove {
        #[arg(long, value_name = "DIR")]
        to: Option<PathBuf>,
    },
    /// Print the skill
    Show,
}

#[derive(Subcommand)]
enum ServiceCommands {
    /// Install the per-user launchd service
    Install,
    /// Uninstall the per-user launchd service
    Uninstall,
    /// Start (or bootstrap) the service
    Start,
    /// Stop (or bootout/kill) the service
    Stop,
    /// Restart the service (kickstart -k)
    Restart,
}

#[derive(Args)]
#[group(multiple = false)]
struct SpaceScopeArgs {
    /// macOS space ID; defaults to the active display space
    #[arg(long)]
    space_id: Option<u64>,
    /// Display UUID; uses the display's current macOS space
    #[arg(long, value_name = "UUID")]
    display: Option<String>,
}

#[derive(Subcommand)]
enum QueryCommands {
    /// Show active and occupied cells with their windows across all displays
    Desktop,
    /// List virtual workspaces (optionally for a specific MacOS space)
    Workspaces {
        #[command(flatten)]
        scope: SpaceScopeArgs,
    },
    /// List windows (optionally filtered by space)
    Windows {
        #[command(flatten)]
        scope: SpaceScopeArgs,
    },
    /// List connected displays
    Displays,
    /// Get information about a specific window
    Window { window_id: String },
    /// List running applications
    Applications,
    /// Get layout state and normalized container tree for a space
    Layout {
        #[command(flatten)]
        scope: SpaceScopeArgs,
        /// Virtual workspace index; defaults to the active workspace
        #[arg(long)]
        workspace_id: Option<usize>,
    },
    /// Get workspace layout-engine mode(s)
    WorkspaceLayout {
        #[command(flatten)]
        scope: SpaceScopeArgs,
        #[arg(long)]
        workspace_id: Option<usize>,
    },
    /// Get the active binding mode name
    BindingMode,
    /// Get performance metrics
    Metrics,
}

#[derive(Subcommand)]
enum ExecuteCommands {
    /// Switch to a configured binding mode (use default to reset)
    BindingMode { mode: String },
    /// Window management commands
    Window {
        #[command(subcommand)]
        window_cmd: WindowCommands,
    },
    /// Virtual workspace commands
    Workspace {
        #[command(subcommand)]
        workspace_cmd: WorkspaceCommands,
    },
    /// Layout commands
    Layout {
        #[command(subcommand)]
        layout_cmd: LayoutCommands,
    },
    /// Configuration management commands
    Config {
        #[command(subcommand)]
        config_cmd: ConfigCommands,
    },
    /// Mission control commands
    MissionControl {
        #[command(subcommand)]
        mission_cmd: MissionControlCommands,
    },
    /// Display/mouse commands
    Display {
        #[command(subcommand)]
        display_cmd: DisplayCommands,
    },
    /// macOS space commands (Mission Control spaces, not virtual workspaces)
    Space {
        #[command(subcommand)]
        space_cmd: SpaceCommands,
    },
    /// Save the master file and exit Rift
    SaveAndExit,
    /// Save Rift's current layout state without exiting
    ///
    /// Use --master instead of PATH to update Rift's master file.
    SaveLayout {
        #[command(flatten)]
        file: LayoutFileSelection,
    },
    /// Restore a layout file to the current workspace, macOS Space, or every display
    ///
    /// Use --master instead of PATH to load Rift's master file.
    LoadLayout {
        #[command(flatten)]
        file: LayoutFileSelection,
        /// Restore one workspace, the current macOS Space, or the current Space of every display.
        #[arg(long, value_enum, default_value_t = CliRestoreScope::Workspace)]
        scope: CliRestoreScope,
    },
    /// Print layout tree debugging output in the running rift instance
    Debug,
    /// Serialize and print runtime state
    Serialize,
    /// this command is deprecated, use `rift-cli execute space toggle-activated`
    #[deprecated]
    ToggleSpaceActivated,
    /// Show timing metrics
    ShowTiming,
}

#[derive(Subcommand)]
enum WindowCommands {
    /// Focus the next window
    Next,
    /// Focus the previous window
    Prev,
    /// Cycle through all windows on the active workspace by app name and window ID
    Cycle {
        /// Visit windows in reverse order
        #[arg(long)]
        backwards: bool,
    },
    /// Focus a window by direction or by a specific window ID
    Focus {
        /// Direction to focus (left, right, up, down)
        direction: Option<String>,
        /// Rift window ID as JSON (`{"pid":123,"idx":456}`) or debug text
        #[arg(long, conflicts_with = "direction")]
        window_id: Option<String>,
        /// Optional macOS window server ID for the target window
        #[arg(long, requires = "window_id")]
        window_server_id: Option<String>,
    },
    /// Toggle window floating state
    ToggleFloat,
    /// Toggle fullscreen mode (fills the whole screen, ignores outer gaps)
    ToggleFullscreen,
    /// Toggle fullscreen within configured outer gaps (respects outer gaps / fills tiling area)
    ToggleFullscreenWithinGaps,
    /// Grow the current window size (increments by ~5%).
    ResizeGrow {
        /// Axis to resize; smart chooses the nearest applicable split.
        #[arg(long, value_enum, default_value_t = CliResizeOrientation::Horizontal)]
        orientation: CliResizeOrientation,
    },
    /// Shrink the current window size (decrements by ~5%).
    ResizeShrink {
        /// Axis to resize; smart chooses the nearest applicable split.
        #[arg(long, value_enum, default_value_t = CliResizeOrientation::Horizontal)]
        orientation: CliResizeOrientation,
    },
    /// Resize the selected window by a fractional amount.
    /// - Pass a signed floating value: positive to grow, negative to shrink.
    /// - The value is a fraction of the current size (e.g. `0.05` = 5%).
    /// Examples:
    ///   rift-cli execute window resize-by --amount 0.05    # grow by 5%
    ///   rift-cli execute window resize-by --amount -0.10   # shrink by 10%
    ResizeBy {
        #[arg(long)]
        amount: f64,
    },
    /// Grid: move a window, the focused one by default, to the cell at X,Y
    /// from the middle cell (0,0) with y upward; the view stays where it is
    Move {
        /// The cell's place, as -1,1
        #[arg(long, value_name = "X,Y", allow_hyphen_values = true)]
        cell: rift_protocol::CellAt,
        /// Of grid N (1-9) in place of the grid on screen
        #[arg(long)]
        grid: Option<usize>,
        /// The window: its `idx` from `query windows`, or its whole id as JSON
        #[arg(long)]
        window: Option<String>,
    },
    /// Close a window as if Command-W was pressed
    Close {
        /// Optional window server ID; defaults to the focused window
        #[arg(long, visible_alias = "window-server-id")]
        window_id: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliRestoreScope {
    Workspace,
    Space,
    Displays,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliResizeOrientation {
    Horizontal,
    Vertical,
    Smart,
}

impl From<CliResizeOrientation> for rift_wm::layout_engine::ResizeOrientation {
    fn from(value: CliResizeOrientation) -> Self {
        match value {
            CliResizeOrientation::Horizontal => Self::Horizontal,
            CliResizeOrientation::Vertical => Self::Vertical,
            CliResizeOrientation::Smart => Self::Smart,
        }
    }
}

#[derive(Debug, Clone, Args)]
#[group(required = true, multiple = false)]
struct LayoutFileSelection {
    /// Layout file path.
    #[arg(value_name = "PATH")]
    path: Option<PathBuf>,
    /// Use Rift's master file (~/.rift-grid/layout.ron).
    #[arg(long)]
    master: bool,
}

#[derive(Subcommand)]
enum SpaceCommands {
    /// Toggle whether rift manages the current macOS space
    ToggleActivated,
    /// Switch to an adjacent macOS space (Mission Control spaces, not virtual workspaces)
    Switch {
        /// Direction to switch (left, right, up, down)
        direction: String,
    },
}

#[derive(Subcommand)]
enum WorkspaceCommands {
    /// Switch to next workspace
    Next { skip_empty: Option<bool> },
    /// Switch to previous workspace
    Prev { skip_empty: Option<bool> },
    /// Switch to specific workspace
    Switch { workspace_id: usize },
    /// Move current window to workspace
    MoveWindow {
        workspace_id: usize,
        /// Switch to the destination workspace after moving the window.
        #[arg(long)]
        follow: bool,
        window_id: Option<u32>,
    },
    /// Create a new workspace
    Create,
    /// Switch to the last workspace
    Last,
    /// Set layout mode for a workspace (or active workspace when omitted)
    SetLayout {
        /// Workspace index (0-based). Defaults to active workspace if omitted.
        #[arg(long)]
        workspace_id: Option<usize>,
        /// Layout mode: traditional, bsp, stack, master_stack, scrolling, floating
        mode: String,
    },
}

#[derive(Subcommand)]
enum LayoutCommands {
    /// Move selection up the tree
    Ascend,
    /// Move selection down the tree
    Descend,
    /// Move the selected node in a direction
    MoveNode { direction: String },
    /// Join the selected window with neighbor in a direction
    JoinWindow { direction: String },
    /// Join with a neighbor, or unjoin when the selected window is already joined
    ConsumeOrExpelWindow { direction: String },
    /// Toggle stacked state for the selected container
    ToggleStack,
    /// Global orientation toggle that works consistently across layout modes (and between splits/stacks)
    ToggleOrientation,
    /// Even out split sizes along each axis (bsp and traditional layouts only)
    Balance,
    /// Unjoin previously joined windows
    Unjoin,
    /// Toggle floating on the focused selection (tree focus)
    ToggleFocusFloat,
    /// Adjust master ratio by a delta (master/stack layout only)
    AdjustMasterRatio { delta: f64 },
    /// Adjust master count by a delta (master/stack layout only)
    AdjustMasterCount { delta: i32 },
    /// Promote the selected window into the master area (master/stack layout only)
    PromoteToMaster,
    /// Swap the first master with the first stack window (master/stack layout only)
    SwapMasterStack,
    /// Rotate windows toward the first master slot (master/stack layout only)
    RotateMasterStackNext,
    /// Rotate windows away from the first master slot (master/stack layout only)
    RotateMasterStackPrev,
    /// Swap two windows by window id (`WindowId { pid: ..., idx: ... }`)
    SwapWindows { a: String, b: String },
    /// Scroll the strip by a normalized delta (scrolling layout only)
    ScrollStrip { delta: f64 },
    /// Snap the strip to the nearest column boundary (scrolling layout only)
    SnapStrip,
    /// Switch to the next preset column width (scrolling layout only).
    SwitchPresetColumnWidth {
        #[arg(long)]
        backwards: bool,
    },
    /// Toggle centering of the selected column in scrolling layout.
    /// If invoked again on the same selection, centering is removed.
    CenterSelection,
    /// Grid: focus the tile beside, or the next cell past the cell's edge
    Focus { direction: String },
    /// Grid: swap with the tile beside, or carry the window into the next cell
    MoveTile { direction: String },
    /// Grid: go to the next cell
    GoToCell { direction: String },
    /// Grid: go to the default cell, the center, of the grid on screen
    FocusDefaultCell,
    /// Grid: go to the cell at X,Y, from the middle cell (0,0) with y upward:
    /// -1,1 is the top left of three by three
    Cell {
        /// The cell's place, as -1,1
        #[arg(value_name = "X,Y", allow_hyphen_values = true)]
        at: rift_protocol::CellAt,
        /// Of grid N (1-9) in place of the grid on screen
        #[arg(long)]
        grid: Option<usize>,
    },
    /// Grid: show grid N (1-9) at its current cell
    Grid { grid: usize },
    /// Grid: send the focused window to grid N's (1-9) current cell
    SendToGrid { grid: usize },
    /// Grid: hand grid N (1-9) to another display, which shows it
    MoveGridToDisplay {
        grid: usize,
        #[command(flatten)]
        display: DisplaySelectionArgs,
    },
    /// Grid: give grid N (1-9) the number TO; a grid that had it takes N.
    /// Windows and displays stay as they are
    RenumberGrid { grid: usize, to: usize },
    /// Focus the window focused before this one, in whatever cell it is; again goes back
    FocusRecentWindow,
}

#[derive(Subcommand)]
enum ConfigCommands {
    /// Update animation settings
    SetAnimate { value: String },
    /// Set the animation duration in seconds
    SetAnimationDuration { value: f64 },
    /// Set the animation frame rate
    SetAnimationFps { value: f64 },
    /// Set the motion style (spring, linear, ease_out_cubic, etc.)
    SetAnimationEasing { value: String },

    /// Update mouse settings
    SetMouseFollowsFocus {
        #[arg(action = clap::ArgAction::Set)]
        value: bool,
    },
    /// Show or hide the pointer after focus changes
    SetMouseHidesOnFocus {
        #[arg(action = clap::ArgAction::Set)]
        value: bool,
    },
    /// Enable or disable focusing windows under the pointer
    SetFocusFollowsMouse {
        #[arg(action = clap::ArgAction::Set)]
        value: bool,
    },

    /// Update layout settings
    SetStackOffset { value: f64 },
    /// Set the default stack orientation behavior. Value should be one of:
    /// "perpendicular", "same", "horizontal", or "vertical"
    SetStackDefaultOrientation { value: String },
    /// Set the outer gap on each screen edge
    SetOuterGaps {
        top: f64,
        left: f64,
        bottom: f64,
        right: f64,
    },
    /// Set the horizontal and vertical gaps between windows
    SetInnerGaps { horizontal: f64, vertical: f64 },

    /// Update workspace settings
    SetWorkspaceNames { names: Vec<String> },

    /// Generic set: set an arbitrary config key (dot-separated path) to a JSON value.
    /// Example: rift-cli execute config set --key settings.animate --value true
    Set {
        /// Dot-separated key path (e.g. settings.animate or settings.layout.gaps.outer.top)
        key: String,
        /// Value should be valid JSON (true, 1, "string", {"a":1}), but if it's not valid JSON
        /// it will be treated as a string.
        value: String,
    },

    /// Get current config
    Get,

    /// Save current config to file
    Save,

    /// Reload config from file
    Reload,
}

#[derive(Subcommand)]
enum MissionControlCommands {
    /// Show all workspaces in mission control
    ShowAll,
    /// Show current workspace in mission control
    ShowCurrent,
    /// Dismiss mission control
    Dismiss,
}

#[derive(Args)]
#[group(required = true, multiple = false)]
struct DisplaySelectionArgs {
    /// Direction relative to the current display (left, right, up, down).
    #[arg(long)]
    direction: Option<String>,
    /// Display index (0-based).
    #[arg(long)]
    index: Option<usize>,
    /// Display UUID.
    #[arg(long)]
    uuid: Option<String>,
}

impl DisplaySelectionArgs {
    fn into_selector(self) -> Result<DisplaySelector, String> {
        if let Some(direction) = self.direction {
            Ok(DisplaySelector::Direction(parse_focus_direction(&direction)?))
        } else if let Some(index) = self.index {
            Ok(DisplaySelector::Index(index))
        } else if let Some(uuid) = self.uuid {
            Ok(DisplaySelector::Uuid(uuid))
        } else {
            Err(
                "display selection requires exactly one of --direction, --index, or --uuid"
                    .to_string(),
            )
        }
    }
}

#[derive(Subcommand)]
enum DisplayCommands {
    /// Focus a display by direction, index, or UUID.
    Focus {
        #[command(flatten)]
        display: DisplaySelectionArgs,
    },
    /// Move the mouse cursor to a display by direction, index, or UUID.
    MoveMouse {
        #[command(flatten)]
        display: DisplaySelectionArgs,
    },
    // Kept for CLI compatibility; prefer `move-mouse --index`.
    /// Move mouse cursor to a display by index (0-based)
    MoveMouseToIndex {
        /// Display index (0-based)
        index: usize,
    },
    /// Move mouse cursor to a display by UUID
    MoveMouseToUuid {
        /// Display UUID
        uuid: String,
    },
    /// Move a window to a display by direction, index, or UUID.
    MoveWindow {
        #[command(flatten)]
        display: DisplaySelectionArgs,
        /// Optional window id (window idx); defaults to the focused window if omitted.
        #[arg(long)]
        window_id: Option<u32>,
    },
    /// Move the active workspace to a display by direction, index, or UUID.
    MoveWorkspace {
        #[command(flatten)]
        display: DisplaySelectionArgs,
        /// Continue from the opposite edge for directional selectors.
        #[arg(long)]
        wrap_around: bool,
    },
}

#[derive(Subcommand)]
enum SubscribeCommands {
    /// Subscribe to Mach IPC events
    Mach {
        /// Event to subscribe to (workspace_changed, windows_changed, window_title_changed, focused_window_changed, stacks_changed, layout_changed, selection_changed, binding_mode_changed, config_changed, *)
        event: String,
    },
    /// Subscribe to events via CLI command execution
    Cli {
        /// Event to subscribe to (workspace_changed, windows_changed, window_title_changed, focused_window_changed, stacks_changed, layout_changed, selection_changed, binding_mode_changed, config_changed, *)
        #[arg(long)]
        event: String,
        /// Command to execute when event occurs
        #[arg(long)]
        command: String,
        /// Arguments to pass to command (event data will be appended as JSON)
        #[arg(long, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Unsubscribe from Mach IPC events
    UnsubMach {
        /// Event to unsubscribe from
        event: String,
    },
    /// Unsubscribe from CLI events
    UnsubCli {
        /// Event to unsubscribe from
        event: String,
    },
    /// List current CLI subscriptions
    ListCli,
}

fn main() {
    sigpipe::reset();
    let cli = Cli::parse();

    let pretty = std::env::var("RIFT_CLI_PRETTY").map(|v| v != "0").unwrap_or(false);
    let request = match cli.command {
        Commands::Query { query: QueryCommands::Desktop } => {
            if let Err(error) = desktop::query().and_then(|data| write_json(&data, pretty)) {
                eprintln!("Failed to query rift-grid desktop: {error}");
                process::exit(1);
            }
            return;
        }
        Commands::Service { .. } => {
            println!(
                "service commands have been moved to the `rift-grid` binary. (ie `rift-grid service install`)"
            );
            process::exit(0);
        }
        Commands::Alias { action } => process::exit(run_alias(action)),
        Commands::Skill { action } => process::exit(run_skill(action)),
        Commands::Subscribe {
            subscribe: SubscribeCommands::Mach { event },
        } => {
            if let Err(e) = run_mach_subscription(event) {
                eprintln!("Communication error: {}", e);
                eprintln!(
                    "Hint: ensure the rift service is running (try `rift-grid service start`)."
                );
                process::exit(1);
            }
            process::exit(0);
        }
        command => match build_request(command) {
            Ok(req) => req,
            Err(e) => {
                eprintln!("Error: {}", e);
                process::exit(1);
            }
        },
    };

    let client = match RiftMachClient::connect() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Failed to connect to rift: {}", e);
            process::exit(1);
        }
    };

    // Send request and handle response.
    match client.send_request(&request) {
        Ok(resp) => match resp {
            RiftResponse::Success { data } => {
                if let Err(e) = write_json(&data, pretty) {
                    eprintln!("Failed to handle response: {}", e);
                    process::exit(1);
                }
            }
            RiftResponse::Error { error } => {
                match serde_json::to_string_pretty(&error) {
                    Ok(pretty) => eprintln!("{}", pretty),
                    Err(_) => eprintln!("Error: {}", error),
                }
                process::exit(1);
            }
            _ => {
                eprintln!("Received an unknown response shape from rift");
                process::exit(1);
            }
        },
        Err(e) => {
            eprintln!("Communication error: {}", e);
            eprintln!("Hint: ensure the rift service is running (try `rift-grid service start`).");
            process::exit(1);
        }
    }
}

/// This command's own path, `rift-grid-cli`, also when it runs by an alias.
fn own_path() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("cannot find this command: {e}"))?;
    if exe.file_name().is_some_and(|name| name == rift_protocol::names::CLI_BINARY) {
        return Ok(exe);
    }
    match std::fs::read_link(&exe) {
        Ok(target) if target.is_absolute() => Ok(target),
        Ok(target) => Ok(exe.parent().map_or(target.clone(), |dir| dir.join(target))),
        Err(_) => Ok(exe),
    }
}

fn run_alias(action: AliasCommands) -> i32 {
    let result = own_path().and_then(|cli| match action {
        AliasCommands::Install { name } => {
            agent_setup::install_alias(&cli, &name).map(|(link, made)| {
                if made {
                    format!("{} → {}", link.display(), cli.display())
                } else {
                    format!("{} is already a link to {}", link.display(), cli.display())
                }
            })
        }
        AliasCommands::Remove { name } => {
            agent_setup::remove_alias(&cli, &name).map(|(link, removed)| {
                if removed {
                    format!("removed {}", link.display())
                } else {
                    format!("{} was not there", link.display())
                }
            })
        }
    });
    report(result)
}

fn run_skill(action: SkillCommands) -> i32 {
    let skills = |to: Option<PathBuf>| {
        to.or_else(agent_setup::default_skills_dir)
            .ok_or_else(|| "no home directory; give --to DIR".to_string())
    };
    let store = agent_setup::skill_store();
    let result = match action {
        SkillCommands::Show => {
            print!("{}", agent_setup::SKILL);
            return 0;
        }
        SkillCommands::Install { to } => skills(to).and_then(|dir| {
            agent_setup::install_skill(&store, &dir).map(|(link, made)| {
                let file = store.join("SKILL.md");
                if made {
                    format!("{} → {}", link.display(), store.display())
                } else {
                    format!(
                        "updated {}; {} already links to it",
                        file.display(),
                        link.display()
                    )
                }
            })
        }),
        SkillCommands::Remove { to } => skills(to).and_then(|dir| {
            agent_setup::remove_skill(&store, &dir).map(|(link, removed)| {
                if removed {
                    format!("removed {}", link.display())
                } else {
                    format!("{} was not there", link.display())
                }
            })
        }),
    };
    report(result)
}

fn report(result: Result<String, String>) -> i32 {
    match result {
        Ok(message) => {
            println!("{message}");
            0
        }
        Err(error) => {
            eprintln!("Error: {error}");
            1
        }
    }
}

fn build_request(command: Commands) -> Result<RiftRequest, String> {
    match command {
        Commands::Settings => Ok(RiftRequest::ExecuteCommand {
            command: rift_protocol::RiftCommand::Reactor(reactor::ReactorCommand::OpenSettings),
        }),
        Commands::Home => Ok(RiftRequest::ExecuteCommand {
            command: rift_protocol::RiftCommand::Reactor(reactor::ReactorCommand::Home),
        }),
        Commands::Query { query } => build_query_request(query),
        Commands::Execute { command } => build_execute_request(command),
        Commands::Subscribe { subscribe } => build_subscribe_request(subscribe),
        Commands::Service { .. } | Commands::Alias { .. } | Commands::Skill { .. } => Err(
            "Service commands are handled locally and should not be sent to the rift server."
                .to_string(),
        ),
    }
}

fn build_query_request(query: QueryCommands) -> Result<RiftRequest, String> {
    match query {
        QueryCommands::Desktop => Err("Desktop combines multiple requests locally".into()),
        QueryCommands::Workspaces {
            scope: SpaceScopeArgs { space_id, display },
        } => match display {
            Some(display_uuid) => Ok(RiftRequest::GetWorkspacesForDisplay { display_uuid }),
            None => Ok(RiftRequest::GetWorkspaces { space_id }),
        },
        QueryCommands::Windows {
            scope: SpaceScopeArgs { space_id, display },
        } => match display {
            Some(display_uuid) => Ok(RiftRequest::GetWindowsForDisplay { display_uuid }),
            None => Ok(RiftRequest::GetWindows { space_id }),
        },
        QueryCommands::Displays => Ok(RiftRequest::GetDisplays),
        QueryCommands::Window { window_id } => {
            let window_id = parse_window_id(&window_id)?;
            Ok(RiftRequest::GetWindowInfo { window_id })
        }
        QueryCommands::Applications => Ok(RiftRequest::GetApplications),
        QueryCommands::Layout {
            scope: SpaceScopeArgs { space_id, display },
            workspace_id,
        } => match display {
            Some(display_uuid) => {
                Ok(RiftRequest::GetLayoutStateForDisplay { display_uuid, workspace_id })
            }
            None => Ok(RiftRequest::GetLayoutState { space_id, workspace_id }),
        },
        QueryCommands::WorkspaceLayout {
            scope: SpaceScopeArgs { space_id, display },
            workspace_id,
        } => match display {
            Some(display_uuid) => {
                Ok(RiftRequest::GetWorkspaceLayoutsForDisplay { display_uuid, workspace_id })
            }
            None => Ok(RiftRequest::GetWorkspaceLayouts { space_id, workspace_id }),
        },
        QueryCommands::BindingMode => Ok(RiftRequest::GetBindingMode),
        QueryCommands::Metrics => Ok(RiftRequest::GetMetrics),
    }
}

fn build_subscribe_request(sub: SubscribeCommands) -> Result<RiftRequest, String> {
    match sub {
        SubscribeCommands::Mach { event } => Ok(RiftRequest::Subscribe {
            event: parse_event_kind(&event)?,
        }),
        SubscribeCommands::Cli { event, command, args } => Ok(RiftRequest::SubscribeCli {
            event: parse_event_kind(&event)?,
            command,
            args,
        }),
        SubscribeCommands::UnsubMach { event } => Ok(RiftRequest::Unsubscribe {
            event: parse_event_kind(&event)?,
        }),
        SubscribeCommands::UnsubCli { event } => Ok(RiftRequest::UnsubscribeCli {
            event: parse_event_kind(&event)?,
        }),
        SubscribeCommands::ListCli => Ok(RiftRequest::ListCliSubscriptions),
    }
}

fn build_execute_request(execute: ExecuteCommands) -> Result<RiftRequest, String> {
    let rift_command = match execute {
        ExecuteCommands::BindingMode { mode } => CliCommand::Reactor(reactor::Command::Reactor(
            reactor::ReactorCommand::BindingMode(mode),
        )),
        ExecuteCommands::Window { window_cmd } => map_window_command(window_cmd)?,
        ExecuteCommands::Workspace { workspace_cmd } => map_workspace_command(workspace_cmd)?,
        ExecuteCommands::Layout { layout_cmd } => map_layout_command(layout_cmd)?,
        ExecuteCommands::Config { config_cmd } => map_config_command(config_cmd)?,
        ExecuteCommands::MissionControl { mission_cmd } => {
            map_mission_control_command(mission_cmd)?
        }
        ExecuteCommands::Display { display_cmd } => map_display_command(display_cmd)?,
        ExecuteCommands::Space { space_cmd } => map_space_command(space_cmd)?,
        ExecuteCommands::SaveAndExit => {
            CliCommand::Reactor(reactor::Command::Reactor(reactor::ReactorCommand::SaveAndExit))
        }
        ExecuteCommands::SaveLayout { file } => {
            let path = if file.master {
                rift_wm::common::config::restore_file()
            } else {
                absolute_layout_path(file.path.expect("clap requires either PATH or --master"))?
            };
            CliCommand::Reactor(reactor::Command::Reactor(reactor::ReactorCommand::SaveLayout {
                path,
            }))
        }
        ExecuteCommands::LoadLayout { file, scope } => {
            let (path, source) = if file.master {
                (
                    rift_wm::common::config::restore_file(),
                    layout::RestoreSource::CurrentSpace,
                )
            } else {
                (
                    absolute_layout_path(
                        file.path.expect("clap requires either PATH or --master"),
                    )?,
                    layout::RestoreSource::SavedActiveSpace,
                )
            };
            layout::LayoutEngine::validate_file(path.clone()).map_err(|error| {
                format!("could not load layout file at {}: {error}", path.display())
            })?;
            let scope = match scope {
                CliRestoreScope::Workspace => layout::RestoreScope::Workspace,
                CliRestoreScope::Space => layout::RestoreScope::Space,
                CliRestoreScope::Displays => layout::RestoreScope::Displays,
            };
            CliCommand::Reactor(reactor::Command::Reactor(
                reactor::ReactorCommand::RestoreLayout { path, scope, source },
            ))
        }
        ExecuteCommands::Debug => {
            CliCommand::Reactor(reactor::Command::Reactor(reactor::ReactorCommand::Debug))
        }
        ExecuteCommands::Serialize => {
            CliCommand::Reactor(reactor::Command::Reactor(reactor::ReactorCommand::Serialize))
        }
        #[allow(deprecated)]
        ExecuteCommands::ToggleSpaceActivated => {
            eprintln!("this command is deprecated, use rift-cli execute space toggle-activated");
            CliCommand::Reactor(reactor::Command::Reactor(
                reactor::ReactorCommand::ToggleSpaceActivated,
            ))
        }
        ExecuteCommands::ShowTiming => CliCommand::Reactor(reactor::Command::Metrics(
            rift_wm::common::log::MetricsCommand::ShowTiming,
        )),
    };

    if let CliCommand::Config(rift_wm::common::config::ConfigCommand::GetConfig) = &rift_command {
        return Ok(RiftRequest::GetConfig);
    }

    let command = into_protocol_command(rift_command)?;
    Ok(RiftRequest::ExecuteCommand { command })
}

fn into_protocol_command(command: CliCommand) -> Result<rift_protocol::RiftCommand, String> {
    match command {
        CliCommand::Config(command) => {
            Ok(rift_protocol::RiftCommand::Config(decode_protocol(command)?))
        }
        CliCommand::Reactor(reactor::Command::Layout(command)) => {
            Ok(rift_protocol::RiftCommand::Layout(decode_protocol(command)?))
        }
        CliCommand::Reactor(reactor::Command::Metrics(command)) => {
            Ok(rift_protocol::RiftCommand::Metrics(decode_protocol(command)?))
        }
        CliCommand::Reactor(reactor::Command::Reactor(command)) => {
            Ok(rift_protocol::RiftCommand::Reactor(decode_protocol(command)?))
        }
    }
}

fn decode_protocol<T, U>(value: T) -> Result<U, String>
where
    T: Serialize,
    U: DeserializeOwned, {
    serde_json::from_value(serde_json::to_value(value).map_err(|error| error.to_string())?)
        .map_err(|error| error.to_string())
}

fn absolute_layout_path(path: PathBuf) -> Result<PathBuf, String> {
    if path.is_absolute() {
        Ok(path)
    } else {
        std::env::current_dir()
            .map(|current_dir| current_dir.join(path))
            .map_err(|error| format!("could not resolve layout path: {error}"))
    }
}

fn map_window_command(cmd: WindowCommands) -> Result<CliCommand, String> {
    match cmd {
        WindowCommands::Next => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::NextWindow,
        ))),
        WindowCommands::Prev => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::PrevWindow,
        ))),
        WindowCommands::Cycle { backwards } => Ok(CliCommand::Reactor(reactor::Command::Reactor(
            reactor::ReactorCommand::CycleWorkspaceWindows { backwards },
        ))),
        WindowCommands::Focus {
            direction,
            window_id,
            window_server_id,
        } => match (direction, window_id) {
            (Some(direction), None) => Ok(CliCommand::Reactor(reactor::Command::Layout(
                LayoutCommand::MoveFocus(parse_focus_direction(&direction)?),
            ))),
            (None, Some(window_id)) => Ok(CliCommand::Reactor(reactor::Command::Reactor(
                reactor::ReactorCommand::FocusWindow {
                    window_id: parse_window_id(&window_id)?.into(),
                    window_server_id: window_server_id
                        .as_deref()
                        .map(parse_window_server_id)
                        .map(|result| result.map(|id| id.as_u32()))
                        .transpose()?,
                },
            ))),
            (None, None) => Err("window focus requires a direction or --window-id".to_string()),
            (Some(_), Some(_)) => {
                Err("window focus accepts either a direction or --window-id, not both".to_string())
            }
        },
        WindowCommands::ToggleFloat => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::ToggleWindowFloating,
        ))),
        WindowCommands::ToggleFullscreen => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::ToggleFullscreen,
        ))),
        WindowCommands::ToggleFullscreenWithinGaps => Ok(CliCommand::Reactor(
            reactor::Command::Layout(LayoutCommand::ToggleFullscreenWithinGaps),
        )),
        WindowCommands::ResizeGrow { orientation } => Ok(CliCommand::Reactor(
            reactor::Command::Layout(LayoutCommand::ResizeWindowGrow(orientation.into())),
        )),
        WindowCommands::ResizeShrink { orientation } => Ok(CliCommand::Reactor(
            reactor::Command::Layout(LayoutCommand::ResizeWindowShrink(orientation.into())),
        )),
        WindowCommands::ResizeBy { amount } => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::ResizeWindowBy { amount },
        ))),
        WindowCommands::Move { cell, grid, window } => {
            let window_id = window
                .as_deref()
                .map(|window| match window.trim().parse::<u32>() {
                    Ok(idx) => Ok(idx),
                    Err(_) => parse_window_id(window).map(|id| id.idx),
                })
                .transpose()?;
            Ok(CliCommand::Reactor(reactor::Command::Layout(
                LayoutCommand::SendToCell {
                    cell: rift_protocol::CellTarget { at: cell, grid },
                    window_id,
                },
            )))
        }
        WindowCommands::Close { window_id } => {
            let window_server_id = window_id.as_deref().map(parse_window_server_id).transpose()?;
            Ok(CliCommand::Reactor(reactor::Command::Reactor(
                reactor::ReactorCommand::CloseWindow {
                    window_server_id: window_server_id.map(|id| id.as_u32()),
                },
            )))
        }
    }
}

fn parse_window_server_id(input: &str) -> Result<WindowServerId, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("window_server_id cannot be empty".to_string());
    }

    let value = if trimmed.starts_with("0x") {
        u32::from_str_radix(trimmed.trim_start_matches("0x"), 16)
            .map_err(|_| format!("Invalid hexadecimal window server id: {}", trimmed))?
    } else {
        trimmed.parse().map_err(|_| format!("Invalid window server id: {}", trimmed))?
    };
    Ok(WindowServerId::new(value))
}

fn parse_window_id(input: &str) -> Result<rift_protocol::WindowId, String> {
    let input = input.trim();
    if let Ok(window_id) = serde_json::from_str(input) {
        return Ok(window_id);
    }
    if let Ok(window_id) = input.parse() {
        return Ok(window_id);
    }

    Err(format!(
        "Invalid window id '{}'; expected `{{\"pid\":123,\"idx\":456}}` or `WindowId {{ pid: 123, idx: 456 }}`",
        input
    ))
}

fn parse_event_kind(input: &str) -> Result<EventKind, String> {
    match input.trim().to_ascii_lowercase().as_str() {
        "workspace_changed" => Ok(EventKind::WorkspaceChanged),
        "windows_changed" => Ok(EventKind::WindowsChanged),
        "window_title_changed" => Ok(EventKind::WindowTitleChanged),
        "focused_window_changed" => Ok(EventKind::FocusedWindowChanged),
        "stacks_changed" => Ok(EventKind::StacksChanged),
        "layout_changed" => Ok(EventKind::LayoutChanged),
        "binding_mode_changed" => Ok(EventKind::BindingModeChanged),
        "config_changed" => Ok(EventKind::ConfigChanged),
        "selection_changed" => Ok(EventKind::SelectionChanged),
        "*" => Ok(EventKind::All),
        other => Err(format!(
            "Invalid event '{}'; expected workspace_changed, windows_changed, window_title_changed, focused_window_changed, stacks_changed, layout_changed, selection_changed, binding_mode_changed, config_changed, or *",
            other
        )),
    }
}

fn parse_layout_mode(value: &str) -> Result<LayoutMode, String> {
    let value = value.trim().to_ascii_lowercase();
    value.parse().map_err(|_| {
        format!(
            "Invalid layout mode '{}'; must be traditional, bsp, stack, master_stack, scrolling, or floating",
            value
        )
    })
}

fn map_workspace_command(cmd: WorkspaceCommands) -> Result<CliCommand, String> {
    match cmd {
        WorkspaceCommands::Next { skip_empty } => Ok(CliCommand::Reactor(
            reactor::Command::Layout(LayoutCommand::NextWorkspace(skip_empty)),
        )),
        WorkspaceCommands::Prev { skip_empty } => Ok(CliCommand::Reactor(
            reactor::Command::Layout(LayoutCommand::PrevWorkspace(skip_empty)),
        )),
        WorkspaceCommands::Switch { workspace_id } => Ok(CliCommand::Reactor(
            reactor::Command::Layout(LayoutCommand::SwitchToWorkspace(workspace_id)),
        )),
        WorkspaceCommands::MoveWindow {
            workspace_id,
            follow,
            window_id,
        } => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::MoveWindowToWorkspace {
                workspace: WorkspaceSelector::Index(workspace_id),
                follow,
                window_id,
            },
        ))),
        WorkspaceCommands::Create => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::CreateWorkspace,
        ))),
        WorkspaceCommands::Last => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::SwitchToLastWorkspace,
        ))),
        WorkspaceCommands::SetLayout { workspace_id, mode } => {
            let mode = parse_layout_mode(&mode)?;
            Ok(CliCommand::Reactor(reactor::Command::Layout(
                LayoutCommand::SetWorkspaceLayout { workspace: workspace_id, mode },
            )))
        }
    }
}

fn map_layout_command(cmd: LayoutCommands) -> Result<CliCommand, String> {
    match cmd {
        LayoutCommands::Ascend => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::Ascend,
        ))),
        LayoutCommands::Descend => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::Descend,
        ))),
        LayoutCommands::MoveNode { direction } => Ok(CliCommand::Reactor(
            reactor::Command::Layout(LayoutCommand::MoveNode(direction.into())),
        )),
        LayoutCommands::Focus { direction } => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::Focus(direction.into()),
        ))),
        LayoutCommands::MoveTile { direction } => Ok(CliCommand::Reactor(
            reactor::Command::Layout(LayoutCommand::MoveTile(direction.into())),
        )),
        LayoutCommands::GoToCell { direction } => Ok(CliCommand::Reactor(
            reactor::Command::Layout(LayoutCommand::GoToCell(direction.into())),
        )),
        LayoutCommands::Cell { at, grid } => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::Cell(rift_protocol::CellTarget { at, grid }),
        ))),
        LayoutCommands::FocusDefaultCell => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::FocusDefaultCell,
        ))),
        LayoutCommands::Grid { grid } => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::Grid(grid),
        ))),
        LayoutCommands::SendToGrid { grid } => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::SendToGrid(grid),
        ))),
        LayoutCommands::MoveGridToDisplay { grid, display } => Ok(CliCommand::Reactor(
            reactor::Command::Layout(LayoutCommand::MoveGridToDisplay {
                grid,
                display: display.into_selector()?,
            }),
        )),
        LayoutCommands::RenumberGrid { grid, to } => Ok(CliCommand::Reactor(
            reactor::Command::Layout(LayoutCommand::RenumberGrid { grid, to }),
        )),
        LayoutCommands::FocusRecentWindow => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::FocusRecentWindow,
        ))),
        LayoutCommands::JoinWindow { direction } => Ok(CliCommand::Reactor(
            reactor::Command::Layout(LayoutCommand::JoinWindow(direction.into())),
        )),
        LayoutCommands::ConsumeOrExpelWindow { direction } => Ok(CliCommand::Reactor(
            reactor::Command::Layout(LayoutCommand::ConsumeOrExpelWindow(direction.into())),
        )),
        LayoutCommands::ToggleStack => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::ToggleStack,
        ))),
        LayoutCommands::ToggleOrientation => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::ToggleOrientation,
        ))),
        LayoutCommands::Balance => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::Balance,
        ))),
        LayoutCommands::Unjoin => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::UnjoinWindows,
        ))),
        LayoutCommands::ToggleFocusFloat => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::ToggleFocusFloating,
        ))),
        LayoutCommands::AdjustMasterRatio { delta } => Ok(CliCommand::Reactor(
            reactor::Command::Layout(LayoutCommand::AdjustMasterRatio(delta)),
        )),
        LayoutCommands::AdjustMasterCount { delta } => Ok(CliCommand::Reactor(
            reactor::Command::Layout(LayoutCommand::AdjustMasterCount { delta }),
        )),
        LayoutCommands::PromoteToMaster => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::PromoteToMaster,
        ))),
        LayoutCommands::SwapMasterStack => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::SwapMasterStack,
        ))),
        LayoutCommands::RotateMasterStackNext => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::RotateMasterStackNext,
        ))),
        LayoutCommands::RotateMasterStackPrev => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::RotateMasterStackPrev,
        ))),
        LayoutCommands::SwapWindows { a, b } => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::SwapWindows(parse_window_id(&a)?.into(), parse_window_id(&b)?.into()),
        ))),
        LayoutCommands::ScrollStrip { delta } => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::ScrollStrip { delta },
        ))),
        LayoutCommands::SnapStrip => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::SnapStrip,
        ))),
        LayoutCommands::SwitchPresetColumnWidth { backwards } => Ok(CliCommand::Reactor(
            reactor::Command::Layout(LayoutCommand::SwitchPresetColumnWidth { backwards }),
        )),
        LayoutCommands::CenterSelection => Ok(CliCommand::Reactor(reactor::Command::Layout(
            LayoutCommand::CenterSelection,
        ))),
    }
}

fn map_config_command(cmd: ConfigCommands) -> Result<CliCommand, String> {
    use rift_wm::common::config::{AnimationEasing, ConfigCommand};

    let cfg_cmd = match cmd {
        ConfigCommands::SetAnimate { value } => {
            let bool_value = match value.to_lowercase().as_str() {
                "true" | "on" => true,
                "false" | "off" => false,
                _ => return Err(format!("Invalid boolean value: {}. Use true/false", value)),
            };
            ConfigCommand::SetAnimate(bool_value)
        }
        ConfigCommands::SetAnimationDuration { value } => {
            ConfigCommand::SetAnimationDuration(value)
        }
        ConfigCommands::SetAnimationFps { value } => ConfigCommand::SetAnimationFps(value),
        ConfigCommands::SetAnimationEasing { value } => {
            let easing: AnimationEasing = serde_json::from_value(Value::String(value.clone()))
                .map_err(|_| format!("Invalid animation easing: {value}"))?;
            ConfigCommand::SetAnimationEasing(easing)
        }
        ConfigCommands::SetMouseFollowsFocus { value } => {
            ConfigCommand::SetMouseFollowsFocus(value)
        }
        ConfigCommands::SetMouseHidesOnFocus { value } => {
            ConfigCommand::SetMouseHidesOnFocus(value)
        }
        ConfigCommands::SetFocusFollowsMouse { value } => {
            ConfigCommand::SetFocusFollowsMouse(value)
        }
        ConfigCommands::SetStackOffset { value } => ConfigCommand::SetStackOffset(value),
        ConfigCommands::SetStackDefaultOrientation { value } => {
            let parsed_value: serde_json::Value = serde_json::Value::String(value.clone());
            ConfigCommand::Set {
                key: "settings.layout.stack.default_orientation".to_string(),
                value: parsed_value,
            }
        }
        ConfigCommands::SetOuterGaps { top, left, bottom, right } => {
            ConfigCommand::SetOuterGaps { top, left, bottom, right }
        }
        ConfigCommands::SetInnerGaps { horizontal, vertical } => {
            ConfigCommand::SetInnerGaps { horizontal, vertical }
        }
        ConfigCommands::SetWorkspaceNames { names } => ConfigCommand::SetWorkspaceNames(names),
        ConfigCommands::Set { key, value } => {
            let parsed_value: Value = match serde_json::from_str(&value) {
                Ok(v) => v,
                Err(_) => Value::String(value.clone()),
            };
            ConfigCommand::Set { key, value: parsed_value }
        }
        ConfigCommands::Get => ConfigCommand::GetConfig,
        ConfigCommands::Save => ConfigCommand::SaveConfig,
        ConfigCommands::Reload => ConfigCommand::ReloadConfig,
    };

    Ok(CliCommand::Config(cfg_cmd))
}

fn map_mission_control_command(cmd: MissionControlCommands) -> Result<CliCommand, String> {
    match cmd {
        MissionControlCommands::ShowAll => Ok(CliCommand::Reactor(reactor::Command::Reactor(
            reactor::ReactorCommand::ShowMissionControlAll,
        ))),
        MissionControlCommands::ShowCurrent => Ok(CliCommand::Reactor(reactor::Command::Reactor(
            reactor::ReactorCommand::ShowMissionControlCurrent,
        ))),
        MissionControlCommands::Dismiss => Ok(CliCommand::Reactor(reactor::Command::Reactor(
            reactor::ReactorCommand::DismissMissionControl,
        ))),
    }
}

fn map_space_command(cmd: SpaceCommands) -> Result<CliCommand, String> {
    let command = match cmd {
        SpaceCommands::ToggleActivated => reactor::ReactorCommand::ToggleSpaceActivated,
        SpaceCommands::Switch { direction } => {
            reactor::ReactorCommand::SwitchSpace(parse_focus_direction(&direction)?)
        }
    };

    Ok(CliCommand::Reactor(reactor::Command::Reactor(command)))
}

fn map_display_command(cmd: DisplayCommands) -> Result<CliCommand, String> {
    match cmd {
        DisplayCommands::Focus { display } => {
            let selector = display.into_selector()?;
            Ok(CliCommand::Reactor(reactor::Command::Reactor(
                reactor::ReactorCommand::FocusDisplay(selector),
            )))
        }
        DisplayCommands::MoveMouse { display } => {
            Ok(CliCommand::Reactor(reactor::Command::Reactor(
                reactor::ReactorCommand::MoveMouseToDisplay(display.into_selector()?),
            )))
        }
        DisplayCommands::MoveMouseToIndex { index } => {
            Ok(CliCommand::Reactor(reactor::Command::Reactor(
                reactor::ReactorCommand::MoveMouseToDisplay(DisplaySelector::Index(index)),
            )))
        }
        DisplayCommands::MoveMouseToUuid { uuid } => {
            Ok(CliCommand::Reactor(reactor::Command::Reactor(
                reactor::ReactorCommand::MoveMouseToDisplay(DisplaySelector::Uuid(uuid)),
            )))
        }
        DisplayCommands::MoveWindow { display, window_id } => Ok(CliCommand::Reactor(
            reactor::Command::Reactor(reactor::ReactorCommand::MoveWindowToDisplay {
                selector: display.into_selector()?,
                window_id,
            }),
        )),
        DisplayCommands::MoveWorkspace { display, wrap_around } => Ok(CliCommand::Reactor(
            reactor::Command::Reactor(reactor::ReactorCommand::MoveWorkspaceToDisplay {
                selector: display.into_selector()?,
                wrap_around,
            }),
        )),
    }
}

fn parse_focus_direction(value: &str) -> Result<layout::Direction, String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "left" => Ok(layout::Direction::Left),
        "right" => Ok(layout::Direction::Right),
        "up" => Ok(layout::Direction::Up),
        "down" => Ok(layout::Direction::Down),
        other => Err(format!(
            "Invalid focus direction '{}'; must be left, right, up, or down",
            other
        )),
    }
}

fn write_json<T: Serialize>(value: &T, pretty: bool) -> Result<(), String> {
    let stdout = io::stdout();
    let mut handle = stdout.lock();
    let mut writer = io::BufWriter::new(&mut handle);

    if pretty {
        serde_json::to_writer_pretty(&mut writer, value).map_err(|e| e.to_string())?;
    } else {
        serde_json::to_writer(&mut writer, value).map_err(|e| e.to_string())?;
    }
    writer.write_all(b"\n").map_err(|e| e.to_string())?;
    writer.flush().map_err(|e| e.to_string())
}

fn run_mach_subscription(event: String) -> Result<(), String> {
    let pretty = std::env::var("RIFT_CLI_PRETTY").map(|v| v != "0").unwrap_or(false);
    let client = RiftMachClient::connect().map_err(|e| e.to_string())?;
    let event_kind = parse_event_kind(&event)?;
    let subscription = client.subscribe(event_kind).map_err(|e| e.to_string())?;

    loop {
        let event_payload = subscription.recv_event().map_err(|e| e.to_string())?;
        // Exit cleanly when output is closed by the consumer.
        if let Err(e) = write_json(&event_payload, pretty) {
            if e.contains("Broken pipe") {
                return Ok(());
            }
            return Err(format!("Failed to write event output: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binding_mode_query_and_subscription_parse() {
        let cli = Cli::try_parse_from(["rift-cli", "query", "binding-mode"]).unwrap();
        assert!(matches!(cli.command, Commands::Query {
            query: QueryCommands::BindingMode
        }));
        assert_eq!(
            build_query_request(QueryCommands::BindingMode).unwrap(),
            RiftRequest::GetBindingMode
        );
        assert_eq!(
            parse_event_kind("binding_mode_changed").unwrap(),
            EventKind::BindingModeChanged
        );
    }

    #[test]
    fn execute_requests_use_typed_protocol_commands() {
        let request = build_execute_request(ExecuteCommands::Window {
            window_cmd: WindowCommands::Next,
        })
        .unwrap();

        assert_eq!(
            serde_json::to_value(request).unwrap(),
            serde_json::json!({
                "execute_command": { "command": { "layout": "next_window" } }
            })
        );
    }

    #[test]
    fn a_cell_is_given_by_its_place() {
        let request = |args: &[&str]| {
            let cli =
                Cli::try_parse_from(["rift-cli", "execute", "layout", "cell"].iter().chain(args))
                    .unwrap();
            let Commands::Execute { command } = cli.command else {
                panic!()
            };
            serde_json::to_value(build_execute_request(command).unwrap()).unwrap()
        };
        assert_eq!(
            request(&["-1,1"]),
            serde_json::json!({
                "execute_command": { "command": { "layout": { "cell": [-1, 1] } } }
            })
        );
        assert_eq!(
            request(&["0,-2", "--grid", "3"]),
            serde_json::json!({
                "execute_command": {
                    "command": { "layout": { "cell": { "at": [0, -2], "grid": 3 } } }
                }
            })
        );
        assert!(Cli::try_parse_from(["rift-cli", "execute", "layout", "cell", "5"]).is_err());
    }

    #[test]
    fn a_window_is_moved_to_a_cell_by_its_place() {
        let request = |args: &[&str]| {
            let cli =
                Cli::try_parse_from(["rift-cli", "execute", "window", "move"].iter().chain(args))
                    .unwrap();
            let Commands::Execute { command } = cli.command else {
                panic!()
            };
            serde_json::to_value(build_execute_request(command).unwrap()).unwrap()
        };
        assert_eq!(
            request(&["--cell", "-1,1"]),
            serde_json::json!({
                "execute_command": { "command": { "layout": { "send_to_cell": { "cell": [-1, 1] } } } }
            })
        );
        let by_id = serde_json::json!({
            "execute_command": { "command": { "layout": {
                "send_to_cell": { "cell": { "at": [1, 0], "grid": 2 }, "window_id": 4291 }
            } } }
        });
        assert_eq!(
            request(&["--cell", "1,0", "--grid", "2", "--window", "4291"]),
            by_id
        );
        assert_eq!(
            request(&[
                "--cell",
                "1,0",
                "--grid",
                "2",
                "--window",
                r#"{"pid":68501,"idx":4291}"#
            ]),
            by_id
        );
    }

    #[test]
    fn cycle_workspace_windows_accepts_backwards() {
        for (args, expected) in [
            (&["rift-cli", "execute", "window", "cycle"][..], false),
            (
                &["rift-cli", "execute", "window", "cycle", "--backwards"][..],
                true,
            ),
        ] {
            let cli = Cli::try_parse_from(args).unwrap();
            let request = build_request(cli.command).unwrap();
            assert_eq!(
                serde_json::to_value(request).unwrap()["execute_command"]["command"]["reactor"],
                serde_json::json!({ "cycle_workspace_windows": { "backwards": expected } })
            );
        }
    }

    #[test]
    fn spring_motion_is_available_through_the_config_command() {
        let request = build_execute_request(ExecuteCommands::Config {
            config_cmd: ConfigCommands::SetAnimationEasing { value: "spring".into() },
        })
        .unwrap();
        assert_eq!(
            serde_json::to_value(request).unwrap()["execute_command"]["command"]["config"]["set_animation_easing"],
            "spring"
        );
    }

    #[test]
    fn config_commands_are_not_embedded_as_json_strings() {
        let request = build_execute_request(ExecuteCommands::Config {
            config_cmd: ConfigCommands::SetAnimate { value: "true".into() },
        })
        .unwrap();

        assert_eq!(
            serde_json::to_value(request).unwrap(),
            serde_json::json!({
                "execute_command": { "command": { "config": { "set_animate": true } } }
            })
        );
    }
}
