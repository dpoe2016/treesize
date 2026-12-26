# treesize

Baumstruktur mit Dateigrößen – als interaktive Terminal-Oberfläche oder als
Textausgabe für Skripte und Pipes. Geschrieben in Rust.

## Funktionen

- **Interaktive TUI** (ratatui/crossterm): immer eine Ebene pro Ansicht.
  Mit `Enter` in ein Verzeichnis eintauchen, mit `←`/`Backspace` wieder hoch.
- **Größen im Hintergrund**: Verzeichnisgrößen werden in einem Worker-Thread
  berechnet, die Oberfläche bleibt flüssig. Unvollständige Summen sind mit
  `+` markiert.
- **Sortier-Menü** (`o`): Name ↑/↓, Größe ↓/↑, Zeit ↓/↑ und Typ.
- **Textausgabe** für Skripte und Pipes mit denselben Optionen.
- Farbige Ausgabe, respektiert `NO_COLOR`.

## Installation

```sh
cargo build --release     # erzeugt target/release/treesize
make install              # installiert nach ~/.local/bin
```

Voraussetzungen: Rust (Edition 2021, ab 1.85). Keine weiteren Laufzeit-
Abhängigkeiten.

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
| `--summary` | nur Gesamtgröße je Pfad (wie `du -sh`) |
| `-H`, `--help` | Hilfe |
| `-v`, `--version` | Versionsinfo |

## Entwicklung

```sh
make check     # cargo build + cargo test
cargo test     # nur Tests
cargo run -- --no-tui -d 2 .
```

## Aufbau

| Datei | Beschreibung |
|---|---|
| `src/main.rs` | Einstiegspunkt: Optionen, TUI/Text-Dispatch |
| `src/cli.rs` | Optionsparsing und Hilfe |
| `src/size.rs` | Größenberechnung und -formatierung |
| `src/text.rs` | Textausgabe (Baum) |
| `src/tui.rs` | Interaktive Terminal-Oberfläche |
| `Cargo.toml` | Abhängigkeiten (ratatui) |
| `Makefile` | `build`, `install`, `uninstall`, `check`, `test` |

## Lizenz

MIT – siehe [LICENSE](LICENSE).
