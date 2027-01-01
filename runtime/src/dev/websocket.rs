//! Chrome DevTools discovery and WebSocket transport. The broker accepts
//! bounded loopback connections. Reject browser origins and foreign Hosts.
use super::{Stream, inspect::DevTools};
use std::{
    io::{self, Read, Write},
    sync::Arc,
    time::Duration,
};
use tungstenite::{Error, Message};
struct Handshake {
    prefix: io::Cursor<Vec<u8>>,
    connection: Stream,
}
impl Read for Handshake {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        if self.prefix.position() < self.prefix.get_ref().len() as u64 {
            self.prefix.read(b)
        } else {
            self.connection.read(b)
        }
    }
}
impl Write for Handshake {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.connection.write(b)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.connection.flush()
    }
}
pub(super) fn serve(
    mut stream: Stream,
    address: &str,
    path: &str,
    target: &Arc<DevTools>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut header = vec![];
    while !header.windows(4).any(|v| v == b"\r\n\r\n") {
        let mut block = [0; 1024];
        let n = stream.read(&mut block)?;
        if n == 0 || header.len() + n > 16384 {
            return Ok(());
        }
        header.extend_from_slice(&block[..n]);
    }
    let text = std::str::from_utf8(&header)?;
    let mut lines = text.lines();
    let Some(request) = lines
        .next()
        .and_then(|s| s.strip_prefix("GET "))
        .and_then(|s| s.strip_suffix(" HTTP/1.1"))
    else {
        return Ok(());
    };
    let mut host = false;
    for line in lines.take_while(|s| !s.is_empty()) {
        let Some((name, value)) = line.split_once(':') else {
            return Ok(());
        };
        if name.trim().eq_ignore_ascii_case("origin") && value.trim() != "devtools://devtools" {
            return Ok(());
        }
        if name.trim().eq_ignore_ascii_case("host") {
            if host || !(value.trim() == address || value.trim() == address.replace("127.0.0.1", "localhost")) {
                return Ok(());
            }
            host = true;
        }
    }
    if !host {
        return Ok(());
    }
    let mut targets = vec![(
        path.to_owned(),
        "Zeus cartridge".to_owned(),
        "game.js".to_owned(),
        target.clone(),
    )];
    targets.extend(
        target
            .targets()
            .into_iter()
            .map(|(i, title, url, t)| (format!("{path}/{i}"), title, url, t)),
    );
    let selected = targets.iter().find(|(p, _, _, _)| p == request);
    if selected.is_none() {
        let json = match request.trim_end_matches('/') {
            "/json/version" => serde_json::json!({"Browser":"Zeus","Protocol-Version":"1.3"}),
            "/json" | "/json/list" => serde_json::Value::Array(
                targets
                    .iter()
                    .filter(|(_, _, _, t)| !t.ended())
                    .map(|(path, title, url, _)| {
                        serde_json::json!({"id":&path[1..],"type":"node","title":title,"url":url,
                    "webSocketDebuggerUrl":format!("ws://{address}{path}"),
                    "devtoolsFrontendUrl":format!("devtools://devtools/bundled/js_app.html?ws={address}{path}")})
                    })
                    .collect(),
            ),
            _ => return Ok(()),
        }
        .to_string();
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
            json.len(),
            json
        )?;
        return Ok(());
    }
    let target = selected.unwrap().3.clone();
    drop(targets);
    let mut socket = tungstenite::accept_with_config(
        Handshake {
            prefix: io::Cursor::new(header),
            connection: stream,
        },
        Some(
            tungstenite::protocol::WebSocketConfig::default()
                .max_message_size(Some(4 << 20))
                .max_frame_size(Some(4 << 20)),
        ),
    )
    .map_err(|_| io::Error::other("WebSocket handshake failed"))?;
    socket.get_mut().connection.set_nonblocking(true)?;
    if !target.connect() {
        return Ok(());
    }
    struct Connected<'a>(&'a DevTools);
    impl Drop for Connected<'_> {
        fn drop(&mut self) {
            self.0.disconnect();
        }
    }
    let _connected = Connected(&target);
    while !target.ended() {
        while let Some(msg) = target.take() {
            socket.get_mut().connection.set_nonblocking(false)?;
            socket.send(Message::Text(msg.into()))?;
            socket.get_mut().connection.set_nonblocking(true)?;
        }
        match socket.read() {
            Ok(Message::Text(s)) => {
                if !target.send(s.to_string()) {
                    break;
                }
            }
            Ok(Message::Close(_)) | Err(Error::ConnectionClosed) => break,
            Ok(_) => {}
            Err(Error::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(2)),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}
