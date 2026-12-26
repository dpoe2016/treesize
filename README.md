# treesize

Baumstruktur mit Dateigrößen – als interaktive ncurses-Oberfläche oder als
Textausgabe für Skripte und Pipes.

## Funktionen

- **Interaktive TUI** (Python/curses): immer eine Ebene pro Ansicht.
  Mit `Enter` in ein Verzeichnis eintauchen, mit `←`/`Backspace` wieder hoch.
- **Größen im Hintergrund**: Verzeichnisgrößen werden in einem Worker-Thread
  berechnet, die Oberfläche bleibt flüssig. Unvollständige Summen sind mit
  `+` markiert.
- **Sortier-Menü** (`o`): Name ↑/↓, Größe ↓/↑, Zeit ↓/↑ und Typ.
- **Textausgabe** für Skripte und Pipes mit denselben Optionen.
- Farbige Ausgabe, respektiert `NO_COLOR`.

## Installation

```sh
make install          # installiert nach ~/.local/bin
```

Voraussetzungen: `bash`, `python3` (mit `curses`), GNU coreutils (`du`, `stat`).

Deinstallation:

```sh
make uninstall
```

## Verwendung

```sh
treesize                  # interaktiv im aktuellen Verzeichnis
treesize ~/projekte       # interaktiv in einem Pfad
treesize --no-tui -d 2 .  # Textausgabe, 2 Ebenen tief
```

In einem echten Terminal startet automatisch die TUI; bei einer Pipe oder
Umleitung wird die Textausgabe verwendet (wie `git`/`ls`).

### Tasten in der TUI

| Taste | Wirkung |
|---|---|
| `↑`/`k`, `↓`/`j` | navigieren |
| `Bild ↑`/`Bild ↓` | seitenweise |
| `Pos1`/`End` | Anfang / Ende |
| `Enter`/`→` | Verzeichnis öffnen |
| `←`/`Backspace` | eine Ebene hoch |
| `o` | Sortier-Menü |
| `s` | Schnell: Name / Größe |
| `b` | Einheit: lesbar / Bytes |
| `r` | neu einlesen |
| `?` | Hilfe |
| `q`/`Esc` | beenden |

### Optionen

| Option | Bedeutung |
|---|---|
| `-d`, `--depth N` | maximale Tiefe |
| `-h`, `--human` | Größen lesbar (Standard) |
| `-b`, `--bytes` | Größen in Bytes |
| `-s`, `--sort` | nach Größe sortieren |
| `--size-only` | nur Ordnergrößen, keine Dateieinträge |
| `--ext FILTER` | nur Dateien mit passender Erweiterung (z. B. `'*.sh'`) |
| `--color` / `--no-color` | Farben an/aus |
| `--no-tui` | Textausgabe erzwingen |
| `-n`, `--no-indent` | keine Einrückung |
| `-a`, `--all` | leere Verzeichnisse markieren |
| `--summary` | nur Gesamtgröße je Pfad |
| `-H`, `--help` | Hilfe |
| `-v`, `--version` | Versionsinfo |

## Entwicklung

```sh
make check     # Syntaxprüfung (bash -n, py_compile)
```

## Aufbau

| Datei | Beschreibung |
|---|---|
| `treesize` | Einstiegspunkt (Bash): Textausgabe + TUI-Dispatch |
| `treesize_tui.py` | Interaktive ncurses-Oberfläche (Python) |
| `Makefile` | `install`, `uninstall`, `check` |

## Lizenz

MIT – siehe [LICENSE](LICENSE).
