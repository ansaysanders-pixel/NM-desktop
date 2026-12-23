//! Model Context Protocol (stdio) gateway for AI agents.
//! Exposes a curated set of `nm_*` tools backed by the NM Desktop core,
//! with observe/operate modes, a runtime pause switch and audit logging.

use anyhow::{bail, ensure, Result};
use sha2::Digest;
use std::{io::{self, BufRead, Write}, path::PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(f64),
    Str(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(fields) => fields.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self { Json::Str(s) => Some(s), _ => None }
    }
    pub fn as_u64(&self) -> Option<u64> {
        match self { Json::Number(n) if *n >= 0.0 => Some(*n as u64), _ => None }
    }
    pub fn string(&self) -> String { self.as_str().unwrap_or("").to_string() }
    pub fn quote(text: &str) -> String {
        let mut out = String::with_capacity(text.len() + 2);
        out.push('"');
        for c in text.chars() {
            match c {
                '"' => out.push_str("\\\""), '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"), '\r' => out.push_str("\\r"), '\t' => out.push_str("\\t"),
                c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
                c => out.push(c),
            }
        }
        out.push('"');
        out
    }
    pub fn serialize(&self) -> String {
        match self {
            Json::Null => "null".into(),
            Json::Bool(v) => v.to_string(),
            Json::Number(v) => format!("{v}"),
            Json::Str(s) => Self::quote(s),
            Json::Array(items) => {
                let parts: Vec<_> = items.iter().map(Json::serialize).collect();
                format!("[{}]", parts.join(","))
            }
            Json::Object(fields) => {
                let parts: Vec<_> = fields.iter().map(|(k, v)| format!("{}:{}", Self::quote(k), v.serialize())).collect();
                format!("{{{}}}", parts.join(","))
            }
        }
    }

    pub fn parse(input: &str) -> Result<Self> {
        let mut parser = Parser { bytes: input.as_bytes(), pos: 0, depth: 0 };
        parser.skip_ws();
        let value = parser.value()?;
        parser.skip_ws();
        ensure!(parser.pos == parser.bytes.len(), "trailing JSON characters");
        Ok(value)
    }
}

const MAX_JSON_DEPTH: usize = 32;

struct Parser<'a> { bytes: &'a [u8], pos: usize, depth: usize }
impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() { self.pos += 1; }
    }
    fn value(&mut self) -> Result<Json> {
        self.skip_ws();
        ensure!(self.depth <= MAX_JSON_DEPTH, "JSON nesting too deep");
        ensure!(self.pos < self.bytes.len(), "unexpected end of JSON");
        match self.bytes[self.pos] {
            b'{' => self.object(),
            b'[' => self.array(),
            b'"' => Ok(Json::Str(self.string()?)),
            b't' => { self.literal("true")?; Ok(Json::Bool(true)) }
            b'f' => { self.literal("false")?; Ok(Json::Bool(false)) }
            b'n' => { self.literal("null")?; Ok(Json::Null) }
            b'-' | b'0'..=b'9' => self.number(),
            _ => bail!("invalid JSON token"),
        }
    }
    fn literal(&mut self, word: &str) -> Result<()> {
        ensure!(self.bytes[self.pos..].starts_with(word.as_bytes()), "invalid literal");
        self.pos += word.len();
        Ok(())
    }
    fn string(&mut self) -> Result<String> {
        ensure!(self.bytes[self.pos] == b'"', "expected string");
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    ensure!(self.pos < self.bytes.len(), "unterminated escape");
                    let esc = self.bytes[self.pos]; self.pos += 1;
                    match esc {
                        b'"' => out.push('"'), b'\\' => out.push('\\'), b'/' => out.push('/'),
                        b'n' => out.push('\n'), b'r' => out.push('\r'), b't' => out.push('\t'),
                        b'b' => out.push('\u{0008}'), b'f' => out.push('\u{000c}'),
                        b'u' => {
                            ensure!(self.pos + 4 <= self.bytes.len(), "invalid unicode escape");
                            let code = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4])?;
                            let value = u32::from_str_radix(code, 16)?;
                            out.push(char::from_u32(value).unwrap_or('\u{fffd}'));
                            self.pos += 4;
                        }
                        _ => bail!("invalid escape"),
                    }
                }
                _ => {
                    let start = self.pos - 1;
                    while self.pos < self.bytes.len() && self.bytes[self.pos] >= 0x80 { self.pos += 1; }
                    out.push_str(std::str::from_utf8(&self.bytes[start..self.pos])?);
                }
            }
        }
        bail!("unterminated string")
    }
    fn number(&mut self) -> Result<Json> {
        let start = self.pos;
        while self.pos < self.bytes.len() && (self.bytes[self.pos].is_ascii_digit() || matches!(self.bytes[self.pos], b'.' | b'-' | b'+' | b'e' | b'E')) { self.pos += 1; }
        ensure!(self.pos - start <= 32, "JSON number too long");
        let value = std::str::from_utf8(&self.bytes[start..self.pos])?.parse::<f64>()?;
        ensure!(value.is_finite(), "JSON number out of range");
        Ok(Json::Number(value))
    }
    fn array(&mut self) -> Result<Json> {
        self.pos += 1;
        self.depth += 1;
        ensure!(self.depth <= MAX_JSON_DEPTH, "JSON nesting too deep");
        let mut items = Vec::new();
        self.skip_ws();
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b']' { self.pos += 1; self.depth -= 1; return Ok(Json::Array(items)); }
        loop {
            items.push(self.value()?);
            self.skip_ws();
            ensure!(self.pos < self.bytes.len(), "unterminated array");
            if self.bytes[self.pos] == b']' { self.pos += 1; self.depth -= 1; return Ok(Json::Array(items)); }
            ensure!(self.bytes[self.pos] == b',', "expected comma");
            self.pos += 1;
        }
    }
    fn object(&mut self) -> Result<Json> {
        self.pos += 1;
        self.depth += 1;
        ensure!(self.depth <= MAX_JSON_DEPTH, "JSON nesting too deep");
        let mut fields = Vec::new();
        self.skip_ws();
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'}' { self.pos += 1; self.depth -= 1; return Ok(Json::Object(fields)); }
        loop {
            self.skip_ws();
            let key = self.string()?;
            self.skip_ws();
            ensure!(self.pos < self.bytes.len() && self.bytes[self.pos] == b':', "expected colon");
            self.pos += 1;
            let value = self.value()?;
            fields.push((key, value));
            self.skip_ws();
            ensure!(self.pos < self.bytes.len(), "unterminated object");
            if self.bytes[self.pos] == b'}' { self.pos += 1; self.depth -= 1; return Ok(Json::Object(fields)); }
            ensure!(self.bytes[self.pos] == b',', "expected comma");
            self.pos += 1;
        }
    }
}

pub struct Gateway {
    pub audit_dir: PathBuf,
    pub paused: bool,
    pub observe_only: bool,
}

impl Gateway {
    pub fn from_env() -> Self {
        Self {
            audit_dir: std::env::var("NMDESK_AUDIT_DIR").map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from(".")),
            paused: std::env::var("NMDESK_MCP_PAUSE").as_deref() == Ok("1"),
            observe_only: std::env::var("NMDESK_MCP_MODE").as_deref() == Ok("observe"),
        }
    }

    pub fn tool_definitions() -> Json {
        let names = [
            ("nm_version", "NM Desktop version and advertised capabilities"),
            ("nm_device_info", "Local device number and name"),
            ("nm_totp_generate", "Generate a TOTP secret and current 6-digit code"),
            ("nm_totp_verify", "Verify a TOTP code against a hex secret"),
            ("nm_wol", "Send a Wake-on-LAN magic packet to a MAC address"),
            ("nm_sysctl", "Run a host action: lock or wol"),
            ("nm_audit_tail", "Read the most recent security audit entries"),
            ("nm_relay_token", "Derive a self-hosted relay token from a shared secret"),
            ("nm_clipboard_encode", "Encode text into an integrity-checked clipboard record"),
            ("nm_clipboard_decode", "Decode and verify a clipboard record"),
            ("nm_file_validate", "Validate a file name for transfer safety"),
            ("nm_quality_presets", "List available video quality presets"),
        ];
        let tools: Vec<Json> = names.iter().map(|(name, desc)| Json::Object(vec![
            ("name".into(), Json::Str(name.to_string())),
            ("description".into(), Json::Str(desc.to_string())),
            ("inputSchema".into(), Json::Object(vec![
                ("type".into(), Json::Str("object".into())),
                ("properties".into(), Json::Object(vec![])),
            ])),
        ])).collect();
        Json::Object(vec![("tools".into(), Json::Array(tools))])
    }

    pub fn handle(&self, request: &Json) -> Option<Json> {
        let id = request.get("id").cloned().unwrap_or(Json::Null);
        let method = request.get("method").map(Json::string).unwrap_or_default();
        if method.starts_with("notifications/") { return None; }
        let result = match method.as_str() {
            "initialize" => Json::Object(vec![
                ("protocolVersion".into(), Json::Str("2024-11-05".into())),
                ("capabilities".into(), Json::Object(vec![("tools".into(), Json::Object(vec![]))])),
                ("serverInfo".into(), Json::Object(vec![
                    ("name".into(), Json::Str("nm-desktop".into())),
                    ("version".into(), Json::Str("0.2.1".into())),
                ])),
            ]),
            "tools/list" => Self::tool_definitions(),
            "tools/call" => {
                let name = request.get("params").and_then(|p| p.get("name")).map(Json::string).unwrap_or_default();
                let args = request.get("params").and_then(|p| p.get("arguments")).cloned().unwrap_or(Json::Object(vec![]));
                let text = match self.call_tool(&name, &args) {
                    Ok(text) => text,
                    Err(err) => format!("ERROR: {err:#}"),
                };
                let _ = crate::audit::append(&self.audit_dir, "mcp_call", &name);
                Json::Object(vec![
                    ("content".into(), Json::Array(vec![Json::Object(vec![
                        ("type".into(), Json::Str("text".into())),
                        ("text".into(), Json::Str(text)),
                    ])])),
                ])
            }
            _ => return Some(Json::Object(vec![
                ("jsonrpc".into(), Json::Str("2.0".into())),
                ("id".into(), id),
                ("error".into(), Json::Object(vec![
                    ("code".into(), Json::Number(-32601.0)),
                    ("message".into(), Json::Str(format!("unknown method: {method}"))),
                ])),
            ])),
        };
        Some(Json::Object(vec![
            ("jsonrpc".into(), Json::Str("2.0".into())),
            ("id".into(), id),
            ("result".into(), result),
        ]))
    }

    fn call_tool(&self, name: &str, args: &Json) -> Result<String> {
        if self.paused { bail!("MCP gateway is paused by the host (hotkey or NMDESK_MCP_PAUSE=1)"); }
        let arg = |key: &str| args.get(key).map(Json::string).unwrap_or_default();
        match name {
            "nm_version" => Ok("NM Desktop 0.2.1 · capabilities=clipboard,batch-files,terminal,portmap,sysctl,mcp".into()),
            "nm_device_info" => {
                let number = std::env::var("NMDESK_DEVICE_ID").unwrap_or_default();
                let name = std::env::var("NMDESK_DEVICE_NAME").or_else(|_| std::env::var("COMPUTERNAME"))
                    .unwrap_or_else(|_| "unknown".into());
                Ok(format!("number={number} name={name}"))
            }
            "nm_totp_generate" => {
                let secret = crate::totp::generate_secret();
                let bytes = crate::totp::parse_secret(&secret)?;
                Ok(format!("secret={secret}\ncode={}", crate::totp::current_code(&bytes)?))
            }
            "nm_totp_verify" => {
                let secret = crate::totp::parse_secret(&arg("secret"))?;
                Ok(format!("valid={}", crate::totp::verify(&secret, &arg("code"))?))
            }
            "nm_wol" | "nm_sysctl" => {
                if self.observe_only { bail!("observe-only mode forbids state-changing tools"); }
                let action = if name == "nm_wol" { crate::sysctl::ACTION_WOL } else {
                    match arg("action").as_str() {
                        "lock" => crate::sysctl::ACTION_LOCK,
                        "wol" => crate::sysctl::ACTION_WOL,
                        _ => bail!("only lock and wol actions are allowed via MCP"),
                    }
                };
                let payload = if action == crate::sysctl::ACTION_WOL {
                    crate::sysctl::parse_mac(&arg("mac"))?.to_vec()
                } else { vec![] };
                Ok(crate::sysctl::execute(action, &payload)?.to_string())
            }
            "nm_audit_tail" => {
                let limit = args.get("limit").and_then(Json::as_u64).unwrap_or(20).min(100) as usize;
                let path = self.audit_dir.join("audit.jsonl");
                if !path.exists() { return Ok("(empty)".into()); }
                let content = std::fs::read_to_string(&path)?;
                let lines: Vec<_> = content.lines().rev().take(limit).collect();
                Ok(lines.join("\n"))
            }
            "nm_relay_token" => {
                let digest = sha2::Sha256::digest(format!("nm-relay/v1:{}", arg("secret")).as_bytes());
                let mut hex = String::new();
                for byte in digest { hex.push_str(&format!("{byte:02x}")); }
                Ok(format!("relay_token={hex}"))
            }
            "nm_clipboard_encode" => {
                let item = crate::clipboard::ClipboardItem::Text(arg("text"));
                let record = crate::clipboard::encode(&item)?;
                let mut hex = String::with_capacity(record.len() * 2);
                for byte in record { hex.push_str(&format!("{byte:02x}")); }
                Ok(hex)
            }
            "nm_clipboard_decode" => {
                let raw = arg("hex");
                ensure!(raw.len() % 2 == 0 && raw.len() <= 2 * (crate::clipboard::MAX_IMAGE + 64), "invalid hex length");
                ensure!(raw.bytes().all(|b| b.is_ascii_hexdigit()), "invalid hex");
                let bytes: Vec<u8> = (0..raw.len()).step_by(2)
                    .map(|i| u8::from_str_radix(&raw[i..i + 2], 16).map_err(Into::into))
                    .collect::<Result<_>>()?;
                match crate::clipboard::decode(&bytes)? {
                    crate::clipboard::ClipboardItem::Text(text) => Ok(text),
                    crate::clipboard::ClipboardItem::Image(data) => Ok(format!("PNG image ({} bytes)", data.len())),
                    crate::clipboard::ClipboardItem::Files(files) => Ok(files.join("\n")),
                }
            }
            "nm_file_validate" => {
                let name = arg("name");
                crate::file_transfer::validate_name(&name)?;
                Ok("valid".into())
            }
            "nm_quality_presets" => {
                let presets = [crate::adaptation::QualityPreset::Auto, crate::adaptation::QualityPreset::Original,
                    crate::adaptation::QualityPreset::Ultra, crate::adaptation::QualityPreset::High,
                    crate::adaptation::QualityPreset::Balanced, crate::adaptation::QualityPreset::Smooth,
                    crate::adaptation::QualityPreset::Eco];
                Ok(presets.iter().map(|p| p.label()).collect::<Vec<_>>().join(", "))
            }
            _ => bail!("unknown tool: {name}"),
        }
    }

    /// Serve newline-delimited JSON-RPC 2.0 on stdin/stdout.
    pub fn serve_stdio(&self) -> Result<()> {
        let stdin = io::stdin();
        let stdout = io::stdout();
        let mut out = stdout.lock();
        for line in stdin.lock().lines() {
            let line = line?;
            if line.trim().is_empty() { continue; }
            match Json::parse(&line) {
                Ok(request) => {
                    if let Some(response) = self.handle(&request) {
                        writeln!(out, "{}", response.serialize())?;
                        out.flush()?;
                    }
                }
                Err(err) => {
                    let response = Json::Object(vec![
                        ("jsonrpc".into(), Json::Str("2.0".into())),
                        ("id".into(), Json::Null),
                        ("error".into(), Json::Object(vec![
                            ("code".into(), Json::Number(-32700.0)),
                            ("message".into(), Json::Str(format!("parse error: {err}"))),
                        ])),
                    ]);
                    writeln!(out, "{}", response.serialize())?;
                    out.flush()?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_parser_handles_nested_unicode_and_escapes() -> Result<()> {
        let value = Json::parse(r#"{"method":"tools/call","params":{"name":"nm_clipboard_encode","arguments":{"text":"中文\n\"引号\""}},"id":7}"#)?;
        assert_eq!(value.get("id").and_then(Json::as_u64), Some(7));
        assert_eq!(value.get("params").and_then(|p| p.get("arguments")).and_then(|a| a.get("text")).and_then(Json::as_str), Some("中文\n\"引号\""));
        Ok(())
    }

    #[test]
    fn deep_json_is_rejected() {
        let deep = "[".repeat(64) + &"]".repeat(64);
        assert!(Json::parse(&deep).is_err());
        assert!(Json::parse("[1, {\"a\": [2]}]").is_ok());
        assert!(Json::parse("1e999999").is_err());
    }

    #[test]
    fn gateway_initialize_and_tools_list() {
        let gw = Gateway { audit_dir: std::env::temp_dir(), paused: false, observe_only: true };
        let init = Json::parse(r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#).unwrap();
        let reply = gw.handle(&init).unwrap();
        assert_eq!(reply.get("result").and_then(|r| r.get("protocolVersion")).and_then(Json::as_str), Some("2024-11-05"));
        let list = Json::parse(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#).unwrap();
        let tools = gw.handle(&list).unwrap();
        assert!(tools.get("result").and_then(|r| r.get("tools")).and_then(|t| match t { Json::Array(a) => Some(a.len()), _ => None }).unwrap_or(0) >= 12);
    }

    #[test]
    fn observe_mode_blocks_state_changes() {
        let gw = Gateway { audit_dir: std::env::temp_dir(), paused: false, observe_only: true };
        let req = Json::parse(r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"nm_wol","arguments":{"mac":"AA:BB:CC:DD:EE:FF"}}}"#).unwrap();
        let text = gw.handle(&req).unwrap().get("result").and_then(|r| r.get("content"))
            .and_then(|c| match c { Json::Array(a) => a.first(), _ => None })
            .and_then(|item| item.get("text")).map(Json::string).unwrap_or_default();
        assert!(text.contains("observe-only"));
    }
}
