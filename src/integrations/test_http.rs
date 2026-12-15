use std::{collections::HashMap, sync::Arc};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

pub struct Request {
    pub method: String,
    pub target: String,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}
pub struct Response {
    pub status: u16,
    pub headers: Vec<(&'static str, &'static str)>,
    pub bytes: Vec<u8>,
}
impl Response {
    pub fn new(status: u16, mime: &'static str, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            headers: vec![("Content-Type", mime)],
            bytes: body.into(),
        }
    }
    pub fn json(status: u16, value: serde_json::Value) -> Self {
        Self::new(status, "application/json", value.to_string())
    }
}
pub struct Server {
    pub url: String,
    handle: tokio::task::JoinHandle<()>,
}
impl Drop for Server {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

pub async fn serve(handler: impl Fn(Request) -> Response + Send + Sync + 'static) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let handler = Arc::new(handler);
    let handle = tokio::spawn(async move {
        loop {
            let (socket, _) = listener.accept().await.unwrap();
            let handler = handler.clone();
            tokio::spawn(async move {
                let mut socket = BufReader::new(socket);
                let mut line = String::new();
                if socket.read_line(&mut line).await.unwrap_or(0) == 0 {
                    return;
                }
                let mut request = line.split_whitespace();
                let method = request.next().unwrap().to_owned();
                let target = request.next().unwrap().to_owned();
                let mut headers = HashMap::new();
                loop {
                    line.clear();
                    if socket.read_line(&mut line).await.unwrap_or(0) == 0 || line.trim().is_empty()
                    {
                        break;
                    }
                    let (name, val) = line.split_once(':').unwrap();
                    headers.insert(name.to_ascii_lowercase(), val.trim().to_owned());
                }
                let mut body = vec![
                    0;
                    headers
                        .get("content-length")
                        .and_then(|len| len.parse().ok())
                        .unwrap_or(0)
                ];
                socket.read_exact(&mut body).await.unwrap();
                let response = handler(Request {
                    method,
                    target,
                    headers,
                    body,
                });
                let mut prefix = format!(
                    "HTTP/1.1 {} Fixture\r\nContent-Length: {}\r\nConnection: close\r\n",
                    response.status,
                    response.bytes.len()
                );
                for (name, value) in response.headers {
                    prefix.push_str(&format!("{name}: {value}\r\n"));
                }
                prefix.push_str("\r\n");
                if socket.write_all(prefix.as_bytes()).await.is_ok() {
                    let _ = socket.write_all(&response.bytes).await;
                }
            });
        }
    });
    Server { url, handle }
}
