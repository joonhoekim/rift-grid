//! When a wallpaper captured earlier no longer shows what is on the desktop:
//! from when macOS last wrote its wallpaper settings, and the age of the capture.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, SystemTime};

/// How long a capture is kept with no sign of a change: a wallpaper that changes
/// on its own (with the time of day, a shuffle, a video) gives none.
const MAX_AGE: Duration = Duration::from_secs(60);
/// The desktop fades to a new wallpaper, so a capture this soon may be of both.
const SETTLE: Duration = Duration::from_secs(2);

/// Where macOS keeps the wallpaper settings of every display and Space.
static SETTINGS: LazyLock<Option<PathBuf>> = LazyLock::new(|| {
    let library = PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support");
    Some(library.join("com.apple.wallpaper/Store/Index.plist"))
});

/// When the wallpaper settings, or the picture in use, were last written.
pub(crate) fn changed_at(picture: Option<&Path>) -> Option<SystemTime> {
    let written = |path: &Path| std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let now = SystemTime::now();
    [SETTINGS.as_deref(), picture]
        .into_iter()
        .flatten()
        .filter_map(written)
        // A time yet to come would have every capture look old.
        .filter(|at| *at <= now)
        .max()
}

/// Whether a capture taken at `taken` is from before the change at `changed`, or
/// from its fade, now over.
pub(crate) fn outdated(taken: SystemTime, changed: Option<SystemTime>, now: SystemTime) -> bool {
    changed.is_some_and(|changed| {
        let settled = changed + SETTLE;
        taken < changed || (taken < settled && now >= settled)
    })
}

/// Whether to capture again: `outdated`, or old.
pub(crate) fn stale(taken: SystemTime, changed: Option<SystemTime>, now: SystemTime) -> bool {
    // A capture yet to come: the clock was set back.
    outdated(taken, changed, now) || now.duration_since(taken).map_or(true, |age| age >= MAX_AGE)
}

/// Call `changed` when the wallpaper settings are written, and once more when the
/// fade that follows is over. Runs for as long as the process does.
pub(crate) fn watch(changed: impl Fn() + Send + Sync + 'static) -> notify::Result<()> {
    use notify::{RecursiveMode, Watcher};
    let Some(settings) = SETTINGS.as_deref() else {
        return Ok(());
    };
    let Some(folder) = settings.parent() else { return Ok(()) };
    let changed = std::sync::Arc::new(changed);
    // The fade to wait out is the last write's.
    let writes = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        use std::sync::atomic::Ordering;
        let written = event.is_ok_and(|event| {
            !event.kind.is_access()
                && event.paths.iter().any(|p| p.file_name() == settings.file_name())
        });
        if !written {
            return;
        }
        changed();
        let write = writes.fetch_add(1, Ordering::AcqRel) + 1;
        let (changed, writes) = (changed.clone(), writes.clone());
        std::thread::spawn(move || {
            std::thread::sleep(SETTLE + Duration::from_millis(200));
            if writes.load(Ordering::Acquire) == write {
                changed();
            }
        });
    })?;
    watcher.watch(folder, RecursiveMode::NonRecursive)?;
    std::mem::forget(watcher);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_captured_at_once_and_again_when_its_fade_is_over() {
        let at = |secs| SystemTime::UNIX_EPOCH + Duration::from_secs(secs);
        let changed = Some(at(100));
        assert!(outdated(at(99), changed, at(100)), "from before");
        assert!(!outdated(at(100), changed, at(101)), "the fade is not over");
        assert!(outdated(at(100), changed, at(102)), "the fade is over");
        assert!(!outdated(at(102), changed, at(150)));
        assert!(!outdated(at(0), None, at(150)));
    }

    #[test]
    fn a_capture_gets_old_without_a_change() {
        let at = |secs| SystemTime::UNIX_EPOCH + Duration::from_secs(secs);
        assert!(!stale(at(100), None, at(159)));
        assert!(stale(at(100), None, at(160)));
        assert!(stale(at(200), None, at(100)), "the clock was set back");
    }
}
