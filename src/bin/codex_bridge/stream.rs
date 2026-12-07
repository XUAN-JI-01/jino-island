use super::*;
use std::{
    io::Write,
    sync::mpsc::{self, Receiver, TryRecvError},
};
use tungstenite::Message;

enum Input {
    Line(String),
    Eof,
    Failed,
}

fn desktop_input() -> Result<Receiver<Input>> {
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("capsule-desktop-input".into())
        .spawn(move || {
            let mut input = io::stdin().lock();
            let mut line = String::new();
            loop {
                let item = match read_line(&mut input, &mut line) {
                    Ok(0) => Input::Eof,
                    Err(_) => Input::Failed,
                    Ok(_) if line.is_empty() => continue,
                    Ok(_) => Input::Line(std::mem::take(&mut line)),
                };
                let done = !matches!(item, Input::Line(_));
                if tx.send(item).is_err() || done {
                    break;
                }
            }
        })
        .map_err(|_| "无法启动 Codex 桌面消息转发")?;
    Ok(rx)
}

pub(super) fn forward(server: &mut WebSocket<TcpStream>) -> Result<()> {
    let rx = desktop_input()?;
    relay(server, &rx, &mut io::stdout().lock())
}

fn relay(
    server: &mut WebSocket<TcpStream>,
    rx: &Receiver<Input>,
    sink: &mut impl Write,
) -> Result<()> {
    let mut active = std::time::Instant::now();
    let mut previous_wait = None;
    loop {
        // A pending batch can leave immediately. Cap it to give unsolicited server events a fair turn.
        for _ in 0..16 {
            match rx.try_recv() {
                Ok(Input::Line(body)) => {
                    server
                        .send(Message::text(body))
                        .map_err(|_| "无法发送 Codex 桌面消息")?;
                    active = std::time::Instant::now();
                }
                Ok(Input::Failed) => return Err("无法读取 Codex 桌面消息"),
                Err(TryRecvError::Empty) => break,
                Ok(Input::Eof) | Err(TryRecvError::Disconnected) => {
                    let _ = server.close(None);
                    return Ok(());
                }
            }
        }
        let wait = Duration::from_millis(if active.elapsed() < Duration::from_millis(450) {
            12
        } else {
            90
        });
        if previous_wait != Some(wait) {
            server
                .get_mut()
                .set_read_timeout(Some(wait))
                .map_err(|_| "无法设置共享 Codex 读取超时")?;
            previous_wait = Some(wait);
        }
        match server.read() {
            Ok(Message::Text(body)) => {
                if body.as_bytes().iter().any(|b| matches!(b, b'\r' | b'\n')) {
                    return Err("共享 Codex 服务返回了多行消息");
                }
                sink.write_all(body.as_bytes())
                    .and_then(|()| sink.write_all(b"\n"))
                    .and_then(|()| sink.flush())
                    .map_err(|_| "无法向 Codex 桌面发送消息")?;
                active = std::time::Instant::now();
            }
            Ok(Message::Ping(_)) => server.flush().map_err(|_| "无法维持共享 Codex 连接")?,
            Ok(Message::Pong(_)) => {}
            Ok(Message::Close(_)) => {
                let _ = server.flush();
                return Ok(());
            }
            Err(Error::ConnectionClosed | Error::AlreadyClosed) => return Ok(()),
            Err(Error::Io(err))
                if matches!(
                    err.kind(),
                    io::ErrorKind::TimedOut
                        | io::ErrorKind::WouldBlock
                        | io::ErrorKind::Interrupted
                ) => {}
            Ok(_) => return Err("共享 Codex 服务返回了不支持的消息类型"),
            Err(_) => return Err("共享 Codex 连接已中断"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{net::TcpListener, thread};
    use tungstenite::{accept, client};

    fn fixture(response: Message) -> (Result<()>, Vec<u8>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let peer = thread::spawn(move || {
            let (socket, _) = listener.accept().unwrap();
            socket.set_read_timeout(Some(STARTUP)).unwrap();
            let mut peer = accept(socket).unwrap();
            assert_eq!(peer.read().unwrap(), Message::text("{\"id\":7}"));
            peer.send(response).unwrap();
            let _ = peer.close(None);
        });
        let tcp = TcpStream::connect_timeout(&address, STARTUP).unwrap();
        let (mut channel, _) = client(format!("ws://{address}"), tcp).unwrap();
        let (sender, receiver) = mpsc::channel();
        sender.send(Input::Line("{\"id\":7}".into())).unwrap();
        let mut output = vec![];
        let status = relay(&mut channel, &receiver, &mut output);
        peer.join().unwrap();
        (status, output)
    }

    #[test]
    fn local_exchange_delivers_one_complete_frame_per_line() {
        let (result, bytes) = fixture(Message::text("{\"result\":\"完成\"}"));
        assert!(result.is_ok());
        assert_eq!(bytes, "{\"result\":\"完成\"}\n".as_bytes());
    }
    #[test]
    fn a_multiline_server_frame_never_splits_desktop_messages() {
        let (result, bytes) = fixture(Message::text("one\ntwo"));
        assert!(result.is_err());
        assert!(bytes.is_empty());
    }
}
