//! A tiny blocking HTTP/1.1 mock server (std only) standing in for the Brevo
//! API, so integration tests exercise the real binary and the real HTTP
//! client without network access or an async runtime.

#![allow(dead_code)]

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub query: Vec<(String, String)>,
    pub headers: HashMap<String, String>,
}

impl Request {
    pub fn q(&self, k: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(key, _)| key == k)
            .map(|(_, v)| v.as_str())
    }
}

pub struct Response {
    pub status: u16,
    pub body: String,
    pub headers: Vec<(String, String)>,
}

pub fn json(status: u16, body: serde_json::Value) -> Response {
    Response {
        status,
        body: body.to_string(),
        headers: vec![],
    }
}

type Handler = dyn Fn(&Request) -> Response + Send + Sync;

pub struct Mock {
    pub base: String,
    pub requests: Arc<Mutex<Vec<Request>>>,
}

fn decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                let h = u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap_or(b'?');
                out.push(h);
                i += 2;
            }
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn start(handler: impl Fn(&Request) -> Response + Send + Sync + 'static) -> Mock {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let reqs = requests.clone();
    let handler: Arc<Handler> = Arc::new(handler);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            if reader.read_line(&mut line).is_err() {
                continue;
            }
            let mut parts = line.split_whitespace();
            let method = parts.next().unwrap_or("").to_string();
            let target = parts.next().unwrap_or("").to_string();
            let mut headers = HashMap::new();
            loop {
                let mut h = String::new();
                if reader.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" {
                    break;
                }
                if let Some((k, v)) = h.split_once(':') {
                    headers.insert(k.trim().to_lowercase(), v.trim().to_string());
                }
            }
            let (path, qs) = target.split_once('?').unwrap_or((&target, ""));
            let query = qs
                .split('&')
                .filter(|p| !p.is_empty())
                .map(|p| {
                    let (k, v) = p.split_once('=').unwrap_or((p, ""));
                    (decode(k), decode(v))
                })
                .collect();
            let req = Request {
                method,
                path: path.to_string(),
                query,
                headers,
            };
            reqs.lock().unwrap().push(req.clone());
            let resp = handler(&req);
            let mut extra = String::new();
            for (k, v) in &resp.headers {
                extra.push_str(&format!("{k}: {v}\r\n"));
            }
            let msg = format!(
                "HTTP/1.1 {} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n{}",
                resp.status,
                resp.body.len(),
                resp.body
            );
            let _ = stream.write_all(msg.as_bytes());
        }
    });
    Mock {
        base: format!("http://{addr}/v3"),
        requests,
    }
}

pub const KEY: &str = "xkeysib-0000test0000secret0000";

pub fn abrevo(mock: &Mock, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_abrevo"))
        .args(args)
        .env("BREVO_API_KEY", KEY)
        .env("ABREVO_BASE_URL", &mock.base)
        .env("ABREVO_CONFIG", "/nonexistent/abrevo-config.toml")
        .output()
        .unwrap()
}

pub fn text(o: &Output) -> (String, String, i32) {
    (
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
        o.status.code().unwrap_or(-1),
    )
}
