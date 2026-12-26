//! Größenberechnung und -formatierung.

use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// Scheinbare Größe eines Verzeichnisbaums (wie `du -b`).
///
/// Verzeichnisse selbst tragen nichts bei, nur Dateien (und Symlinks)
/// mit ihrer scheinbaren Größe. Symlinks werden nicht verfolgt.
pub fn dir_size(path: &Path) -> u64 {
    let mut total: u64 = 0;
    let mut stack: Vec<PathBuf> = vec![path.to_path_buf()];
    while let Some(p) = stack.pop() {
        let rd = match fs::read_dir(&p) {
            Ok(rd) => rd,
            Err(_) => continue,
        };
        for entry in rd.flatten() {
            match entry.file_type() {
                Ok(ft) if ft.is_dir() => stack.push(entry.path()),
                Ok(_) => {
                    // `DirEntry::metadata` folgt Symlinks nicht.
                    if let Ok(md) = entry.metadata() {
                        total += md.len();
                    }
                }
                Err(_) => {}
            }
        }
    }
    total
}

/// Scheinbare Größe einer einzelnen Datei bzw. eines Symlinks.
pub fn file_size(path: &Path) -> u64 {
    fs::symlink_metadata(path).map(|m| m.len()).unwrap_or(0)
}

/// Belegter Speicher eines Baums in Bytes (wie `du`, ohne `-b`).
///
/// Zählt die zugewiesenen Blöcke aller Einträge – inklusive der
/// Verzeichnisse selbst. Symlinks werden nicht verfolgt.
pub fn disk_usage(path: &Path) -> u64 {
    let mut total: u64 = 0;
    let mut stack: Vec<PathBuf> = vec![path.to_path_buf()];
    while let Some(p) = stack.pop() {
        if let Ok(md) = fs::symlink_metadata(&p) {
            total += md.blocks() * 512;
        }
        if let Ok(rd) = fs::read_dir(&p) {
            for entry in rd.flatten() {
                match entry.file_type() {
                    Ok(ft) if ft.is_dir() => stack.push(entry.path()),
                    _ => {
                        if let Ok(md) = entry.metadata() {
                            total += md.blocks() * 512;
                        }
                    }
                }
            }
        }
    }
    total
}

/// Lesbare Größe im Stil von `du -h` (z. B. `80K`, `4.0K`, `1.2M`).
pub fn du_human(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["", "K", "M", "G", "T", "P"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i + 1 < UNITS.len() {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        return format!("{bytes}");
    }
    if v < 10.0 {
        let rounded = (v * 10.0).ceil() / 10.0;
        format!("{rounded:.1}{}", UNITS[i])
    } else {
        format!("{}{}", v.ceil() as u64, UNITS[i])
    }
}

/// Größen-Cache für die Textausgabe (vermeidet doppelte Berechnungen).
pub struct SizeCache {
    map: HashMap<PathBuf, u64>,
}

impl SizeCache {
    pub fn new() -> Self {
        SizeCache {
            map: HashMap::new(),
        }
    }

    pub fn dir(&mut self, path: &Path) -> u64 {
        if let Some(v) = self.map.get(path) {
            return *v;
        }
        let s = dir_size(path);
        self.map.insert(path.to_path_buf(), s);
        s
    }

    pub fn file(&mut self, path: &Path) -> u64 {
        if let Some(v) = self.map.get(path) {
            return *v;
        }
        let s = file_size(path);
        self.map.insert(path.to_path_buf(), s);
        s
    }
}

const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];

/// Lesbare Größe (bis PB, eine Nachkommastelle) – für die TUI.
pub fn human_plain(n: u64) -> String {
    let mut f = n as f64;
    for (i, u) in UNITS.iter().enumerate() {
        if f < 1024.0 || i == UNITS.len() - 1 {
            if *u == "B" {
                return format!("{} B", f as u64);
            }
            return format!("{f:.1} {u}");
        }
        f /= 1024.0;
    }
    unreachable!()
}

/// Größe in Bytes – für die TUI.
pub fn bytes_plain(n: u64) -> String {
    format!("{n} B")
}

/// Lesbare Größe wie in der bisherigen Textausgabe (bis GB, gerundet).
pub fn human_text(n: u64) -> String {
    const GIB: u64 = 1024 * 1024 * 1024;
    const MIB: u64 = 1024 * 1024;
    const KIB: u64 = 1024;

    let (div, unit) = if n >= GIB {
        (GIB, "GB")
    } else if n >= MIB {
        (MIB, "MB")
    } else if n >= KIB {
        (KIB, "KB")
    } else {
        return format!("{n} B");
    };

    let mut whole = n / div;
    let rem = n % div;
    let mut tenth = (rem * 10 + div / 2) / div;
    if tenth >= 10 {
        whole += 1;
        tenth = 0;
    }
    format!("{whole}.{tenth} {unit}")
}

/// Rechtsbündig auf Breite 12 – wie das bisherige Textformat.
pub fn padded_text(n: u64, as_bytes: bool) -> String {
    let s = if as_bytes {
        format!("{n} B")
    } else {
        human_text(n)
    };
    format!("{s:>12}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_text_units() {
        assert_eq!(human_text(0), "0 B");
        assert_eq!(human_text(1023), "1023 B");
        assert_eq!(human_text(1024), "1.0 KB");
        assert_eq!(human_text(1536), "1.5 KB");
        assert_eq!(human_text(1024 * 1024), "1.0 MB");
        assert_eq!(human_text(1024 * 1024 * 1024), "1.0 GB");
    }

    #[test]
    fn padded_is_twelve_wide() {
        assert_eq!(padded_text(1024, false), "      1.0 KB");
        assert_eq!(padded_text(42, true), "        42 B");
        assert_eq!(padded_text(42, false).len(), 12);
    }

    #[test]
    fn human_plain_scales() {
        assert_eq!(human_plain(512), "512 B");
        assert_eq!(human_plain(1536), "1.5 KB");
        assert_eq!(human_plain(1024 * 1024), "1.0 MB");
    }

    #[test]
    fn du_human_matches_du() {
        assert_eq!(du_human(0), "0");
        assert_eq!(du_human(4096), "4.0K");
        assert_eq!(du_human(81920), "80K");
        assert_eq!(du_human(1024 * 1024), "1.0M");
    }
}
