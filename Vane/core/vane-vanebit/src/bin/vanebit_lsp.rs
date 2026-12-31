//! `vanebit-lsp` stdio Language Server Protocol binary for `VaneBit` (`.vbt`).

use std::io::{self, BufRead, Read, Write};

use serde_json::Value;
use vane_vanebit::VaneBitLspServer;

fn main() -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = io::BufReader::new(stdin.lock());
    let mut writer = stdout.lock();
    let mut server = VaneBitLspServer::default();

    loop {
        let mut content_len = 0usize;
        let mut line = String::new();
        loop {
            line.clear();
            let n = reader.read_line(&mut line)?;
            if n == 0 {
                return Ok(());
            }
            let trimmed = line.trim();
            if trimmed.is_empty() {
                break;
            }
            if let Some(rest) = trimmed.strip_prefix("Content-Length:")
                && let Ok(len) = rest.trim().parse::<usize>()
            {
                content_len = len;
            }
        }
        if content_len == 0 {
            continue;
        }
        let mut body = vec![0u8; content_len];
        reader.read_exact(&mut body)?;
        let Ok(msg) = serde_json::from_slice::<Value>(&body) else {
            continue;
        };
        let is_exit = msg.get("method").and_then(Value::as_str) == Some("exit");
        for out in server.handle_message(&msg) {
            let encoded = serde_json::to_vec(&out).unwrap_or_default();
            write!(writer, "Content-Length: {}\r\n\r\n", encoded.len())?;
            writer.write_all(&encoded)?;
            writer.flush()?;
        }
        if is_exit {
            return Ok(());
        }
    }
}
