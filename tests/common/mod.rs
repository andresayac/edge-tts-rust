#![allow(dead_code)]

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use edge_tts::{EdgeTTS, EdgeTTSBuilder};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};
use tokio_tungstenite::tungstenite::{
    Message,
    handshake::server::{ErrorResponse, Request, Response},
    http::{HeaderValue, StatusCode, header::DATE},
    protocol::{CloseFrame, frame::coding::CloseCode},
};

/// A message the service sent in the recorded session.
#[derive(Clone, Debug, Deserialize)]
pub struct Frame {
    pub text: Option<String>,
    #[serde(default)]
    pub binary: String,
}

#[derive(Deserialize)]
pub struct Recording {
    pub text: String,
    pub frames: Vec<Frame>,
}

pub fn recording() -> Recording {
    serde_json::from_str(include_str!("../data/session.json")).unwrap()
}

/// The payload of every binary frame, in order.
pub fn recorded_audio(frames: &[Frame]) -> Vec<u8> {
    let mut audio = Vec::new();
    for frame in frames.iter().filter(|f| f.text.is_none()) {
        let data = STANDARD.decode(&frame.binary).unwrap();
        let n = usize::from(u16::from_be_bytes([data[0], data[1]]));
        audio.extend_from_slice(&data[2 + n..]);
    }
    audio
}

pub type Query = HashMap<String, String>;

pub const RECORDED_WORDS: [&str; 7] = ["Hello", "world", "Is", "this", "a", "test", "Yes"];

#[derive(Default)]
pub struct Fake {
    /// Status to answer the handshake with instead of upgrading.
    pub handshake_status: Option<u16>,
    /// How far the Date header of every response is ahead of the clock.
    pub ahead: Duration,
    /// Refuses the handshake unless this returns true for the query.
    pub accept: Option<fn(&Query) -> bool>,
    /// Frames to replay after the SSML message; the recorded ones by default.
    pub frames: Option<Vec<Frame>>,
    /// Does not answer the SSML message at all.
    pub silent: bool,
    /// Closes the connection with this code and reason after the SSML message.
    pub close: Option<(u16, &'static str)>,
    /// Closes the connection normally after replaying the frames.
    pub end_with_close: bool,
    /// Drops the TCP connection after the SSML message, without a close frame.
    pub drop: bool,
    pub voice_status: Option<u16>,
    pub voice_body: String,
}

#[derive(Clone, Debug, Default)]
pub struct Captured {
    pub query: HashMap<String, String>,
    pub headers: HashMap<String, String>,
    pub messages: Vec<String>,
}

#[derive(Default)]
struct Log {
    connections: Vec<Captured>,
    voice_requests: Vec<Captured>,
}

pub struct Service {
    pub ws_url: String,
    pub voices_url: String,
    pub frames: Vec<Frame>,
    log: Arc<Mutex<Log>>,
}

impl Service {
    pub fn builder(&self) -> EdgeTTSBuilder {
        EdgeTTS::builder()
            .wss_url(&self.ws_url)
            .voices_url(&self.voices_url)
    }

    pub fn client(&self) -> EdgeTTS {
        self.builder().build()
    }

    pub fn connection(&self, i: usize) -> Captured {
        self.log.lock().unwrap().connections[i].clone()
    }

    pub fn connections(&self) -> usize {
        self.log.lock().unwrap().connections.len()
    }

    pub fn voice_requests(&self) -> Vec<Captured> {
        self.log.lock().unwrap().voice_requests.clone()
    }
}

/// Serves the recorded session unless `fake` says otherwise.
pub async fn start(fake: Fake) -> Service {
    let frames = fake.frames.clone().unwrap_or_else(|| recording().frames);
    let fake = Arc::new(Fake {
        frames: Some(frames.clone()),
        ..fake
    });
    let log = Arc::new(Mutex::new(Log::default()));
    let ws = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let http = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let service = Service {
        ws_url: format!("ws://{}/ws", ws.local_addr().unwrap()),
        voices_url: format!("http://{}/voices", http.local_addr().unwrap()),
        frames,
        log: log.clone(),
    };
    let (f, l) = (fake.clone(), log.clone());
    tokio::spawn(async move {
        while let Ok((stream, _)) = ws.accept().await {
            tokio::spawn(serve_ws(stream, f.clone(), l.clone()));
        }
    });
    tokio::spawn(async move {
        while let Ok((stream, _)) = http.accept().await {
            tokio::spawn(serve_http(stream, fake.clone(), log.clone()));
        }
    });
    service
}

fn parse_query(query: &str) -> HashMap<String, String> {
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
}

fn date(fake: &Fake) -> String {
    httpdate::fmt_http_date(SystemTime::now() + fake.ahead)
}

async fn serve_ws(stream: TcpStream, fake: Arc<Fake>, log: Arc<Mutex<Log>>) {
    let mut request = Captured::default();
    let date = date(&fake);
    let callback = |req: &Request, mut response: Response| {
        request.query = parse_query(req.uri().query().unwrap_or_default());
        request.headers = req
            .headers()
            .iter()
            .map(|(k, v)| {
                (
                    k.as_str().to_owned(),
                    v.to_str().unwrap_or_default().to_owned(),
                )
            })
            .collect();
        let refused = fake.accept.is_some_and(|accept| !accept(&request.query));
        let status = fake.handshake_status.or(refused.then_some(403));
        let date = HeaderValue::from_str(&date).unwrap();
        if let Some(status) = status {
            let mut error = ErrorResponse::new(None);
            *error.status_mut() = StatusCode::from_u16(status).unwrap();
            error.headers_mut().insert(DATE, date);
            return Err(error);
        }
        response.headers_mut().insert(DATE, date);
        Ok(response)
    };
    let Ok(mut ws) = tokio_tungstenite::accept_hdr_async(stream, callback).await else {
        return;
    };
    let index = {
        let mut log = log.lock().unwrap();
        log.connections.push(request);
        log.connections.len() - 1
    };
    while let Some(Ok(message)) = ws.next().await {
        let Message::Text(text) = message else {
            continue;
        };
        log.lock().unwrap().connections[index]
            .messages
            .push(text.to_string());
        if !text.contains("Path:ssml") || fake.silent {
            continue;
        }
        if fake.drop {
            return;
        }
        if let Some((code, reason)) = fake.close {
            let frame = CloseFrame {
                code: CloseCode::from(code),
                reason: reason.into(),
            };
            let _ = ws.send(Message::Close(Some(frame))).await;
            continue;
        }
        for frame in fake.frames.iter().flatten() {
            let message = match &frame.text {
                Some(text) => Message::text(text.clone()),
                None => Message::binary(STANDARD.decode(&frame.binary).unwrap()),
            };
            let _ = ws.send(message).await;
        }
        if fake.end_with_close {
            let frame = CloseFrame {
                code: CloseCode::Normal,
                reason: "".into(),
            };
            let _ = ws.send(Message::Close(Some(frame))).await;
        }
    }
}

async fn serve_http(mut stream: TcpStream, fake: Arc<Fake>, log: Arc<Mutex<Log>>) {
    let mut head = Vec::new();
    let mut chunk = [0u8; 1024];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        match stream.read(&mut chunk).await {
            Ok(0) | Err(_) => return,
            Ok(n) => head.extend_from_slice(&chunk[..n]),
        }
    }
    let head = String::from_utf8_lossy(&head);
    let mut lines = head.split("\r\n");
    let target = lines
        .next()
        .unwrap_or_default()
        .split(' ')
        .nth(1)
        .unwrap_or_default();
    let query = target.split_once('?').map_or("", |(_, q)| q);
    let headers = lines
        .take_while(|line| !line.is_empty())
        .filter_map(|line| line.split_once(':'))
        .map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_owned()))
        .collect();
    log.lock().unwrap().voice_requests.push(Captured {
        query: parse_query(query),
        headers,
        messages: Vec::new(),
    });
    let status = fake.voice_status.unwrap_or(200);
    let response = format!(
        "HTTP/1.1 {status} Status\r\nDate: {}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{}",
        date(&fake),
        fake.voice_body.len(),
        fake.voice_body
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
}

/// An empty directory for the files of one test.
pub fn temp_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn texts(boundaries: &[edge_tts::Boundary]) -> Vec<&str> {
    boundaries.iter().map(|b| b.text.as_str()).collect()
}
