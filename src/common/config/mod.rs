//! Source documents are editable; runtime configs contain expanded hotkeys.
pub mod borders;
mod document;
mod grid;
mod grid_gestures;
pub(crate) mod grid_home;
mod grid_motion;
mod parse;
mod schema;
mod types;
pub use borders::BorderSettings;
pub use document::ConfigDocument;
pub use grid::{
    GRID_COUNT, GridFollow, GridLayout, GridMaps, GridOverviewSettings, GridSettings, GridStart,
    MotionLevel,
};
pub use grid_gestures::{GestureAction, GridGestureSettings, SwipeActions};
pub use grid_home::{HomeCategory, HomeSettings, HomeStyle};
pub use grid_motion::GridMotionSettings;
pub use schema::*;
pub use types::*;
#[cfg(test)]
mod grid_tests;
#[cfg(test)]
mod tests;
