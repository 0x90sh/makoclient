//! What the worldgen tests share: the oracle's list of worlds and the rows of the job summary.

use std::path::{Path, PathBuf};

/// The files of the worlds that the oracle listed in the folder's `worlds.txt`, only those of
/// the stages that `mine` takes. A file that is not there goes to `missing` instead.
pub fn listed(
    dir: &str,
    ending: &str,
    mine: impl Fn(&str) -> bool,
    missing: &mut Vec<String>,
) -> Vec<PathBuf> {
    let list = Path::new(dir).join("worlds.txt");
    let list = std::fs::read_to_string(&list)
        .unwrap_or_else(|e| panic!("{}: {e}; the oracle writes it", list.display()));
    let (found, lost): (Vec<_>, Vec<_>) = list
        .lines()
        .filter(|world| mine(world))
        .map(|world| Path::new(dir).join(format!("{world}.{ending}.gz")))
        .partition(|file| file.is_file());
    let lost = lost.iter().map(|file| file.display());
    missing.extend(lost.map(|file| format!("the real server's world is missing: {file}")));
    found
}

/// Rows for the workflow's job summary, next to the report.
pub fn write_table(name: &str, rows: &str) {
    if let Ok(path) = std::env::var("MAKO_WORLDGEN_REPORT") {
        let _ = std::fs::write(Path::new(&path).with_file_name(name), rows);
    }
}
