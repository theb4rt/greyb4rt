//! `~/.config/greyb4rt/dev.toml`: profiles, AI engines, projects and workspaces.
//!
//! Unlike `config.toml` (hand-edited, rewritten line by line), this file is
//! owned by the DEV panel and serialized whole.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DevConfig {
    /// Process names treated as AI agents by the monitor.
    pub agents: Vec<String>,
    /// Folders scanned for git projects.
    pub project_roots: Vec<String>,
    pub ai: AiConfig,
    // Empty lists are not written, so `[[profiles]]` / `[[workspaces]]`
    // can be appended by hand without clashing with `x = []`.
    #[serde(rename = "profiles", skip_serializing_if = "Vec::is_empty")]
    pub profiles: Vec<Profile>,
    #[serde(rename = "workspaces", skip_serializing_if = "Vec::is_empty")]
    pub workspaces: Vec<Workspace>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    /// Command typed into the shell on start (empty = just a shell).
    pub command: String,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub env_unset: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// Accent color of the pane bar / badge.
    pub color: String,
    /// Nerd Font glyph shown in the tab title.
    pub icon: String,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            name: String::new(),
            command: String::new(),
            env: BTreeMap::new(),
            env_unset: Vec::new(),
            cwd: None,
            color: "#cc00ff".into(),
            icon: "\u{f489}".into(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiConfig {
    /// Active engine id ("ollama", "lmstudio", "llamacpp" or a custom name).
    pub engine: String,
    pub model: String,
    /// Extra OpenAI-compatible endpoints.
    #[serde(rename = "custom", skip_serializing_if = "Vec::is_empty")]
    pub custom: Vec<CustomEngine>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomEngine {
    pub name: String,
    /// Base URL without `/v1`, e.g. `http://192.168.1.20:8000`.
    pub url: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub api_key: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Workspace {
    pub name: String,
    pub dir: String,
    pub tabs: Vec<WorkspaceTab>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceTab {
    #[serde(default)]
    pub title: String,
    pub layout: Layout,
}

/// A split tree: either a pane or two children split right/down.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Layout {
    Split {
        /// "right" (side by side) or "down" (stacked).
        split: String,
        #[serde(default = "half")]
        ratio: f64,
        a: Box<Layout>,
        b: Box<Layout>,
    },
    Pane(PaneSpec),
}

fn half() -> f64 {
    0.5
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PaneSpec {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// Relative to the workspace dir, or absolute.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
}

pub const DEFAULT_AGENTS: &[&str] =
    &["claude", "codex", "gemini", "aider", "opencode", "ollama", "goose", "cursor-agent"];

pub fn path() -> Option<PathBuf> {
    crate::config::config_dir().map(|d| d.join("dev.toml"))
}

/// Expand a leading `~/`.
pub fn expand(p: &str) -> PathBuf {
    match (p.strip_prefix("~/"), dirs::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ if p == "~" => dirs::home_dir().unwrap_or_default(),
        _ => PathBuf::from(p),
    }
}

/// Inverse of `expand`, for display and storage.
pub fn contract(p: &std::path::Path) -> String {
    if let Some(home) = dirs::home_dir()
        && let Ok(rest) = p.strip_prefix(&home)
    {
        return format!("~/{}", rest.display());
    }
    p.display().to_string()
}

impl DevConfig {
    pub fn parse(text: &str) -> anyhow::Result<Self> {
        let mut c: DevConfig = toml::from_str(text)?;
        c.fill_defaults();
        Ok(c)
    }

    fn fill_defaults(&mut self) {
        if self.agents.is_empty() {
            self.agents = DEFAULT_AGENTS.iter().map(|s| s.to_string()).collect();
        }
        if self.project_roots.is_empty() {
            self.project_roots = vec!["~/Projects".into()];
        }
        if self.ai.engine.is_empty() {
            self.ai.engine = "ollama".into();
        }
    }

    pub fn to_toml(&self) -> String {
        let body = toml::to_string_pretty(self).unwrap_or_default();
        format!(
            "# GR3YB4RT DEV panel: profiles, local AI, projects and workspaces.\n\
             # Managed by the app (ctrl+shift+l) but safe to edit by hand.\n\n{body}"
        )
    }
}

thread_local! {
    static DEV: RefCell<Option<DevConfig>> = const { RefCell::new(None) };
    /// Parse error of the file on disk: while set, nothing is written back,
    /// so a typo never costs the user their profiles.
    static ERROR: RefCell<Option<String>> = const { RefCell::new(None) };
}

pub fn error() -> Option<String> {
    ERROR.with(|e| e.borrow().clone())
}

/// Load (or create with auto-detected profiles) on first use.
pub fn get() -> DevConfig {
    DEV.with(|d| {
        if d.borrow().is_none() {
            *d.borrow_mut() = Some(load());
        }
        d.borrow().clone().unwrap_or_default()
    })
}

fn load() -> DevConfig {
    let Some(p) = path() else { return fresh() };
    match std::fs::read_to_string(&p) {
        Ok(text) => match DevConfig::parse(&text) {
            Ok(c) => {
                ERROR.with(|e| *e.borrow_mut() = None);
                c
            }
            Err(err) => {
                log::warn!("dev.toml: {err}");
                ERROR.with(|e| *e.borrow_mut() = Some(err.to_string()));
                let mut c = DevConfig::default();
                c.fill_defaults();
                c
            }
        },
        Err(_) => {
            let c = fresh();
            save_to_disk(&c);
            c
        }
    }
}

fn fresh() -> DevConfig {
    let mut c = DevConfig { profiles: super::profiles::detect(), ..Default::default() };
    c.fill_defaults();
    c
}

/// Re-read the file (hot reload). Returns true if it changed.
pub fn reload() -> bool {
    let new = load();
    DEV.with(|d| {
        let changed = d.borrow().as_ref() != Some(&new);
        *d.borrow_mut() = Some(new);
        changed
    })
}

/// Mutate and persist.
pub fn update(f: impl FnOnce(&mut DevConfig)) {
    let mut c = get();
    f(&mut c);
    save_to_disk(&c);
    DEV.with(|d| *d.borrow_mut() = Some(c));
}

fn save_to_disk(c: &DevConfig) {
    if error().is_some() {
        log::warn!("dev.toml has errors: not overwriting it");
        return;
    }
    let Some(p) = path() else { return };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    crate::config::mark_self_write();
    if let Err(e) = std::fs::write(&p, c.to_toml()) {
        log::warn!("cannot write dev.toml: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut c = DevConfig::parse("").unwrap();
        c.profiles.push(Profile {
            name: "Claude · Work".into(),
            command: "claude".into(),
            env: [("CLAUDE_CONFIG_DIR".to_string(), "~/.claude-work".to_string())].into(),
            ..Default::default()
        });
        c.workspaces.push(Workspace {
            name: "demo".into(),
            dir: "~/Projects/demo".into(),
            tabs: vec![WorkspaceTab {
                title: "dev".into(),
                layout: Layout::Split {
                    split: "right".into(),
                    ratio: 0.6,
                    a: Box::new(Layout::Pane(PaneSpec {
                        profile: Some("Claude · Work".into()),
                        ..Default::default()
                    })),
                    b: Box::new(Layout::Pane(PaneSpec {
                        command: Some("nvim .".into()),
                        ..Default::default()
                    })),
                },
            }],
        });
        let text = c.to_toml();
        let back = DevConfig::parse(&text).unwrap();
        assert_eq!(back, c);
        assert_eq!(back.agents.len(), DEFAULT_AGENTS.len());
    }

    #[test]
    fn example_file_parses() {
        let c = DevConfig::parse(include_str!("../../data/dev.example.toml")).unwrap();
        assert_eq!(c.profiles.len(), 2);
        assert_eq!(c.profiles[1].env["CLAUDE_CONFIG_DIR"], "~/.claude-work");
        assert!(matches!(c.workspaces[0].tabs[0].layout, Layout::Split { .. }));
    }

    #[test]
    fn appending_by_hand_does_not_clash() {
        let c = DevConfig::parse("").unwrap();
        let mut text = c.to_toml();
        text.push_str("\n[[workspaces]]\nname = \"w\"\ndir = \"~/x\"\n[[profiles]]\nname = \"P\"\n");
        let back = DevConfig::parse(&text).unwrap();
        assert_eq!(back.workspaces.len(), 1);
        assert_eq!(back.profiles.len(), 1);
    }

    #[test]
    fn hand_written_layout() {
        let text = r#"
[[workspaces]]
name = "x"
dir = "~/p/x"
[[workspaces.tabs]]
title = "dev"
layout = { split = "down", a = { command = "htop" }, b = { profile = "Shell" } }
"#;
        let c = DevConfig::parse(text).unwrap();
        match &c.workspaces[0].tabs[0].layout {
            Layout::Split { split, ratio, .. } => {
                assert_eq!(split, "down");
                assert_eq!(*ratio, 0.5);
            }
            _ => panic!("expected split"),
        }
    }
}
