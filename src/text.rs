//! Textausgabe des Baums (für Skripte und Pipes).

use std::fs;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};

use glob::Pattern;

use crate::cli::Options;
use crate::size::{self, SizeCache};

/// 38 waagerechte Linienzeichen (wie im bisherigen Skript).
const BAR: &str = "──────────────────────────────────────";

struct Colors {
    reset: &'static str,
    dir: &'static str,
    file: &'static str,
    sz: &'static str,
    link: &'static str,
}

impl Colors {
    fn new(on: bool) -> Self {
        if on {
            Colors {
                reset: "\x1b[0m",
                dir: "\x1b[1;34m",
                file: "\x1b[0;37m",
                sz: "\x1b[0;36m",
                link: "\x1b[1;35m",
            }
        } else {
            Colors {
                reset: "",
                dir: "",
                file: "",
                sz: "",
                link: "",
            }
        }
    }
}

/// Farben anschalten? Berücksichtigt `NO_COLOR`, `TERM=dumb` und das TTY.
fn colors_enabled(opts: &Options) -> bool {
    opts.color
        && std::env::var("TERM").map_or(true, |t| t != "dumb")
        && std::env::var("NO_COLOR").map_or(true, |v| v != "1")
        && std::io::stdout().is_terminal()
}

/// Führende Fehlermeldungen schreibt `treesize:` nach stderr.
pub fn run(opts: &Options) {
    let c = Colors::new(colors_enabled(opts));
    let mut cache = SizeCache::new();

    for path in &opts.paths {
        print_tree_root(path, opts, &c, &mut cache);
        println!();
    }

    if !opts.summary_only && opts.paths.len() > 1 {
        println!("{sz}{bar}{reset}", sz = c.sz, bar = BAR, reset = c.reset);
        let mut total: u64 = 0;
        for p in &opts.paths {
            total += cache.dir(Path::new(&trim_path(p)));
        }
        let f = size::padded_text(total, opts.bytes);
        println!(
            "{sz}Gesamt:{reset} {sz}{f}{reset}",
            sz = c.sz,
            reset = c.reset
        );
        println!("{sz}{bar}{reset}", sz = c.sz, bar = BAR, reset = c.reset);
    }
}

/// Trailing slash entfernen; leerer Pfad wird zu `/`.
fn trim_path(p: &str) -> String {
    let t = p.trim_end_matches('/');
    if t.is_empty() {
        "/".to_string()
    } else {
        t.to_string()
    }
}

fn ext_ok(opts: &Options, name: &str) -> bool {
    match &opts.ext {
        None => true,
        Some(pat) => Pattern::new(pat).map(|p| p.matches(name)).unwrap_or(false),
    }
}

fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
}

fn dir_is_empty(dir: &Path) -> bool {
    match fs::read_dir(dir) {
        Ok(mut it) => it.next().is_none(),
        Err(_) => true,
    }
}

fn print_tree_root(path: &str, opts: &Options, c: &Colors, cache: &mut SizeCache) {
    let dir = trim_path(path);
    let p = Path::new(&dir);

    if p.symlink_metadata().is_err() {
        eprintln!("treesize: {path}: nicht gefunden");
        return;
    }

    if opts.summary_only {
        let s = size::disk_usage(p);
        println!("{}\t{}", size::du_human(s), dir);
        return;
    }

    println!("{dir_c}{dir}{reset}", dir_c = c.dir, reset = c.reset);
    print_children(p, 1, "", opts, c, cache);
}

fn print_children(
    dir: &Path,
    depth: usize,
    prefix: &str,
    opts: &Options,
    c: &Colors,
    cache: &mut SizeCache,
) {
    let mut dirs: Vec<(String, PathBuf)> = Vec::new();
    let mut files: Vec<(String, PathBuf)> = Vec::new();

    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name == "." || name == ".." {
                continue;
            }
            let ft = match e.file_type() {
                Ok(ft) => ft,
                Err(_) => continue,
            };
            let is_link = ft.is_symlink();
            let path = e.path();
            if ft.is_dir() && !is_link {
                dirs.push((name, path));
            } else if ext_ok(opts, &name) {
                files.push((name, path));
            }
        }
    }

    // Glob-Reihenfolge: alphabetisch je Gruppe.
    dirs.sort_by(|a, b| a.0.cmp(&b.0));
    files.sort_by(|a, b| a.0.cmp(&b.0));

    // Nach Größe sortieren (größte zuerst), Gruppen bleiben erhalten.
    if opts.sort_by_size && dirs.len() + files.len() > 1 {
        let mut all: Vec<(u64, String, PathBuf, bool)> = Vec::new();
        for (n, p) in &dirs {
            all.push((cache.dir(p), n.clone(), p.clone(), true));
        }
        for (n, p) in &files {
            all.push((cache.file(p), n.clone(), p.clone(), false));
        }
        all.sort_by(|a, b| b.0.cmp(&a.0));
        dirs = all
            .iter()
            .filter(|x| x.3)
            .map(|x| (x.1.clone(), x.2.clone()))
            .collect();
        files = all
            .iter()
            .filter(|x| !x.3)
            .map(|x| (x.1.clone(), x.2.clone()))
            .collect();
    }

    let mut total = dirs.len();
    if !opts.size_only {
        total += files.len();
    }

    for (i, (name, path)) in dirs.iter().enumerate() {
        let idx = i + 1;
        let (line_prefix, next_prefix) = if opts.no_indent {
            (String::new(), prefix.to_string())
        } else if idx == total {
            (format!("{prefix}└── "), format!("{prefix}    "))
        } else {
            (format!("{prefix}├── "), format!("{prefix}│   "))
        };

        let s = cache.dir(path);
        let f = size::padded_text(s, opts.bytes);
        println!(
            "{lp}{dir}{name}{reset} {sz}{f}{reset}",
            lp = line_prefix,
            dir = c.dir,
            reset = c.reset,
            sz = c.sz
        );

        if opts.depth.map_or(true, |m| depth < m) {
            if dir_is_empty(path) {
                if opts.all && !opts.no_indent {
                    println!("{np}{dir}[empty]{reset}", np = next_prefix, dir = c.dir, reset = c.reset);
                }
            } else {
                print_children(path, depth + 1, &next_prefix, opts, c, cache);
            }
        }
    }

    if !opts.size_only {
        for (j, (name, path)) in files.iter().enumerate() {
            let idx = dirs.len() + j + 1;
            let line_prefix = if opts.no_indent {
                String::new()
            } else if idx == total {
                format!("{prefix}└── ")
            } else {
                format!("{prefix}├── ")
            };

            if is_symlink(path) {
                let target = fs::read_link(path)
                    .map(|t| t.to_string_lossy().into_owned())
                    .unwrap_or_else(|_| "?".to_string());
                println!(
                    "{lp}{link}{name}{reset} → {sz}{target}{reset}",
                    lp = line_prefix,
                    link = c.link,
                    reset = c.reset,
                    sz = c.sz
                );
            } else {
                let s = cache.file(path);
                let f = size::padded_text(s, opts.bytes);
                println!(
                    "{lp}{file}{name}{reset} {sz}{f}{reset}",
                    lp = line_prefix,
                    file = c.file,
                    reset = c.reset,
                    sz = c.sz
                );
            }
        }
    }
}
