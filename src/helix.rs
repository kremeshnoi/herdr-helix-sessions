use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::thread;

use serde_json::{Value, json};

use crate::herdr::{Result, home_dir, rpc};

const PROCESS_NAMES: &[&str] = &["hx", "helix"];
const MODIFIED_MARK: &str = "[+]";
const READONLY_MARK: &str = "[readonly]";
const SCRATCH_NAME: &str = "[scratch]";
const STATUSLINE_CANDIDATES: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Idle,
    Working,
    Unknown,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            State::Idle => "idle",
            State::Working => "working",
            State::Unknown => "unknown",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Session {
    pub pane_id: String,
    pub workspace_label: String,
    pub workspace_number: u64,
    pub tab_label: String,
    pub tab_number: u64,
    pub tab_visible: bool,
    pub cwd: String,
    pub focused: bool,
    pub file: String,
    pub modified: bool,
    pub state: State,
}

impl Session {
    pub fn title(&self) -> String {
        let name = if !self.file.is_empty() {
            self.file.clone()
        } else {
            Path::new(&self.cwd)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| SCRATCH_NAME.into())
        };
        if self.modified {
            format!("{name} {MODIFIED_MARK}")
        } else {
            name
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "pane_id": self.pane_id,
            "workspace": self.workspace_label,
            "tab": self.tab_label,
            "cwd": self.cwd,
            "focused": self.focused,
            "file": self.file,
            "modified": self.modified,
            "state": self.state.name(),
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Statusline {
    pub file: String,
    pub modified: bool,
}

fn shorten_home(path: &str) -> String {
    let home = home_dir();
    let home = home.to_string_lossy();
    match path.strip_prefix(home.as_ref()) {
        Some(rest) if !home.is_empty() => format!("~{rest}"),
        _ => path.to_owned(),
    }
}

fn expand_home(path: &str) -> PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => home_dir().join(rest),
        None => PathBuf::from(path),
    }
}

fn helix_cwd(pane_id: &str) -> Option<String> {
    let result = rpc("pane.process_info", json!({ "pane_id": pane_id })).ok()?;
    result["process_info"]["foreground_processes"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|process| {
            process["name"]
                .as_str()
                .is_some_and(|name| PROCESS_NAMES.contains(&name))
        })
        .map(|process| process["cwd"].as_str().unwrap_or_default().to_owned())
}

fn is_spinner(char: char) -> bool {
    ('\u{2800}'..='\u{28ff}').contains(&char)
}

fn segments(line: &str) -> Vec<&str> {
    line.split("  ")
        .map(|segment| segment.trim().trim_start_matches(is_spinner).trim())
        .filter(|segment| !segment.is_empty())
        .collect()
}

fn file_candidate(segment: &str) -> String {
    segment
        .replace(MODIFIED_MARK, "")
        .replace(READONLY_MARK, "")
        .trim()
        .to_owned()
}

pub fn parse_statusline(line: &str, cwd: &Path) -> Option<Statusline> {
    let modified = line.contains(MODIFIED_MARK);
    segments(line)
        .into_iter()
        .map(file_candidate)
        .find(|file| {
            if file == SCRATCH_NAME {
                return true;
            }
            let path = expand_home(file);
            !file.is_empty() && cwd.join(path).exists()
        })
        .map(|file| Statusline { file, modified })
}

pub fn find_statusline(screen: &str, cwd: &Path) -> Option<Statusline> {
    let lines: Vec<&str> = screen.lines().collect();
    lines
        .iter()
        .rev()
        .take(STATUSLINE_CANDIDATES)
        .find_map(|line| parse_statusline(line, cwd))
}

fn read_screen(pane_id: &str) -> Option<String> {
    let mut result = rpc(
        "pane.read",
        json!({ "pane_id": pane_id, "source": "visible", "format": "text" }),
    )
    .ok()?;
    result["read"]["text"].take().as_str().map(str::to_owned)
}

fn query(session: &mut Session, cwd: &Path) {
    let Some(status) =
        read_screen(&session.pane_id).and_then(|screen| find_statusline(&screen, cwd))
    else {
        return;
    };
    session.file = status.file;
    session.modified = status.modified;
    session.state = if status.modified {
        State::Working
    } else {
        State::Idle
    };
}

fn labels_by_id(items: &Value, id_key: &str) -> HashMap<String, (String, u64)> {
    items
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let id = item[id_key].as_str()?.to_owned();
            let label = item["label"].as_str().unwrap_or(&id).to_owned();
            Some((id, (label, item["number"].as_u64().unwrap_or_default())))
        })
        .collect()
}

pub fn collect(own_pane_id: Option<&str>) -> Result<Vec<Session>> {
    let result = rpc("session.snapshot", json!({}))?;
    let snapshot = &result["snapshot"];
    let workspaces = labels_by_id(&snapshot["workspaces"], "workspace_id");
    let tabs = labels_by_id(&snapshot["tabs"], "tab_id");
    let focused_pane = snapshot["focused_pane_id"].as_str();
    let mut tab_counts: HashMap<&str, usize> = HashMap::new();
    for tab in snapshot["tabs"].as_array().into_iter().flatten() {
        if let Some(workspace_id) = tab["workspace_id"].as_str() {
            *tab_counts.entry(workspace_id).or_default() += 1;
        }
    }

    let mut found: Vec<(Session, PathBuf)> = Vec::new();
    for pane in snapshot["panes"].as_array().into_iter().flatten() {
        let Some(pane_id) = pane["pane_id"].as_str() else {
            continue;
        };
        if Some(pane_id) == own_pane_id {
            continue;
        }
        let Some(process_cwd) = helix_cwd(pane_id) else {
            continue;
        };
        let workspace_id = pane["workspace_id"].as_str().unwrap_or_default();
        let (workspace_label, workspace_number) = workspaces
            .get(workspace_id)
            .cloned()
            .unwrap_or_else(|| (workspace_id.to_owned(), 0));
        let (tab_label, tab_number) = pane["tab_id"]
            .as_str()
            .and_then(|tab_id| tabs.get(tab_id).cloned())
            .unwrap_or_default();
        let cwd = Some(process_cwd.as_str())
            .filter(|cwd| !cwd.is_empty())
            .or(pane["foreground_cwd"].as_str())
            .or(pane["cwd"].as_str())
            .unwrap_or_default()
            .to_owned();
        let session = Session {
            pane_id: pane_id.to_owned(),
            workspace_label,
            workspace_number,
            tab_label,
            tab_number,
            tab_visible: tab_counts.get(workspace_id).copied().unwrap_or_default() > 1,
            cwd: shorten_home(&cwd),
            focused: Some(pane_id) == focused_pane,
            file: String::new(),
            modified: false,
            state: State::Unknown,
        };
        found.push((session, PathBuf::from(cwd)));
    }

    thread::scope(|scope| {
        for (session, cwd) in found.iter_mut() {
            scope.spawn(|| query(session, cwd));
        }
    });

    let mut sessions: Vec<Session> = found.into_iter().map(|(session, _)| session).collect();
    sessions.sort_by(|a, b| {
        (a.workspace_number, a.tab_number, &a.pane_id).cmp(&(
            b.workspace_number,
            b.tab_number,
            &b.pane_id,
        ))
    });
    Ok(sessions)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    }

    #[test]
    fn parses_centered_statusline() {
        let line = "                ⠋ src/main.rs [+]                    W ● 20";
        assert_eq!(
            parse_statusline(line, &fixture()),
            Some(Statusline {
                file: "src/main.rs".into(),
                modified: true,
            })
        );
    }

    #[test]
    fn parses_default_statusline() {
        let line = " NOR   Cargo.toml                         1 sel  1:1 ";
        assert_eq!(
            parse_statusline(line, &fixture()),
            Some(Statusline {
                file: "Cargo.toml".into(),
                modified: false,
            })
        );
    }

    #[test]
    fn skips_command_line_below_statusline() {
        let screen = "  1 fn main() {}\n      Cargo.toml [+]      \n'Cargo.toml' written";
        assert_eq!(
            find_statusline(screen, &fixture()),
            Some(Statusline {
                file: "Cargo.toml".into(),
                modified: true,
            })
        );
    }

    #[test]
    fn accepts_scratch_buffer() {
        let line = " NOR   [scratch] [+]      1 sel  1:1 ";
        assert_eq!(
            parse_statusline(line, &fixture()),
            Some(Statusline {
                file: SCRATCH_NAME.into(),
                modified: true,
            })
        );
    }

    #[test]
    fn rejects_lines_without_a_file() {
        assert_eq!(parse_statusline("  ~", &fixture()), None);
    }
}
