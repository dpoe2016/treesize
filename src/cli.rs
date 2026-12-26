//! Kommandozeilen-Optionen und Hilfe.

pub const VERSION: &str = "1.0.0";

pub const HELP: &str = "\
treesize – Baumstruktur mit Dateigrößen

Verwendung: treesize [OPTIONEN] [PFAD ...]

In einem echten Terminal startet automatisch eine interaktive
Terminal-Oberfläche (Navigation mit Pfeiltasten, q zum Beenden).
Für Skripte und Pipes wird die Textausgabe verwendet.

Optionen:
  -d, --depth N     Maximale Tiefe (Standard: unbegrenzt)
  -h, --human       Größen lesbar (KB, MB, GB) – Standard
  -b, --bytes       Größen in Bytes
  -s, --sort        Nach Größe sortieren (größte zuerst)
  --size-only       Nur Ordnergrößen, keine Dateieinträge
  --ext FILTER      Nur Dateien mit passender Erweiterung (z.B. '*.sh')
  --color           Farben an
  --no-color        Farben aus
  --no-tui          Textausgabe erzwingen (keine TUI)
  -n, --no-indent   Keine Einrückung
  -a, --all         Leere Verzeichnisse markieren
  --summary         Nur Gesamtgröße je Pfad
  -H, --help        Diese Hilfe
  -v, --version     Versionsinfo

Beispiele:
  treesize ~/projects                    # Interaktiv im Terminal
  treesize --no-tui -d 2 src/            # Textausgabe, 2 Ebenen tief
  treesize --no-tui --size-only --sort . # Nur Ordner, nach Größe sortiert
  treesize --no-tui --ext '*.go' .       # Nur Go-Dateien
";

/// Geparste Optionen. Entspricht der bisherigen Bash-/Python-Oberfläche.
pub struct Options {
    /// Maximale Tiefe (`None` = unbegrenzt).
    pub depth: Option<usize>,
    /// Größen in Bytes statt lesbar.
    pub bytes: bool,
    /// Nach Größe sortieren (größte zuerst).
    pub sort_by_size: bool,
    /// Nur Ordnergrößen, keine Dateieinträge.
    pub size_only: bool,
    /// Nur Dateien mit passendem Glob-Muster (z. B. `*.sh`).
    pub ext: Option<String>,
    /// Keine Einrückung / Baumzeichen.
    pub no_indent: bool,
    /// Leere Verzeichnisse markieren.
    pub all: bool,
    /// Nur Gesamtgröße je Pfad ausgeben.
    pub summary_only: bool,
    /// Farben an (Standard) oder aus.
    pub color: bool,
    /// Textausgabe erzwingen (keine TUI).
    pub no_tui: bool,
    /// Zu durchsuchende Pfade.
    pub paths: Vec<String>,
}

pub enum Parsed {
    Run(Options),
    Help,
    Version,
    Error(String),
}

impl Options {
    fn new() -> Self {
        Options {
            depth: None,
            bytes: false,
            sort_by_size: false,
            size_only: false,
            ext: None,
            no_indent: false,
            all: false,
            summary_only: false,
            color: true,
            no_tui: false,
            paths: Vec::new(),
        }
    }
}

fn is_number(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// Argumente parsen. Fehlermeldungen gleichen dem bisherigen Verhalten.
pub fn parse(args: &[String]) -> Parsed {
    let mut opts = Options::new();
    let mut paths: Vec<String> = Vec::new();
    let mut i = 0;

    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "-d" | "--depth" => {
                if i + 1 < args.len() && is_number(&args[i + 1]) {
                    opts.depth = args[i + 1].parse().ok();
                    i += 2;
                } else {
                    return Parsed::Error("--depth erwartet eine Zahl".into());
                }
            }
            "-h" | "--human" => {
                opts.bytes = false;
                i += 1;
            }
            "-b" | "--bytes" => {
                opts.bytes = true;
                i += 1;
            }
            "-s" | "--sort" => {
                opts.sort_by_size = true;
                i += 1;
            }
            "--size-only" => {
                opts.size_only = true;
                i += 1;
            }
            "--ext" => {
                if i + 1 < args.len() {
                    opts.ext = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    return Parsed::Error("--ext erwartet ein Muster".into());
                }
            }
            "--color" => {
                opts.color = true;
                i += 1;
            }
            "--no-color" => {
                opts.color = false;
                i += 1;
            }
            "-n" | "--no-indent" => {
                opts.no_indent = true;
                i += 1;
            }
            "-a" | "--all" => {
                opts.all = true;
                i += 1;
            }
            "--summary" => {
                opts.summary_only = true;
                i += 1;
            }
            "--no-tui" => {
                opts.no_tui = true;
                i += 1;
            }
            "-H" | "--help" => return Parsed::Help,
            "-v" | "--version" => return Parsed::Version,
            "--" => {
                paths.extend(args[i + 1..].iter().cloned());
                break;
            }
            _ => {
                if a.starts_with('-') && a != "-" {
                    return Parsed::Error(format!("unbekannte Option: {a}"));
                }
                paths.push(a.to_string());
                i += 1;
            }
        }
    }

    if paths.is_empty() {
        paths.push(".".to_string());
    }
    opts.paths = paths;
    Parsed::Run(opts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str]) -> Parsed {
        let owned: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        parse(&owned)
    }

    #[test]
    fn defaults_to_cwd() {
        match p(&[]) {
            Parsed::Run(o) => {
                assert_eq!(o.paths, vec!["."]);
                assert!(o.color);
                assert!(o.depth.is_none());
                assert!(!o.bytes);
            }
            _ => panic!("erwartete Run"),
        }
    }

    #[test]
    fn parses_depth_and_flags() {
        match p(&["-d", "3", "-b", "-s", "--no-color", "x"]) {
            Parsed::Run(o) => {
                assert_eq!(o.depth, Some(3));
                assert!(o.bytes);
                assert!(o.sort_by_size);
                assert!(!o.color);
                assert_eq!(o.paths, vec!["x"]);
            }
            _ => panic!("erwartete Run"),
        }
    }

    #[test]
    fn rejects_bad_depth() {
        assert!(matches!(p(&["-d", "x"]), Parsed::Error(_)));
        assert!(matches!(p(&["--depth"]), Parsed::Error(_)));
    }

    #[test]
    fn rejects_unknown_option() {
        assert!(matches!(p(&["--nope"]), Parsed::Error(_)));
    }

    #[test]
    fn help_and_version() {
        assert!(matches!(p(&["-H"]), Parsed::Help));
        assert!(matches!(p(&["--version"]), Parsed::Version));
    }

    #[test]
    fn double_dash_stops_parsing() {
        match p(&["--", "-weird"]) {
            Parsed::Run(o) => assert_eq!(o.paths, vec!["-weird"]),
            _ => panic!("erwartete Run"),
        }
    }
}
