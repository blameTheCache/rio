//! Custom: the `rio cli` ⇄ Rio wire format. One JSON request line and one
//! JSON response line per pipe connection.

use serde::{Deserialize, Serialize};

/// Longest request or response line accepted, in bytes.
pub const MAX_LINE: usize = 65_536;
/// Most arguments a split command may carry.
pub const MAX_ARGS: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum Request {
    Ping,
    Split(SplitRequest),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SplitRequest {
    pub exe: String,
    #[serde(default)]
    pub args: Vec<String>,
    pub cwd: String,
    #[serde(default)]
    pub target_pane: Option<usize>,
    #[serde(default)]
    pub down: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Response {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Response {
    pub fn ok() -> Self {
        Self {
            ok: true,
            pane: None,
            error: None,
        }
    }

    pub fn pane(id: usize) -> Self {
        Self {
            ok: true,
            pane: Some(id),
            error: None,
        }
    }

    pub fn err(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            pane: None,
            error: Some(message.into()),
        }
    }
}

/// Parses and validates one request line.
pub fn parse_request(line: &str) -> Result<Request, String> {
    if line.len() > MAX_LINE {
        return Err(format!("request longer than {MAX_LINE} bytes"));
    }
    let request: Request = serde_json::from_str(line.trim_end_matches(['\r', '\n']))
        .map_err(|err| format!("invalid request: {err}"))?;
    if let Request::Split(split) = &request {
        if split.exe.trim().is_empty() {
            return Err("split needs an executable".into());
        }
        if split.exe.contains('"') {
            return Err("executable path may not contain '\"'".into());
        }
        if split.args.len() > MAX_ARGS {
            return Err(format!("more than {MAX_ARGS} arguments"));
        }
        if std::iter::once(&split.exe)
            .chain(&split.args)
            .any(|s| s.contains('\0'))
        {
            return Err("arguments may not contain NUL".into());
        }
        if !std::path::Path::new(&split.cwd).is_dir() {
            return Err(format!("cwd is not a directory: {}", split.cwd));
        }
    }
    Ok(request)
}

/// One JSON line (with trailing newline) for the wire.
pub fn encode<T: Serialize>(value: &T) -> String {
    // Serializing these plain structs cannot fail.
    let mut line = serde_json::to_string(value).unwrap_or_default();
    line.push('\n');
    line
}

/// Name of the pipe served by the Rio process `pid`.
pub fn pipe_name(pid: u32) -> String {
    format!(r"\\.\pipe\rio-ipc-{pid}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_dir() -> String {
        std::env::temp_dir().to_string_lossy().into_owned()
    }

    #[test]
    fn parses_split() {
        let line = serde_json::json!({
            "op": "split",
            "exe": "powershell",
            "args": ["-File", r"C:\a b\x.ps1"],
            "cwd": tmp_dir(),
        })
        .to_string();
        match parse_request(&line).unwrap() {
            Request::Split(split) => {
                assert_eq!(split.exe, "powershell");
                assert_eq!(split.args.len(), 2);
                assert_eq!(split.target_pane, None);
                assert!(!split.down);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn parses_ping() {
        assert_eq!(parse_request(r#"{"op":"ping"}"#), Ok(Request::Ping));
    }

    #[test]
    fn rejects_empty_exe() {
        let line = serde_json::json!({"op":"split","exe":" ","cwd":tmp_dir()}).to_string();
        assert!(parse_request(&line).is_err());
    }

    #[test]
    fn rejects_quote_in_exe() {
        let line =
            serde_json::json!({"op":"split","exe":"a\"b","cwd":tmp_dir()}).to_string();
        assert!(parse_request(&line).is_err());
    }

    #[test]
    fn rejects_too_many_args() {
        let args: Vec<String> = (0..=MAX_ARGS).map(|i| i.to_string()).collect();
        let line =
            serde_json::json!({"op":"split","exe":"x","args":args,"cwd":tmp_dir()})
                .to_string();
        assert!(parse_request(&line).is_err());
    }

    #[test]
    fn rejects_oversize_line() {
        assert!(parse_request(&"x".repeat(MAX_LINE + 1)).is_err());
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse_request("{not json").is_err());
    }

    #[test]
    fn rejects_missing_cwd() {
        let line = serde_json::json!({
            "op":"split","exe":"x","cwd": r"C:\definitely\not\here\rio-ipc-test"
        })
        .to_string();
        assert!(parse_request(&line).is_err());
    }

    #[test]
    fn response_shapes() {
        let ok: serde_json::Value = serde_json::from_str(&encode(&Response::pane(12))).unwrap();
        assert_eq!(ok, serde_json::json!({"ok": true, "pane": 12}));
        let err: serde_json::Value = serde_json::from_str(&encode(&Response::err("x"))).unwrap();
        assert_eq!(err, serde_json::json!({"ok": false, "error": "x"}));
        assert!(encode(&Response::ok()).ends_with('\n'));
    }

    #[test]
    fn request_round_trips() {
        let req = Request::Split(SplitRequest {
            exe: "powershell".into(),
            args: vec![r"C:\Users\x\hcom pilot\a.ps1".into()],
            cwd: tmp_dir(),
            target_pane: Some(3),
            down: true,
        });
        assert_eq!(parse_request(encode(&req).trim_end()), Ok(req));
    }

    #[test]
    fn pipe_name_format() {
        assert_eq!(pipe_name(42), r"\\.\pipe\rio-ipc-42");
    }
}
