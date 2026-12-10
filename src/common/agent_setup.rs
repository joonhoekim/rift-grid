//! `rift-grid-cli alias` and `rift-grid-cli skill`: a short name for the CLI,
//! and the agent skill (`tools/agent/rift-grid/SKILL.md`) linked where an agent
//! looks for skills. Both are symbolic links, so they are taken away as easily,
//! and nothing that is not one of ours is ever replaced.

use std::fs;
use std::path::{Path, PathBuf};

/// The short name `alias install` gives the CLI by default.
pub const DEFAULT_ALIAS: &str = "rgc";
/// The skill's name, and its directory's.
pub const SKILL_NAME: &str = "rift-grid";
/// The skill, built into the CLI so that it installs without a checkout.
pub const SKILL: &str = include_str!("../../tools/agent/rift-grid/SKILL.md");

/// Where the skill's file is written: `~/.rift-grid/skills/rift-grid`.
pub fn skill_store() -> PathBuf {
    crate::common::config::data_dir().join("skills").join(SKILL_NAME)
}

/// Claude Code's skills, the default place to link the skill into.
pub fn default_skills_dir() -> Option<PathBuf> {
    dirs::home_dir().map(|home| home.join(".claude").join("skills"))
}

/// Whether `link` is a symbolic link to `target`.
fn links_to(link: &Path, target: &Path) -> bool {
    let Ok(points) = fs::read_link(link) else {
        return false;
    };
    let resolve = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let points = match link.parent() {
        Some(dir) if points.is_relative() => dir.join(points),
        _ => points,
    };
    points == target || resolve(&points) == resolve(target)
}

/// Put `link` to `target` in place. An existing link to `target` is left as
/// it is; anything else at `link` is an error.
fn place_link(target: &Path, link: &Path) -> Result<bool, String> {
    if links_to(link, target) {
        return Ok(false);
    }
    if fs::symlink_metadata(link).is_ok() {
        return Err(format!(
            "{} already exists and is not a link to {}; remove it or pick another name",
            link.display(),
            target.display()
        ));
    }
    std::os::unix::fs::symlink(target, link)
        .map_err(|e| format!("cannot link {} to {}: {e}", link.display(), target.display()))?;
    Ok(true)
}

/// Take away `link` if it is a link to `target`.
fn take_link(target: &Path, link: &Path) -> Result<bool, String> {
    if fs::symlink_metadata(link).is_err() {
        return Ok(false);
    }
    if !links_to(link, target) {
        return Err(format!(
            "{} is not a link to {}; left as it is",
            link.display(),
            target.display()
        ));
    }
    fs::remove_file(link).map_err(|e| format!("cannot remove {}: {e}", link.display()))?;
    Ok(true)
}

fn check_alias(name: &str, cli: &Path) -> Result<(), String> {
    if name.is_empty() || name.contains('/') || name == "." || name == ".." {
        return Err(format!("\"{name}\" is not a command name"));
    }
    if cli.file_name().is_some_and(|own| own == name) {
        return Err(format!("\"{name}\" is the CLI's own name"));
    }
    Ok(())
}

/// The link `alias install` makes: `name` beside the CLI `cli`, which must be
/// an absolute path.
pub fn alias_path(cli: &Path, name: &str) -> Result<PathBuf, String> {
    check_alias(name, cli)?;
    let dir = cli.parent().ok_or_else(|| format!("{} has no directory", cli.display()))?;
    Ok(dir.join(name))
}

/// Link `name` to the CLI `cli` in the CLI's directory. Returns the link, and
/// whether it was made now.
pub fn install_alias(cli: &Path, name: &str) -> Result<(PathBuf, bool), String> {
    let link = alias_path(cli, name)?;
    let made = place_link(cli, &link)?;
    Ok((link, made))
}

/// Take away the link `name` beside the CLI `cli`, if it is one to the CLI.
pub fn remove_alias(cli: &Path, name: &str) -> Result<(PathBuf, bool), String> {
    let link = alias_path(cli, name)?;
    let removed = take_link(cli, &link)?;
    Ok((link, removed))
}

/// Write the skill into `store`, and link `skills/rift-grid` to it. Writing
/// again brings the file up to this CLI's. Returns the link, and whether it
/// was made now.
pub fn install_skill(store: &Path, skills: &Path) -> Result<(PathBuf, bool), String> {
    fs::create_dir_all(store).map_err(|e| format!("cannot create {}: {e}", store.display()))?;
    let file = store.join("SKILL.md");
    fs::write(&file, SKILL).map_err(|e| format!("cannot write {}: {e}", file.display()))?;
    fs::create_dir_all(skills).map_err(|e| format!("cannot create {}: {e}", skills.display()))?;
    let link = skills.join(SKILL_NAME);
    let made = place_link(store, &link)?;
    Ok((link, made))
}

/// Take away the link `skills/rift-grid` if it is one to `store`. The skill's
/// file stays in `store` for other links; it is rift-grid's own directory.
pub fn remove_skill(store: &Path, skills: &Path) -> Result<(PathBuf, bool), String> {
    let link = skills.join(SKILL_NAME);
    let removed = take_link(store, &link)?;
    Ok((link, removed))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cli(dir: &Path) -> PathBuf {
        let cli = dir.join("rift-grid-cli");
        fs::write(&cli, "").unwrap();
        cli
    }

    #[test]
    fn an_alias_is_a_link_beside_the_cli_and_only_ours_is_taken_away() {
        let dir = tempfile::tempdir().unwrap();
        let cli = cli(dir.path());
        let (link, made) = install_alias(&cli, "rgc").unwrap();
        assert!(made);
        assert_eq!(link, dir.path().join("rgc"));
        assert_eq!(fs::read_link(&link).unwrap(), cli);
        assert_eq!(install_alias(&cli, "rgc").unwrap().1, false, "already there");

        // Someone else's command of that name stays.
        fs::write(dir.path().join("grid"), "").unwrap();
        assert!(install_alias(&cli, "grid").unwrap_err().contains("already exists"));
        assert!(remove_alias(&cli, "grid").unwrap_err().contains("not a link"));
        assert!(dir.path().join("grid").exists());

        assert_eq!(remove_alias(&cli, "rgc").unwrap().1, true);
        assert!(fs::symlink_metadata(&link).is_err());
        assert_eq!(
            remove_alias(&cli, "rgc").unwrap().1,
            false,
            "nothing to take away"
        );

        for name in ["", "a/b", "..", "rift-grid-cli"] {
            assert!(install_alias(&cli, name).is_err(), "{name:?}");
        }
    }

    #[test]
    fn the_skill_is_written_once_and_linked_where_skills_are_read() {
        let home = tempfile::tempdir().unwrap();
        let store = home.path().join(".rift-grid/skills/rift-grid");
        let skills = home.path().join(".claude/skills");
        let (link, made) = install_skill(&store, &skills).unwrap();
        assert!(made);
        assert_eq!(link, skills.join("rift-grid"));
        assert_eq!(fs::read_to_string(link.join("SKILL.md")).unwrap(), SKILL);
        assert!(SKILL.starts_with("---\nname: rift-grid\n"));

        // Again: the file is brought up to date, the link kept.
        fs::write(store.join("SKILL.md"), "old").unwrap();
        assert_eq!(install_skill(&store, &skills).unwrap().1, false);
        assert_eq!(fs::read_to_string(store.join("SKILL.md")).unwrap(), SKILL);

        // A skill of that name that is not ours stays.
        let other = home.path().join("other/skills");
        fs::create_dir_all(other.join("rift-grid")).unwrap();
        assert!(install_skill(&store, &other).unwrap_err().contains("already exists"));
        assert!(remove_skill(&store, &other).is_err());

        assert_eq!(remove_skill(&store, &skills).unwrap().1, true);
        assert!(fs::symlink_metadata(skills.join("rift-grid")).is_err());
        assert!(store.join("SKILL.md").exists(), "the file stays for other links");
    }
}
