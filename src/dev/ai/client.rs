//! Blocking HTTP client for local LLM engines (run it off the main thread).
//!
//! Chat goes through the OpenAI-compatible API that Ollama, LM Studio,
//! llama.cpp and vLLM all expose; Ollama's native API adds model management.

use std::io::{BufRead, BufReader};
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelInfo {
    pub name: String,
    pub size: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct Msg {
    pub role: &'static str,
    pub content: String,
}

fn agent(read_timeout: Duration) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_millis(400))
        .timeout_read(read_timeout)
        .build()
}

fn get_json(url: &str, key: &str) -> Result<Value> {
    let mut req = agent(Duration::from_secs(3)).get(url);
    if !key.is_empty() {
        req = req.set("Authorization", &format!("Bearer {key}"));
    }
    Ok(req.call()?.into_json()?)
}

/// `GET /v1/models` (OpenAI-compatible).
pub fn list_models(base: &str, key: &str) -> Result<Vec<ModelInfo>> {
    let v = get_json(&format!("{base}/v1/models"), key)?;
    let data = v["data"].as_array().ok_or_else(|| anyhow!("unexpected /v1/models answer"))?;
    Ok(data
        .iter()
        .filter_map(|m| m["id"].as_str())
        .map(|id| ModelInfo { name: id.to_string(), size: None })
        .collect())
}

pub fn ollama_version(base: &str) -> Result<String> {
    let v = get_json(&format!("{base}/api/version"), "")?;
    Ok(v["version"].as_str().unwrap_or("?").to_string())
}

pub fn ollama_tags(base: &str) -> Result<Vec<ModelInfo>> {
    let v = get_json(&format!("{base}/api/tags"), "")?;
    Ok(v["models"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|m| {
                    Some(ModelInfo { name: m["name"].as_str()?.to_string(), size: m["size"].as_u64() })
                })
                .collect()
        })
        .unwrap_or_default())
}

/// Models loaded in memory with their VRAM use.
pub fn ollama_ps(base: &str) -> Result<Vec<(String, u64)>> {
    let v = get_json(&format!("{base}/api/ps"), "")?;
    Ok(v["models"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|m| Some((m["name"].as_str()?.to_string(), m["size_vram"].as_u64().unwrap_or(0))))
                .collect()
        })
        .unwrap_or_default())
}

/// Download a model; `progress(status, fraction)` returns false to cancel.
pub fn ollama_pull(base: &str, model: &str, mut progress: impl FnMut(&str, Option<f64>) -> bool) -> Result<()> {
    let resp = agent(Duration::from_secs(600))
        .post(&format!("{base}/api/pull"))
        .send_json(json!({ "model": model, "stream": true }))?;
    for line in BufReader::new(resp.into_reader()).lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let v: Value = serde_json::from_str(&line)?;
        if let Some(e) = v["error"].as_str() {
            return Err(anyhow!("{e}"));
        }
        let frac = match (v["completed"].as_f64(), v["total"].as_f64()) {
            (Some(c), Some(t)) if t > 0.0 => Some(c / t),
            _ => None,
        };
        if !progress(v["status"].as_str().unwrap_or(""), frac) {
            return Ok(());
        }
    }
    Ok(())
}

/// One SSE line of a streamed chat completion.
#[derive(Debug, PartialEq)]
pub enum SseLine {
    Delta(String),
    Done,
    Skip,
}

pub fn parse_sse_line(line: &str) -> Result<SseLine> {
    let Some(data) = line.strip_prefix("data:") else { return Ok(SseLine::Skip) };
    let data = data.trim();
    if data == "[DONE]" {
        return Ok(SseLine::Done);
    }
    if data.is_empty() {
        return Ok(SseLine::Skip);
    }
    let v: Value = serde_json::from_str(data).context("bad stream chunk")?;
    if let Some(e) = v.get("error") {
        return Err(anyhow!("{}", e["message"].as_str().unwrap_or(&e.to_string())));
    }
    Ok(match v["choices"][0]["delta"]["content"].as_str() {
        Some(t) if !t.is_empty() => SseLine::Delta(t.to_string()),
        _ => SseLine::Skip,
    })
}

/// Streamed chat completion. `on_token` returns false to stop.
pub fn chat_stream(
    base: &str,
    key: &str,
    model: &str,
    messages: &[Msg],
    mut on_token: impl FnMut(&str) -> bool,
) -> Result<()> {
    let msgs: Vec<Value> = messages.iter().map(|m| json!({ "role": m.role, "content": m.content })).collect();
    let mut req = agent(Duration::from_secs(300)).post(&format!("{base}/v1/chat/completions"));
    if !key.is_empty() {
        req = req.set("Authorization", &format!("Bearer {key}"));
    }
    let resp = req
        .send_json(json!({ "model": model, "messages": msgs, "stream": true, "temperature": 0.2 }))
        .map_err(|e| match e {
            ureq::Error::Status(code, r) => {
                anyhow!("HTTP {code}: {}", r.into_string().unwrap_or_default().chars().take(300).collect::<String>())
            }
            other => anyhow!("{other}"),
        })?;
    for line in BufReader::new(resp.into_reader()).lines() {
        match parse_sse_line(&line?)? {
            SseLine::Delta(t) => {
                if !on_token(&t) {
                    break;
                }
            }
            SseLine::Done => break,
            SseLine::Skip => {}
        }
    }
    Ok(())
}

/// (used, total) VRAM in MiB of the first NVIDIA GPU.
pub fn gpu_memory() -> Option<(u64, u64)> {
    let out = std::process::Command::new("nvidia-smi")
        .args(["--query-gpu=memory.used,memory.total", "--format=csv,noheader,nounits"])
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    let mut it = s.lines().next()?.split(',').map(|x| x.trim().parse::<u64>().ok());
    Some((it.next()??, it.next()??))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sse_parsing() {
        assert_eq!(
            parse_sse_line(r#"data: {"choices":[{"delta":{"content":"ls -la"}}]}"#).unwrap(),
            SseLine::Delta("ls -la".into())
        );
        assert_eq!(parse_sse_line("data: [DONE]").unwrap(), SseLine::Done);
        assert_eq!(parse_sse_line(": keep-alive").unwrap(), SseLine::Skip);
        assert_eq!(parse_sse_line(r#"data: {"choices":[{"delta":{"role":"assistant"}}]}"#).unwrap(), SseLine::Skip);
        assert!(parse_sse_line(r#"data: {"error":{"message":"model not found"}}"#).is_err());
    }
}
