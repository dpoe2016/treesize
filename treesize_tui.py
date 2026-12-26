#!/usr/bin/env python3
"""treesize – interaktives ncurses-Interface (Baum mit Dateigrößen).

Zeigt immer nur eine Ebene: die Einträge des aktuellen Verzeichnisses.
Mit Enter taucht man in ein Verzeichnis ein, mit ←/Backspace geht man
wieder eine Ebene hoch. Größen werden im Hintergrund berechnet, damit
die Oberfläche flüssig bleibt.
"""

import curses
import fnmatch
import os
import queue
import sys
import threading

UNITS = ("B", "KB", "MB", "GB", "TB", "PB")

SORT_MODES = [
    ("name",      "Name  ↑  (A–Z)"),
    ("name_desc", "Name  ↓  (Z–A)"),
    ("size",      "Größe ↓  (groß zuerst)"),
    ("size_asc",  "Größe ↑  (klein zuerst)"),
    ("time",      "Zeit  ↓  (neu zuerst)"),
    ("time_asc",  "Zeit  ↑  (alt zuerst)"),
    ("type",      "Typ / Erweiterung"),
]
SORT_LABELS = {
    "name": "Name ↑", "name_desc": "Name ↓",
    "size": "Größe ↓", "size_asc": "Größe ↑",
    "time": "Zeit ↓", "time_asc": "Zeit ↑",
    "type": "Typ",
}


def fmt_human(n):
    if n is None:
        return "…"
    f = float(n)
    for u in UNITS:
        if f < 1024 or u == UNITS[-1]:
            return f"{int(f)} B" if u == "B" else f"{f:.1f} {u}"
        f /= 1024


def fmt_bytes(n):
    return "…" if n is None else f"{n} B"


def walk_size(path):
    """Scheinbare Größe eines Verzeichnisbaums (wie `du -b`).

    Verzeichnisse selbst tragen nichts bei, nur Dateien (und Symlinks)
    mit ihrer scheinbaren Größe.
    """
    total = 0
    stack = [path]
    while stack:
        p = stack.pop()
        try:
            with os.scandir(p) as it:
                for entry in it:
                    try:
                        if entry.is_dir(follow_symlinks=False):
                            stack.append(entry.path)
                        else:
                            total += entry.stat(follow_symlinks=False).st_size
                    except OSError:
                        pass
        except OSError:
            pass
    return total


def clean(name):
    return name.replace("\n", "?").replace("\t", "?").replace("\r", "?")


class Node:
    __slots__ = ("path", "name", "is_dir", "is_link", "link_target", "size", "mtime")

    def __init__(self, path, name, is_dir):
        self.path = path
        self.name = name
        self.is_dir = is_dir
        self.is_link = False
        self.link_target = None
        self.size = None
        self.mtime = 0.0


class App:
    def __init__(self, stdscr, paths, opts):
        self.stdscr = stdscr
        self.ext = opts["ext"]
        self.max_depth = opts["depth"]
        self.sort_mode = opts["sort"]
        self.unit_mode = opts["unit"]

        self.start_paths = paths
        self.stack = [paths[0] if len(paths) == 1 else None]
        self.entries = []
        self.size_cache = {}
        self.pending = queue.Queue()
        self.results = queue.Queue()
        self.resort = False
        self.sel = 0
        self.offset = 0
        self.dirty = True
        self.message = ""

        if opts.get("color", True) and curses.has_colors():
            curses.start_color()
            curses.use_default_colors()
            curses.init_pair(1, curses.COLOR_BLUE, -1)
            curses.init_pair(2, curses.COLOR_CYAN, -1)
            curses.init_pair(3, curses.COLOR_MAGENTA, -1)
            curses.init_pair(4, curses.COLOR_WHITE, -1)
            self.c_dir = curses.color_pair(1) | curses.A_BOLD
            self.c_size = curses.color_pair(2)
            self.c_link = curses.color_pair(3)
            self.c_file = curses.color_pair(4)
        else:
            self.c_dir = self.c_size = self.c_link = self.c_file = 0

        self.worker = threading.Thread(target=self._worker, daemon=True)
        self.worker.start()
        self._reload()

    # ── Pfad-Helfer ─────────────────────────────────────────────────────────
    @property
    def cwd(self):
        return self.stack[-1]

    @property
    def depth(self):
        return len(self.stack) - 1

    @staticmethod
    def _readlink(path):
        try:
            return clean(os.readlink(path))
        except OSError:
            return "?"

    def _node_from_path(self, path):
        path = path.rstrip("/") or "/"
        name = clean(os.path.basename(path) or path)
        is_link = os.path.islink(path)
        is_dir = os.path.isdir(path) and not is_link
        node = Node(path, name, is_dir)
        if is_link:
            node.is_link = True
            node.link_target = self._readlink(path)
        try:
            st = os.lstat(path)
            node.mtime = st.st_mtime
            if not is_dir:
                node.size = st.st_size
        except OSError:
            if not is_dir:
                node.size = 0
        return node

    def _node_from_entry(self, entry):
        is_link = entry.is_symlink()
        is_dir = entry.is_dir(follow_symlinks=False)
        node = Node(entry.path, clean(entry.name), is_dir)
        if is_link:
            node.is_link = True
            node.link_target = self._readlink(entry.path)
        try:
            st = entry.stat(follow_symlinks=False)
            node.mtime = st.st_mtime
            if not is_dir:
                node.size = st.st_size
        except OSError:
            if not is_dir:
                node.size = 0
        return node

    # ── Modell ──────────────────────────────────────────────────────────────
    def _reload(self):
        self.entries = []
        self.sel = 0
        self.offset = 0
        self.message = ""
        if self.cwd is None:
            for p in self.start_paths:
                if os.path.lexists(p):
                    self.entries.append(self._node_from_path(p))
                else:
                    self.message = f"{p}: nicht gefunden"
        else:
            try:
                with os.scandir(self.cwd) as it:
                    for entry in it:
                        is_dir = entry.is_dir(follow_symlinks=False)
                        if (self.ext and not is_dir
                                and not fnmatch.fnmatch(entry.name, self.ext)):
                            continue
                        self.entries.append(self._node_from_entry(entry))
            except OSError:
                self.message = f"Kann {self.cwd} nicht lesen"
        self._sort_entries()
        for n in self.entries:
            if n.is_dir:
                self._enqueue(n.path)
        self.dirty = True

    def _sort_entries(self):
        mode = self.sort_mode
        if mode == "size":
            self.entries.sort(
                key=lambda c: c.size if c.size is not None else -1, reverse=True)
        elif mode == "size_asc":
            self.entries.sort(
                key=lambda c: c.size if c.size is not None else float("inf"))
        elif mode == "name_desc":
            self.entries.sort(key=lambda c: c.name.lower(), reverse=True)
            self.entries.sort(key=lambda c: not c.is_dir)
        elif mode == "time":
            self.entries.sort(key=lambda c: c.mtime, reverse=True)
        elif mode == "time_asc":
            self.entries.sort(key=lambda c: c.mtime)
        elif mode == "type":
            self.entries.sort(key=lambda c: (not c.is_dir,
                                             os.path.splitext(c.name)[1].lower(),
                                             c.name.lower()))
        else:  # "name"
            self.entries.sort(key=lambda c: (not c.is_dir, c.name.lower()))

    def _enqueue(self, path):
        if path not in self.size_cache:
            self.pending.put(path)

    def _worker(self):
        while True:
            path = self.pending.get()
            if path is None:
                return
            if path in self.size_cache:
                continue
            size = walk_size(path)
            self.size_cache[path] = size
            self.results.put((path, size))

    def _drain(self):
        changed = False
        while True:
            try:
                path, size = self.results.get_nowait()
            except queue.Empty:
                break
            for n in self.entries:
                if n.path == path:
                    n.size = size
                    changed = True
                    break
        if changed:
            if self.sort_mode in ("size", "size_asc"):
                self._sort_entries()
            self.dirty = True

    # ── Navigation ──────────────────────────────────────────────────────────
    def enter(self):
        if not self.entries:
            return
        node = self.entries[self.sel]
        if not node.is_dir:
            self.message = f"{node.name} ist kein Verzeichnis"
            return
        if self.max_depth is not None and self.depth >= self.max_depth:
            self.message = "Maximale Tiefe erreicht"
            return
        self.stack.append(node.path)
        self._reload()

    def up(self):
        if len(self.stack) > 1:
            self.stack.pop()
            self._reload()

    def refresh(self):
        self.size_cache.clear()
        self._reload()

    # ── Ansicht ─────────────────────────────────────────────────────────────
    def _view_h(self):
        h, _ = self.stdscr.getmaxyx()
        return max(1, h - 2)

    def _put(self, y, x, text, w, attr=0):
        if x >= w:
            return
        try:
            self.stdscr.addstr(y, x, text[:w - x], attr)
        except curses.error:
            pass

    def _total(self):
        total = 0
        incomplete = False
        for n in self.entries:
            if n.size is None:
                incomplete = True
            else:
                total += n.size
        return total, incomplete

    def draw(self):
        s = self.stdscr
        s.erase()
        h, w = s.getmaxyx()
        if h < 3 or w < 10:
            s.refresh()
            return

        where = self.cwd if self.cwd is not None else "Auswahl"
        total, incomplete = self._total()
        total_str = fmt_human(total) if self.unit_mode == "human" else fmt_bytes(total)
        if incomplete:
            total_str += "+"
        mode = f"[{SORT_LABELS.get(self.sort_mode, self.sort_mode)} · {self.unit_mode}]"
        self._put(0, 0, f" {where}  {mode}", w, curses.A_REVERSE)
        self._put(0, max(0, w - len(total_str) - 2), total_str + " ", w, curses.A_REVERSE)

        view_h = self._view_h()
        if self.sel < self.offset:
            self.offset = self.sel
        elif self.sel >= self.offset + view_h:
            self.offset = self.sel - view_h + 1
        self.offset = max(0, min(self.offset, max(0, len(self.entries) - view_h)))

        if not self.entries:
            self._put(1, 2, "(leer)", w, curses.A_DIM)
        for i in range(view_h):
            ri = self.offset + i
            if ri >= len(self.entries):
                break
            self._draw_row(1 + i, self.entries[ri], ri == self.sel, w)

        if self.message:
            footer = " " + self.message
        elif self.entries:
            node = self.entries[self.sel]
            size = (fmt_human(node.size) if self.unit_mode == "human"
                    else fmt_bytes(node.size))
            footer = f" {node.path}  ({size})"
        else:
            footer = ""
        self._put(h - 1, 0, footer.ljust(w - 1), w, curses.A_REVERSE)
        s.refresh()

    def _draw_row(self, y, node, selected, w):
        if selected:
            try:
                self.stdscr.addstr(y, 0, " " * (w - 1), curses.A_REVERSE)
            except curses.error:
                pass
        if node.is_dir:
            marker = "▸ "
            attr = self.c_dir
        else:
            marker = "  "
            attr = self.c_link if node.is_link else self.c_file
        left = marker + node.name
        if node.is_link and node.link_target is not None:
            left += " → " + node.link_target
        if selected:
            attr |= curses.A_REVERSE
        self._put(y, 0, left, w, attr)
        size = fmt_human(node.size) if self.unit_mode == "human" else fmt_bytes(node.size)
        self._put(y, max(0, w - len(size) - 1), size, w,
                  self.c_size | (curses.A_REVERSE if selected else 0))

    def show_help(self):
        keys = [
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
        ]
        h, w = self.stdscr.getmaxyx()
        bw = min(w - 2, 48)
        bh = len(keys) + 4
        y0 = max(0, (h - bh) // 2)
        x0 = max(0, (w - bw) // 2)
        try:
            win = curses.newwin(bh, bw, y0, x0)
        except curses.error:
            return
        win.erase()
        win.box()
        win.addstr(0, 2, " treesize – Hilfe ", curses.A_BOLD)
        for i, (k, d) in enumerate(keys):
            win.addstr(2 + i, 2, f"{k:<16} {d}"[:bw - 3])
        win.addstr(bh - 2, 2, "beliebige Taste schließt")
        win.refresh()
        win.getch()
        self.dirty = True

    def show_sort_menu(self):
        h, w = self.stdscr.getmaxyx()
        bw = min(w - 2, 34)
        bh = len(SORT_MODES) + 4
        y0 = max(0, (h - bh) // 2)
        x0 = max(0, (w - bw) // 2)
        sel = next((i for i, (k, _) in enumerate(SORT_MODES)
                    if k == self.sort_mode), 0)
        try:
            win = curses.newwin(bh, bw, y0, x0)
        except curses.error:
            return
        win.keypad(True)
        while True:
            win.erase()
            win.box()
            win.addstr(0, 2, " Sortierung ", curses.A_BOLD)
            for i, (k, label) in enumerate(SORT_MODES):
                attr = curses.A_REVERSE if i == sel else 0
                mark = "●" if k == self.sort_mode else " "
                win.addstr(2 + i, 2, f"{mark} {label}"[:bw - 3], attr)
            win.addstr(bh - 2, 2, "Enter wählt · Esc bricht ab"[:bw - 3])
            win.refresh()
            ch = win.getch()
            if ch in (27, ord("q")):
                break
            if ch in (curses.KEY_UP, ord("k")):
                sel = (sel - 1) % len(SORT_MODES)
            elif ch in (curses.KEY_DOWN, ord("j")):
                sel = (sel + 1) % len(SORT_MODES)
            elif ch in (curses.KEY_HOME, ord("g")):
                sel = 0
            elif ch in (curses.KEY_END, ord("G")):
                sel = len(SORT_MODES) - 1
            elif ch in (ord("\n"), ord(" "), curses.KEY_ENTER):
                self.sort_mode = SORT_MODES[sel][0]
                self._sort_entries()
                break
        del win
        self.dirty = True

    def handle_key(self, ch):
        vh = self._view_h()
        last = len(self.entries) - 1
        if ch in (ord("q"), 27):
            return True
        if ch in (curses.KEY_UP, ord("k")):
            self.sel = max(0, self.sel - 1)
        elif ch in (curses.KEY_DOWN, ord("j")):
            self.sel = min(last, self.sel + 1)
        elif ch == curses.KEY_PPAGE:
            self.sel = max(0, self.sel - vh)
        elif ch == curses.KEY_NPAGE:
            self.sel = min(last, self.sel + vh)
        elif ch in (curses.KEY_HOME, ord("g")):
            self.sel = 0
        elif ch in (curses.KEY_END, ord("G")):
            self.sel = max(0, last)
        elif ch in (curses.KEY_RIGHT, ord("l"), ord("\n"), ord(" ")):
            self.enter()
        elif ch in (curses.KEY_LEFT, curses.KEY_BACKSPACE, 127, ord("h")):
            self.up()
        elif ch == ord("o"):
            self.show_sort_menu()
        elif ch == ord("s"):
            self.sort_mode = "size" if self.sort_mode == "name" else "name"
            self._sort_entries()
        elif ch == ord("b"):
            self.unit_mode = "bytes" if self.unit_mode == "human" else "human"
        elif ch == ord("r"):
            self.refresh()
        elif ch == ord("?"):
            self.show_help()
        self.dirty = True
        return False

    def run(self):
        self.stdscr.timeout(100)
        while True:
            self._drain()
            if self.dirty:
                self.draw()
                self.dirty = False
            ch = self.stdscr.getch()
            if ch == -1:
                continue
            if ch == curses.KEY_RESIZE:
                self.dirty = True
                continue
            if self.handle_key(ch):
                break


def parse_args(argv):
    opts = {"depth": None, "sort": "name", "unit": "human", "ext": None,
            "all": False, "color": True}
    paths = []
    i = 0
    while i < len(argv):
        a = argv[i]
        if a in ("-d", "--depth"):
            i += 1
            if i < len(argv) and argv[i].isdigit():
                opts["depth"] = int(argv[i])
            else:
                sys.stderr.write("treesize: --depth erwartet eine Zahl\n")
                sys.exit(1)
        elif a in ("-s", "--sort"):
            opts["sort"] = "size"
        elif a in ("-b", "--bytes"):
            opts["unit"] = "bytes"
        elif a in ("-h", "--human"):
            opts["unit"] = "human"
        elif a == "--ext":
            i += 1
            if i < len(argv):
                opts["ext"] = argv[i]
            else:
                sys.stderr.write("treesize: --ext erwartet ein Muster\n")
                sys.exit(1)
        elif a in ("-a", "--all"):
            opts["all"] = True
        elif a == "--no-color":
            opts["color"] = False
        elif a == "--color":
            opts["color"] = True
        elif a in ("--no-tui", "-n", "--no-indent"):
            pass
        elif a == "--":
            paths.extend(argv[i + 1:])
            break
        elif a.startswith("-") and a != "-":
            sys.stderr.write(f"treesize: unbekannte Option: {a}\n")
            sys.exit(1)
        else:
            paths.append(a)
        i += 1
    if not paths:
        paths = ["."]
    return paths, opts


def main(stdscr, paths, opts):
    curses.curs_set(0)
    stdscr.keypad(True)
    App(stdscr, paths, opts).run()


if __name__ == "__main__":
    _paths, _opts = parse_args(sys.argv[1:])
    try:
        curses.wrapper(main, _paths, _opts)
    except KeyboardInterrupt:
        pass
