//! Local LLM engines: built-in Ollama / LM Studio / llama.cpp plus custom
//! OpenAI-compatible endpoints from dev.toml.

use std::time::Duration;

use super::client::{self, ModelInfo};
use crate::dev::store;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Ollama,
    LmStudio,
    LlamaCpp,
    Custom,
}

#[derive(Debug, Clone)]
pub struct Engine {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub base: String,
    pub api_key: String,
}

impl Engine {
    /// Does traffic stay on this machine?
    pub fn is_local(&self) -> bool {
        let host = self
            .base
            .split("://")
            .nth(1)
            .unwrap_or(&self.base)
            .split(['/', ':'])
            .next()
            .unwrap_or("");
        matches!(host, "localhost" | "127.0.0.1" | "::1" | "[::1]")
    }
}

#[derive(Debug, Clone, Default)]
pub struct Status {
    pub online: bool,
    pub version: Option<String>,
    pub models: Vec<ModelInfo>,
    /// (model, VRAM bytes) loaded right now (Ollama).
    pub loaded: Vec<(String, u64)>,
    pub error: Option<String>,
}

pub fn all() -> Vec<Engine> {
    let mut v = vec![
        Engine {
            id: "ollama".into(),
            name: "Ollama".into(),
            kind: Kind::Ollama,
            base: std::env::var("OLLAMA_HOST")
                .ok()
                .filter(|h| h.starts_with("http"))
                .unwrap_or_else(|| "http://127.0.0.1:11434".into()),
            api_key: String::new(),
        },
        Engine {
            id: "lmstudio".into(),
            name: "LM Studio".into(),
            kind: Kind::LmStudio,
            base: "http://127.0.0.1:1234".into(),
            api_key: String::new(),
        },
        Engine {
            id: "llamacpp".into(),
            name: "llama.cpp server".into(),
            kind: Kind::LlamaCpp,
            base: "http://127.0.0.1:8080".into(),
            api_key: String::new(),
        },
    ];
    for c in store::get().ai.custom {
        v.push(Engine {
            id: format!("custom:{}", c.name),
            name: c.name.clone(),
            kind: Kind::Custom,
            base: c.url.trim_end_matches('/').trim_end_matches("/v1").to_string(),
            api_key: c.api_key.clone(),
        });
    }
    v
}

pub fn find(id: &str) -> Option<Engine> {
    all().into_iter().find(|e| e.id == id)
}

/// Quick TCP check so offline engines don't cost an HTTP timeout.
fn port_open(base: &str) -> bool {
    use std::net::ToSocketAddrs;
    let hostport = base.split("://").nth(1).unwrap_or(base).split('/').next().unwrap_or("");
    let Ok(mut addrs) = hostport.to_socket_addrs() else { return false };
    addrs.next().is_some_and(|a| std::net::TcpStream::connect_timeout(&a, Duration::from_millis(300)).is_ok())
}

/// Blocking probe (call from a worker thread).
pub fn probe(e: &Engine) -> Status {
    if !port_open(&e.base) {
        return Status::default();
    }
    let mut st = Status { online: true, ..Default::default() };
    let res = match e.kind {
        Kind::Ollama => client::ollama_version(&e.base).and_then(|v| {
            st.version = Some(v);
            st.loaded = client::ollama_ps(&e.base).unwrap_or_default();
            client::ollama_tags(&e.base)
        }),
        _ => client::list_models(&e.base, &e.api_key),
    };
    match res {
        Ok(m) => st.models = m,
        Err(err) => st.error = Some(err.to_string()),
    }
    st
}

/// Models that fit an 8 GB GPU well, suggested when Ollama has none.
pub const SUGGESTED: &[(&str, &str)] = &[
    ("qwen2.5-coder:7b", "code · 4.7 GB"),
    ("llama3.1:8b", "general · 4.9 GB"),
    ("deepseek-r1:7b", "reasoning · 4.7 GB"),
    ("qwen2.5-coder:1.5b", "fast autocomplete · 1 GB"),
];

/// Start `ollama serve` detached from GR3YB4RT (only on an explicit click).
pub fn start_ollama() -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    let bin = crate::dev::profiles::find_in_path("ollama").unwrap_or_else(|| "ollama".into());
    std::process::Command::new(bin)
        .arg("serve")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .spawn()
        .map(|_| ())
}

pub fn human_size(bytes: u64) -> String {
    let gb = bytes as f64 / 1e9;
    if gb >= 1.0 { format!("{gb:.1} GB") } else { format!("{:.0} MB", bytes as f64 / 1e6) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locality() {
        let mk = |b: &str| Engine {
            id: "x".into(),
            name: "x".into(),
            kind: Kind::Custom,
            base: b.into(),
            api_key: String::new(),
        };
        assert!(mk("http://127.0.0.1:11434").is_local());
        assert!(mk("http://localhost:1234").is_local());
        assert!(!mk("http://192.168.1.20:8000").is_local());
        assert!(!mk("https://api.example.com").is_local());
    }
}
