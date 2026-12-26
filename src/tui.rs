//! Interaktive Terminal-Oberfläche.
//!
//! Zeigt immer nur eine Ebene: die Einträge des aktuellen Verzeichnisses.
//! Mit Enter taucht man in ein Verzeichnis ein, mit ←/Backspace geht man
//! wieder eine Ebene hoch. Größen werden im Hintergrund berechnet, damit
//! die Oberfläche flüssig bleibt.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, UNIX_EPOCH};

use glob::Pattern;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::crossterm::terminal;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Borders, Clear, Paragraph};
use ratatui::{DefaultTerminal, Frame};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::cli::Options;
use crate::size::{bytes_plain, human_plain};

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortMode {
    Name,
    NameDesc,
    Size,
    SizeAsc,
    Time,
    TimeAsc,
    Type,
}

const SORT_MODES: [(SortMode, &str); 7] = [
    (SortMode::Name, "Name  ↑  (A–Z)"),
    (SortMode::NameDesc, "Name  ↓  (Z–A)"),
    (SortMode::Size, "Größe ↓  (groß zuerst)"),
    (SortMode::SizeAsc, "Größe ↑  (klein zuerst)"),
    (SortMode::Time, "Zeit  ↓  (neu zuerst)"),
    (SortMode::TimeAsc, "Zeit  ↑  (alt zuerst)"),
    (SortMode::Type, "Typ / Erweiterung"),
];

fn sort_label(m: SortMode) -> &'static str {
    match m {
        SortMode::Name => "Name ↑",
        SortMode::NameDesc => "Name ↓",
        SortMode::Size => "Größe ↓",
        SortMode::SizeAsc => "Größe ↑",
        SortMode::Time => "Zeit ↓",
        SortMode::TimeAsc => "Zeit ↑",
        SortMode::Type => "Typ",
    }
}

struct Node {
    path: PathBuf,
    name: String,
    is_dir: bool,
    is_link: bool,
    link_target: Option<String>,
    size: Option<u64>,
    mtime: f64,
}

fn clean(name: &str) -> String {
    name.replace(['\n', '\t', '\r'], "?")
}

fn mtime_of(md: &fs::Metadata) -> f64 {
    md.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn read_link(path: &Path) -> String {
    fs::read_link(path)
        .map(|t| clean(&t.to_string_lossy()))
        .unwrap_or_else(|_| "?".to_string())
}

struct App {
    paths: Vec<String>,
    ext: Option<Pattern>,
    max_depth: Option<usize>,
    sort: SortMode,
    bytes: bool,
    color: bool,

    /// Verzeichnis-Stack. Erster Eintrag `None` = Auswahl mehrerer Startpfade.
    stack: Vec<Option<PathBuf>>,
    entries: Vec<Node>,
    cache: HashMap<PathBuf, u64>,
    inflight: HashSet<PathBuf>,

    req_tx: Sender<Option<PathBuf>>,
    res_rx: Receiver<(PathBuf, u64)>,

    sel: usize,
    offset: usize,
    dirty: bool,
    message: String,
}

impl App {
    fn new(opts: &Options) -> Self {
        let (req_tx, req_rx) = mpsc::channel::<Option<PathBuf>>();
        let (res_tx, res_rx) = mpsc::channel::<(PathBuf, u64)>();

        thread::spawn(move || {
            while let Ok(msg) = req_rx.recv() {
                match msg {
                    Some(p) => {
                        let s = crate::size::dir_size(&p);
                        if res_tx.send((p, s)).is_err() {
                            break;
                        }
                    }
                    None => break,
                }
            }
        });

        let ext = opts.ext.as_ref().and_then(|p| Pattern::new(p).ok());
        let stack = if opts.paths.len() == 1 {
            vec![Some(PathBuf::from(&opts.paths[0]))]
        } else {
            vec![None]
        };

        let sort = if opts.sort_by_size {
            SortMode::Size
        } else {
            SortMode::Name
        };

        App {
            paths: opts.paths.clone(),
            ext,
            max_depth: opts.depth,
            sort,
            bytes: opts.bytes,
            color: opts.color,
            stack,
            entries: Vec::new(),
            cache: HashMap::new(),
            inflight: HashSet::new(),
            req_tx,
            res_rx,
            sel: 0,
            offset: 0,
            dirty: true,
            message: String::new(),
        }
    }

    // ── Pfad-Helfer ─────────────────────────────────────────────────────────
    fn cwd(&self) -> Option<PathBuf> {
        self.stack.last().cloned().flatten()
    }

    fn depth(&self) -> usize {
        self.stack.len() - 1
    }

    fn node_from_entry(&self, e: &fs::DirEntry) -> Node {
        let path = e.path();
        let name = clean(&e.file_name().to_string_lossy());
        let ft = e.file_type().ok();
        let is_link = ft.map(|f| f.is_symlink()).unwrap_or(false);
        let is_dir = ft.map(|f| f.is_dir()).unwrap_or(false);

        let mut n = Node {
            path: path.clone(),
            name,
            is_dir,
            is_link,
            link_target: None,
            size: None,
            mtime: 0.0,
        };
        if is_link {
            n.link_target = Some(read_link(&path));
        }
        match e.metadata() {
            Ok(md) => {
                n.mtime = mtime_of(&md);
                if !is_dir {
                    n.size = Some(md.len());
                }
            }
            Err(_) => {
                if !is_dir {
                    n.size = Some(0);
                }
            }
        }
        n
    }

    fn node_from_path(&self, path: &Path) -> Node {
        let s = path.to_string_lossy().into_owned();
        let trimmed = s.trim_end_matches('/');
        let trimmed = if trimmed.is_empty() { "/" } else { trimmed };
        let p = PathBuf::from(trimmed);
        let name = clean(
            &p.file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_else(|| trimmed.to_string()),
        );
        let is_link = fs::symlink_metadata(&p)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);
        let is_dir = p.is_dir() && !is_link;

        let mut n = Node {
            path: p.clone(),
            name,
            is_dir,
            is_link,
            link_target: None,
            size: None,
            mtime: 0.0,
        };
        if is_link {
            n.link_target = Some(read_link(&p));
        }
        match fs::symlink_metadata(&p) {
            Ok(md) => {
                n.mtime = mtime_of(&md);
                if !is_dir {
                    n.size = Some(md.len());
                }
            }
            Err(_) => {
                if !is_dir {
                    n.size = Some(0);
                }
            }
        }
        n
    }

    // ── Modell ──────────────────────────────────────────────────────────────
    fn reload(&mut self) {
        self.entries.clear();
        self.sel = 0;
        self.offset = 0;
        self.message.clear();

        match self.cwd() {
            None => {
                for p in &self.paths {
                    let pb = PathBuf::from(p);
                    if pb.symlink_metadata().is_ok() {
                        let node = self.node_from_path(&pb);
                        self.entries.push(node);
                    } else {
                        self.message = format!("{p}: nicht gefunden");
                    }
                }
            }
            Some(cwd) => match fs::read_dir(&cwd) {
                Ok(rd) => {
                    for e in rd.flatten() {
                        let is_dir = e.file_type().map(|f| f.is_dir()).unwrap_or(false);
                        if !is_dir {
                            if let Some(pat) = &self.ext {
                                if !pat.matches(&e.file_name().to_string_lossy()) {
                                    continue;
                                }
                            }
                        }
                        let node = self.node_from_entry(&e);
                        self.entries.push(node);
                    }
                }
                Err(_) => {
                    self.message = format!("Kann {} nicht lesen", cwd.display());
                }
            },
        }

        // Bereits bekannte Ordnergrößen aus dem Cache übernehmen; nur
        // wirklich fehlende im Hintergrund anfordern. Das ist wichtig,
        // wenn man mit Backspace/← eine Ebene hochgeht: die Geschwister-
        // größen liegen dann schon im Cache und dürfen nicht erneut
        // berechnet werden – vorher standen sie fälschlich als „…“ da.
        for n in self.entries.iter_mut() {
            if n.is_dir {
                if let Some(&s) = self.cache.get(&n.path) {
                    n.size = Some(s);
                } else if !self.inflight.contains(&n.path) {
                    self.inflight.insert(n.path.clone());
                    let _ = self.req_tx.send(Some(n.path.clone()));
                }
            }
        }
        self.sort_entries();
        self.dirty = true;
    }

    fn sort_entries(&mut self) {
        match self.sort {
            SortMode::Size => self
                .entries
                .sort_by(|a, b| size_key_desc(b.size).cmp(&size_key_desc(a.size))),
            SortMode::SizeAsc => self
                .entries
                .sort_by(|a, b| size_key_asc(a.size).cmp(&size_key_asc(b.size))),
            SortMode::NameDesc => {
                self.entries
                    .sort_by(|a, b| b.name.to_lowercase().cmp(&a.name.to_lowercase()));
                self.entries.sort_by_key(|n| !n.is_dir);
            }
            SortMode::Time => self
                .entries
                .sort_by(|a, b| b.mtime.partial_cmp(&a.mtime).unwrap_or(std::cmp::Ordering::Equal)),
            SortMode::TimeAsc => self
                .entries
                .sort_by(|a, b| a.mtime.partial_cmp(&b.mtime).unwrap_or(std::cmp::Ordering::Equal)),
            SortMode::Type => self.entries.sort_by(|a, b| {
                let ka = (
                    !a.is_dir,
                    a.path
                        .extension()
                        .map(|e| e.to_string_lossy().to_lowercase())
                        .unwrap_or_default(),
                    a.name.to_lowercase(),
                );
                let kb = (
                    !b.is_dir,
                    b.path
                        .extension()
                        .map(|e| e.to_string_lossy().to_lowercase())
                        .unwrap_or_default(),
                    b.name.to_lowercase(),
                );
                ka.cmp(&kb)
            }),
            SortMode::Name => self.entries.sort_by(|a, b| {
                let ka = (!a.is_dir, a.name.to_lowercase());
                let kb = (!b.is_dir, b.name.to_lowercase());
                ka.cmp(&kb)
            }),
        }
    }

    fn drain(&mut self) {
        let mut changed = false;
        while let Ok((path, size)) = self.res_rx.try_recv() {
            self.inflight.remove(&path);
            self.cache.insert(path.clone(), size);
            for n in self.entries.iter_mut() {
                if n.path == path {
                    n.size = Some(size);
                    changed = true;
                    break;
                }
            }
        }
        if changed {
            if matches!(self.sort, SortMode::Size | SortMode::SizeAsc) {
                self.sort_entries();
            }
            self.dirty = true;
        }
    }

    // ── Navigation ──────────────────────────────────────────────────────────
    fn enter(&mut self) {
        if self.entries.is_empty() {
            return;
        }
        let idx = self.sel.min(self.entries.len() - 1);
        if !self.entries[idx].is_dir {
            self.message = format!("{} ist kein Verzeichnis", self.entries[idx].name);
            return;
        }
        if let Some(m) = self.max_depth {
            if self.depth() >= m {
                self.message = "Maximale Tiefe erreicht".to_string();
                return;
            }
        }
        let p = self.entries[idx].path.clone();
        self.stack.push(Some(p));
        self.reload();
    }

    fn up(&mut self) {
        if self.stack.len() > 1 {
            self.stack.pop();
            self.reload();
        }
    }

    fn refresh(&mut self) {
        self.cache.clear();
        self.inflight.clear();
        self.reload();
    }

    // ── Ansicht ─────────────────────────────────────────────────────────────
    fn view_h(&self) -> usize {
        let h = terminal::size().map(|(_, h)| h).unwrap_or(24);
        layout(h).1
    }

    fn total(&self) -> (u64, bool) {
        let mut total = 0u64;
        let mut incomplete = false;
        for n in &self.entries {
            match n.size {
                Some(s) => total += s,
                None => incomplete = true,
            }
        }
        (total, incomplete)
    }

    fn size_str(&self, n: &Node) -> String {
        match n.size {
            None => "…".to_string(),
            Some(s) if self.bytes => bytes_plain(s),
            Some(s) => human_plain(s),
        }
    }

    fn styles(&self) -> Styles {
        if self.color {
            Styles {
                dir: Style::default()
                    .fg(Color::Blue)
                    .add_modifier(Modifier::BOLD),
                size: Style::default().fg(Color::Cyan),
                link: Style::default().fg(Color::Magenta),
                file: Style::default().fg(Color::White),
            }
        } else {
            Styles {
                dir: Style::default(),
                size: Style::default(),
                link: Style::default(),
                file: Style::default(),
            }
        }
    }

    fn draw(&mut self, frame: &mut Frame) {
        let area = frame.area();
        if area.height < 3 || area.width < 12 {
            return;
        }
        let w = area.width;
        let h = area.height;
        let (top, view_h) = layout(h);
        let st = self.styles();
        let reverse = Style::default().add_modifier(Modifier::REVERSED);
        let dim = Style::default().add_modifier(Modifier::DIM);

        // Kopfzeile: links der Pfad, rechts Gesamtgröße und Modus
        let where_ = match self.cwd() {
            Some(p) => p.display().to_string(),
            None => "Auswahl".to_string(),
        };
        let (total, incomplete) = self.total();
        let mut total_str = if self.bytes {
            bytes_plain(total)
        } else {
            human_plain(total)
        };
        if incomplete {
            total_str.push('+');
        }
        let mode = format!(
            "[{} · {}]",
            sort_label(self.sort),
            if self.bytes { "bytes" } else { "human" }
        );

        let buf = frame.buffer_mut();
        buf.set_style(Rect::new(0, 0, w, 1), reverse);
        let right = format!("{total_str}  {mode} ");
        let rw = display_width(&right) as u16;
        let left_max = w.saturating_sub(rw).saturating_sub(1) as usize;
        buf.set_stringn(
            0,
            0,
            fit_width(&format!(" {where_}"), left_max),
            left_max,
            reverse,
        );
        let rx = w.saturating_sub(rw);
        buf.set_stringn(rx, 0, right, (w - rx) as usize, reverse);

        // Trennlinie mit Spaltentiteln (nur bei genügend Höhe)
        if h >= 4 {
            let line: String = "─".repeat(w as usize);
            buf.set_stringn(0, 1, line, w as usize, dim);
            if w >= 24 {
                buf.set_stringn(2, 1, "Name".to_string(), (w - 2) as usize, dim);
                let cap = "Größe";
                let cx = w.saturating_sub(display_width(cap) as u16 + 1);
                buf.set_stringn(cx, 1, cap.to_string(), (w - cx) as usize, dim);
            }
        }

        // Sichtbare Zeilen, Auswahl im Blick halten
        if self.sel < self.offset {
            self.offset = self.sel;
        } else if self.sel >= self.offset + view_h {
            self.offset = self.sel - view_h + 1;
        }
        let max_offset = self.entries.len().saturating_sub(view_h);
        self.offset = self.offset.min(max_offset);

        if self.entries.is_empty() {
            buf.set_stringn(
                2,
                top,
                "(leer)".to_string(),
                (w.saturating_sub(2)) as usize,
                dim,
            );
        }

        for i in 0..view_h {
            let ri = self.offset + i;
            if ri >= self.entries.len() {
                break;
            }
            self.draw_row(buf, top + i as u16, ri, w, &st, &reverse);
        }

        // Fußzeile: links die Auswahl, rechts die Position
        let (footer_left, footer_right) = if !self.message.is_empty() {
            (format!(" {}", self.message), String::new())
        } else if let Some(n) = self.entries.get(self.sel) {
            (
                format!(" {}  ({})", n.path.display(), self.size_str(n)),
                format!("{}/{} ", self.sel + 1, self.entries.len()),
            )
        } else {
            (String::new(), String::new())
        };
        buf.set_style(Rect::new(0, h - 1, w, 1), reverse);
        let fw = display_width(&footer_right) as u16;
        let fx = w.saturating_sub(fw);
        buf.set_stringn(fx, h - 1, footer_right, (w - fx) as usize, reverse);
        let fl_max = w.saturating_sub(fw).saturating_sub(1) as usize;
        buf.set_stringn(
            0,
            h - 1,
            fit_width(&footer_left, fl_max),
            fl_max,
            reverse,
        );
    }

    fn draw_row(
        &self,
        buf: &mut ratatui::buffer::Buffer,
        y: u16,
        idx: usize,
        w: u16,
        st: &Styles,
        reverse: &Style,
    ) {
        let n = &self.entries[idx];
        let selected = idx == self.sel;
        let base = if selected { *reverse } else { Style::default() };
        buf.set_style(Rect::new(0, y, w, 1), base);

        let (marker, mut attr) = if n.is_dir {
            ("▸ ", st.dir)
        } else if n.is_link {
            ("  ", st.link)
        } else {
            ("  ", st.file)
        };
        let mut left = format!("{marker}{}", n.name);
        if let Some(t) = &n.link_target {
            left.push_str(" → ");
            left.push_str(t);
        }
        if selected {
            attr = attr.add_modifier(Modifier::REVERSED);
        }

        // Größe rechtsbündig; den Namen davor passend kürzen, damit beide
        // Spalten sauber getrennt bleiben.
        let size = self.size_str(n);
        let size_w = display_width(&size) as u16;
        let sx = w.saturating_sub(size_w + 1);
        let max_left = sx.saturating_sub(1) as usize;
        buf.set_stringn(0, y, fit_width(&left, max_left), max_left, attr);

        let size_style = if selected {
            st.size.add_modifier(Modifier::REVERSED)
        } else {
            st.size
        };
        buf.set_stringn(sx, y, size, (w - sx) as usize, size_style);
    }

    fn show_help(&mut self, term: &mut DefaultTerminal) -> io::Result<()> {
        let keys: [(&str, &str); 12] = [
            ("↑ / k", "nach oben"),
            ("↓ / j", "nach unten"),
            ("Bild ↑ / ↓", "seitenweise"),
            ("Pos1 / End", "Anfang / Ende"),
            ("Enter / →", "Ordner öffnen"),
            ("← / Backspace", "eine Ebene hoch"),
            ("o", "Sortier-Menü"),
            ("s", "Schnell: Name / Größe"),
            ("b", "Einheit: lesbar / Bytes"),
            ("r", "neu einlesen"),
            ("?", "diese Hilfe"),
            ("q / Esc", "beenden"),
        ];
        loop {
            term.draw(|f| {
                self.draw(f);
                draw_help(f, &keys);
            })?;
            match event::read()? {
                Event::Key(k) if k.kind == KeyEventKind::Press => break,
                Event::Resize(..) => {}
                _ => {}
            }
        }
        self.dirty = true;
        Ok(())
    }

    fn show_sort_menu(&mut self, term: &mut DefaultTerminal) -> io::Result<()> {
        let n = SORT_MODES.len();
        let mut sel = SORT_MODES
            .iter()
            .position(|(m, _)| *m == self.sort)
            .unwrap_or(0);
        loop {
            term.draw(|f| {
                self.draw(f);
                draw_sort_menu(f, sel);
            })?;
            match event::read()? {
                Event::Key(k) if k.kind == KeyEventKind::Press => match k.code {
                    KeyCode::Esc | KeyCode::Char('q') => break,
                    KeyCode::Up | KeyCode::Char('k') => sel = (sel + n - 1) % n,
                    KeyCode::Down | KeyCode::Char('j') => sel = (sel + 1) % n,
                    KeyCode::Home | KeyCode::Char('g') => sel = 0,
                    KeyCode::End | KeyCode::Char('G') => sel = n - 1,
                    KeyCode::Enter | KeyCode::Char(' ') => {
                        self.sort = SORT_MODES[sel].0;
                        self.sort_entries();
                        break;
                    }
                    _ => {}
                },
                Event::Resize(..) => {}
                _ => {}
            }
        }
        self.dirty = true;
        Ok(())
    }

    fn handle_key(&mut self, code: KeyCode, term: &mut DefaultTerminal) -> io::Result<bool> {
        let vh = self.view_h();
        let last = self.entries.len().saturating_sub(1);
        match code {
            KeyCode::Char('q') | KeyCode::Esc => return Ok(true),
            KeyCode::Up | KeyCode::Char('k') => self.sel = self.sel.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => self.sel = (self.sel + 1).min(last),
            KeyCode::PageUp => self.sel = self.sel.saturating_sub(vh),
            KeyCode::PageDown => self.sel = (self.sel + vh).min(last),
            KeyCode::Home | KeyCode::Char('g') => self.sel = 0,
            KeyCode::End | KeyCode::Char('G') => self.sel = last,
            KeyCode::Right | KeyCode::Char('l') | KeyCode::Enter | KeyCode::Char(' ') => {
                self.enter()
            }
            KeyCode::Left | KeyCode::Backspace | KeyCode::Char('h') => self.up(),
            KeyCode::Char('o') => self.show_sort_menu(term)?,
            KeyCode::Char('s') => {
                self.sort = if self.sort == SortMode::Name {
                    SortMode::Size
                } else {
                    SortMode::Name
                };
                self.sort_entries();
            }
            KeyCode::Char('b') => self.bytes = !self.bytes,
            KeyCode::Char('r') => self.refresh(),
            KeyCode::Char('?') => self.show_help(term)?,
            _ => {}
        }
        self.dirty = true;
        Ok(false)
    }

    fn event_loop(&mut self, term: &mut DefaultTerminal) -> io::Result<()> {
        loop {
            self.drain();
            if self.dirty {
                term.draw(|f| self.draw(f))?;
                self.dirty = false;
            }
            if event::poll(Duration::from_millis(100))? {
                match event::read()? {
                    Event::Key(k) if k.kind == KeyEventKind::Press => {
                        if self.handle_key(k.code, term)? {
                            break;
                        }
                    }
                    Event::Resize(..) => self.dirty = true,
                    _ => {}
                }
            }
        }
        Ok(())
    }
}

struct Styles {
    dir: Style,
    size: Style,
    link: Style,
    file: Style,
}

/// Kopf-/Listen-Aufteilung: (oberste Listenzeile, sichtbare Zeilen).
///
/// Ab Höhe 4 kommt unter der Kopfzeile eine Trennlinie dazu.
fn layout(h: u16) -> (u16, usize) {
    if h >= 4 {
        (2, (h as usize).saturating_sub(3).max(1))
    } else {
        (1, (h as usize).saturating_sub(2).max(1))
    }
}

/// Anzeigebreite (berücksichtigt breite Zeichen).
fn display_width(s: &str) -> usize {
    UnicodeWidthStr::width(s)
}

/// Kürzt `s` auf höchstens `max` Anzeigespalten; bei Bedarf mit `…`.
fn fit_width(s: &str, max: usize) -> String {
    if max == 0 {
        return String::new();
    }
    if display_width(s) <= max {
        return s.to_string();
    }
    let mut out = String::new();
    let mut w = 0usize;
    for ch in s.chars() {
        let cw = UnicodeWidthChar::width(ch).unwrap_or(0);
        if w + cw > max.saturating_sub(1) {
            break;
        }
        out.push(ch);
        w += cw;
    }
    out.push('…');
    out
}

/// Zentriertes Popup-Rechteck.
fn centered(area: Rect, bw: u16, bh: u16) -> Rect {
    let x = area.x + area.width.saturating_sub(bw) / 2;
    let y = area.y + area.height.saturating_sub(bh) / 2;
    Rect::new(x, y, bw.min(area.width), bh.min(area.height))
}

fn draw_help(f: &mut Frame, keys: &[(&str, &str)]) {
    let area = f.area();
    let bw = area.width.saturating_sub(2).min(48).max(20);
    let bh = keys.len() as u16 + 4;
    let rect = centered(area, bw, bh);
    f.render_widget(Clear, rect);
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" treesize – Hilfe ");
    let inner = block.inner(rect);
    f.render_widget(block, rect);

    let mut lines: Vec<Line> = keys
        .iter()
        .map(|(k, d)| Line::from(format!("{k:<16} {d}")))
        .collect();
    lines.push(Line::from(""));
    lines.push(Line::from("beliebige Taste schließt"));
    f.render_widget(Paragraph::new(lines), inner);
}

fn draw_sort_menu(f: &mut Frame, sel: usize) {
    let area = f.area();
    let bw = area.width.saturating_sub(2).min(34).max(20);
    let bh = SORT_MODES.len() as u16 + 4;
    let rect = centered(area, bw, bh);
    f.render_widget(Clear, rect);
    let block = Block::default().borders(Borders::ALL).title(" Sortierung ");
    let inner = block.inner(rect);
    f.render_widget(block, rect);

    let mut lines: Vec<Line> = Vec::new();
    for (i, (_m, label)) in SORT_MODES.iter().enumerate() {
        let text = format!("• {label}");
        if i == sel {
            lines.push(Line::from(text).style(Style::default().add_modifier(Modifier::REVERSED)));
        } else {
            lines.push(Line::from(text));
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from("Enter wählt · Esc bricht ab"));
    f.render_widget(Paragraph::new(lines), inner);
}

fn size_key_desc(s: Option<u64>) -> i128 {
    match s {
        Some(v) => v as i128,
        None => -1,
    }
}

fn size_key_asc(s: Option<u64>) -> i128 {
    match s {
        Some(v) => v as i128,
        None => i128::MAX,
    }
}

/// Startet die interaktive Oberfläche.
pub fn run(opts: &Options) -> io::Result<()> {
    let mut app = App::new(opts);
    let mut term = ratatui::init();
    app.reload();
    let res = app.event_loop(&mut term);
    ratatui::restore();
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_switches_at_four_rows() {
        assert_eq!(layout(14), (2, 11));
        assert_eq!(layout(4), (2, 1));
        assert_eq!(layout(3), (1, 1));
        assert_eq!(layout(1), (1, 1));
    }

    #[test]
    fn fit_width_truncates_with_ellipsis() {
        assert_eq!(fit_width("abc", 10), "abc");
        assert_eq!(fit_width("abcdef", 4), "abc…");
        assert_eq!(fit_width("abcdef", 1), "…");
        assert_eq!(fit_width("anything", 0), "");
    }

    #[test]
    fn display_width_handles_text() {
        assert_eq!(display_width("Größe"), 5);
        assert_eq!(display_width("abc"), 3);
    }
}
