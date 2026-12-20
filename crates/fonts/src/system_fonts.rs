//! System font family enumeration (native font-picker source).
//!
//! fontique discovers system fonts internally but exposes no listing
//! (its `Collection` only offers `family(id)` lookup), so a font-picker
//! UI needs a direct directory scan. Every family name-table string is
//! kept — "SimSun" and "宋体" are separate entries (spec 2026-10-18 §9)
//! and both resolve through the shaper. The scan runs once per process
//! and is cached; fonts installed while the app runs appear after a
//! restart (same behavior as Word).

use std::sync::OnceLock;

static FAMILIES: OnceLock<Vec<String>> = OnceLock::new();

/// Families installed on the machine, sorted and deduplicated. Empty on
/// wasm (no filesystem) — web hosts source their picker list through the
/// SDK font channels instead.
pub fn system_font_families() -> Vec<String> {
    FAMILIES.get_or_init(scan_system).clone()
}

#[cfg(not(target_arch = "wasm32"))]
fn scan_system() -> Vec<String> {
    scan_dirs(&font_dirs())
}

#[cfg(target_arch = "wasm32")]
fn scan_system() -> Vec<String> {
    Vec::new()
}

#[cfg(not(target_arch = "wasm32"))]
const FONT_EXTENSIONS: &[&str] = &["ttf", "ttc", "otf", "otc"];

/// Collect the family names of every font file under `dirs` (unreadable
/// or unparseable entries are skipped — best-effort, spec §10).
#[cfg(not(target_arch = "wasm32"))]
fn scan_dirs(dirs: &[std::path::PathBuf]) -> Vec<String> {
    use std::collections::BTreeSet;
    let mut families: BTreeSet<String> = BTreeSet::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue; // e.g. no per-user font dir on this machine
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
                continue;
            };
            if !FONT_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()) {
                continue;
            }
            families.extend(families_in_file(&path));
        }
    }
    families.into_iter().collect()
}

/// mmap one file and extract its family names — the name table is a few
/// KB, so the map pages in only what swash touches (a plain `fs::read`
/// would slurp whole 16-24 MB CJK fonts; a full font directory is
/// hundreds of MB).
#[cfg(not(target_arch = "wasm32"))]
fn families_in_file(path: &std::path::Path) -> Vec<String> {
    let Ok(file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    // Parentheses: a let-else scrutinee cannot end in a bare `}` block.
    let Ok(map) = (unsafe { memmap2::Mmap::map(&file) }) else {
        return Vec::new();
    };
    crate::parley_font::collect_localized_family_aliases(&map)
}

/// Standard font directories per platform, ascending priority (a later
/// dir reflects user-installed fonts).
#[cfg(not(target_arch = "wasm32"))]
fn font_dirs() -> Vec<std::path::PathBuf> {
    use std::path::PathBuf;
    let mut dirs: Vec<PathBuf> = Vec::new();
    if cfg!(target_os = "windows") {
        match std::env::var_os("WINDIR") {
            Some(windir) => dirs.push(PathBuf::from(windir).join("Fonts")),
            None => dirs.push(PathBuf::from(r"C:\Windows\Fonts")),
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(
                PathBuf::from(local)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Fonts"),
            );
        }
    } else if cfg!(target_os = "macos") {
        dirs.push(PathBuf::from("/System/Library/Fonts"));
        dirs.push(PathBuf::from("/Library/Fonts"));
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join("Library").join("Fonts"));
        }
    } else {
        // Linux/BSD: fontconfig's standard search dirs.
        dirs.push(PathBuf::from("/usr/share/fonts"));
        dirs.push(PathBuf::from("/usr/local/share/fonts"));
        if let Some(home) = std::env::var_os("HOME") {
            let home = PathBuf::from(home);
            dirs.push(home.join(".local").join("share").join("fonts"));
            dirs.push(home.join(".fonts"));
        }
    }
    dirs
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const FIXTURE: &[u8] = include_bytes!("../test-data/notosanscjksc-a.otf");

    #[test]
    fn scan_dirs_extracts_sorted_families_from_temp_dir() {
        let dir = std::env::temp_dir().join(format!("rw-sysfonts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.otf"), FIXTURE).unwrap();
        let families = scan_dirs(&[dir.clone()]);
        std::fs::remove_dir_all(&dir).ok();
        assert!(!families.is_empty());
        // BTreeSet output is sorted + deduped.
        let mut sorted = families.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(families, sorted);
    }

    #[test]
    fn scan_dirs_skips_garbage_and_non_font_files() {
        let dir = std::env::temp_dir().join(format!("rw-sysfonts-junk-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("garbage.ttf"), [0u8; 64]).unwrap();
        std::fs::write(dir.join("readme.txt"), b"not a font").unwrap();
        let families = scan_dirs(&[dir.clone()]);
        std::fs::remove_dir_all(&dir).ok();
        assert!(families.is_empty());
    }

    #[test]
    fn scan_dirs_unions_across_dirs_and_missing_dir_is_silent() {
        let base = std::env::temp_dir();
        let d1 = base.join(format!("rw-sysfonts-u1-{}", std::process::id()));
        let d2 = base.join(format!("rw-sysfonts-u2-{}", std::process::id()));
        for d in [&d1, &d2] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join("a.otf"), FIXTURE).unwrap();
        }
        let missing = base.join(format!("rw-sysfonts-missing-{}", std::process::id()));
        let families = scan_dirs(&[d1.clone(), d2.clone(), missing]);
        // Same fixture in both dirs -> deduplicated, not doubled (capture
        // before cleanup — the dirs are gone after this).
        let single = scan_dirs(&[d1.clone()]).len();
        for d in [&d1, &d2] {
            std::fs::remove_dir_all(d).ok();
        }
        assert!(single > 0);
        assert_eq!(families.len(), single);
    }

    #[test]
    fn font_dirs_are_nonempty_on_this_platform() {
        assert!(!font_dirs().is_empty());
    }

    #[test]
    fn system_font_families_is_cached_and_sorted() {
        let a = system_font_families();
        let b = system_font_families();
        assert_eq!(a, b);
        // Caching returns a clone of the same snapshot; sortedness is the
        // scan's contract (not asserting non-empty — a bare container may
        // ship no fonts).
        let mut sorted = a.clone();
        sorted.sort();
        assert_eq!(a, sorted);
    }
}
