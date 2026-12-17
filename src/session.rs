use std::{
    collections::VecDeque,
    io::ErrorKind,
    sync::{Arc, OnceLock},
    time::Duration,
};

use futures_util::{SinkExt, StreamExt};
use rustls::ClientConfig;
use rustls_platform_verifier::BuilderVerifierExt;
use tokio::{net::TcpStream, time::timeout};
use tokio_tungstenite::{
    Connector, MaybeTlsStream, WebSocketStream, connect_async_tls_with_config,
    tungstenite::{
        self, Message,
        client::IntoClientRequest,
        error::ProtocolError,
        http::{HeaderMap, HeaderName, HeaderValue, header::DATE},
        protocol::frame::coding::CloseCode,
    },
};

use crate::{
    Boundary, DEFAULT_VOICE, EdgeTTS, Error, Result, SynthesisOptions, TRUSTED_CLIENT_TOKEN,
    constants::{Headers, wss_headers},
    protocol::{
        adjust_clock, build_ssml, format_pitch, format_rate, format_volume, now,
        parse_binary_frame, parse_boundaries, parse_text_frame, random_hex, sec_ms_gec,
        speech_config_message, ssml_message,
    },
};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub(crate) enum Event {
    Audio(Vec<u8>),
    Boundary(Boundary),
    End,
}

/// One synthesis on its own WebSocket connection.
pub(crate) struct Session {
    socket: Socket,
    idle: Duration,
    received: bool,
    pending: VecDeque<Boundary>,
}

impl Session {
    /// Validates the request, connects and sends it. Nothing is sent when
    /// the text or the options are not valid.
    pub(crate) async fn open(
        tts: &EdgeTTS,
        text: &str,
        voice: &str,
        options: &SynthesisOptions,
    ) -> Result<Session> {
        if text.trim().is_empty() {
            return Err(Error::EmptyText);
        }
        let pitch = format_pitch(&options.pitch)?;
        let rate = format_rate(&options.rate)?;
        let volume = format_volume(&options.volume)?;
        let voice = if voice.is_empty() {
            DEFAULT_VOICE
        } else {
            voice
        };

        let mut socket = connect(tts).await?;
        let messages = [
            speech_config_message(options.format()),
            ssml_message(
                &random_hex(),
                &build_ssml(text, voice, &pitch, &rate, &volume),
            ),
        ];
        for message in messages {
            match timeout(tts.timeout, socket.send(Message::text(message))).await {
                Err(_) => return Err(Error::Timeout(tts.timeout)),
                Ok(Err(err)) => return Err(socket_error(err)),
                Ok(Ok(())) => {}
            }
        }
        Ok(Session {
            socket,
            idle: tts.timeout,
            received: false,
            pending: VecDeque::new(),
        })
    }

    /// Waits for the next piece of audio or boundary, or the end of the synthesis.
    pub(crate) async fn next(&mut self) -> Result<Event> {
        loop {
            if let Some(boundary) = self.pending.pop_front() {
                return Ok(Event::Boundary(boundary));
            }
            let message = match timeout(self.idle, self.socket.next()).await {
                Err(_) => return Err(Error::Timeout(self.idle)),
                Ok(None) => return Err(Error::Closed),
                Ok(Some(Err(err))) => return Err(socket_error(err)),
                Ok(Some(Ok(message))) => message,
            };
            match message {
                Message::Text(data) => match parse_text_frame(data.as_str()) {
                    ("audio.metadata", body) => self.pending.extend(parse_boundaries(body)),
                    ("turn.end", _) => return self.finish(),
                    _ => {}
                },
                Message::Binary(data) => {
                    let (path, body) = parse_binary_frame(&data)?;
                    if path == "audio" && !body.is_empty() {
                        self.received = true;
                        return Ok(Event::Audio(body.to_vec()));
                    }
                }
                Message::Close(Some(frame)) if frame.code == CloseCode::Normal => {
                    return self.finish();
                }
                Message::Close(Some(frame)) => {
                    return Err(Error::Refused {
                        code: frame.code.into(),
                        reason: frame.reason.to_string(),
                    });
                }
                Message::Close(None) => {
                    return Err(Error::Refused {
                        code: 1005,
                        reason: String::new(),
                    });
                }
                _ => {}
            }
        }
    }

    fn finish(&self) -> Result<Event> {
        if self.received {
            Ok(Event::End)
        } else {
            Err(Error::EmptyAudio)
        }
    }
}

fn socket_error(err: tungstenite::Error) -> Error {
    use tungstenite::Error as E;
    match err {
        E::ConnectionClosed
        | E::AlreadyClosed
        | E::Protocol(ProtocolError::ResetWithoutClosingHandshake) => Error::Closed,
        E::Io(io)
            if matches!(
                io.kind(),
                ErrorKind::ConnectionReset
                    | ErrorKind::ConnectionAborted
                    | ErrorKind::UnexpectedEof
                    | ErrorKind::BrokenPipe
            ) =>
        {
            Error::Closed
        }
        err => Error::Network(Box::new(err)),
    }
}

fn tls_connector() -> Result<Connector> {
    static CONFIG: OnceLock<Result<Arc<ClientConfig>, String>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
            ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .and_then(|builder| builder.with_platform_verifier())
                .map(|builder| Arc::new(builder.with_no_client_auth()))
                .map_err(|err| err.to_string())
        })
        .clone()
        .map(Connector::Rustls)
        .map_err(|err| Error::Network(err.into()))
}

/// Adds the default headers and then those of the client, which replace a
/// default of the same name.
pub(crate) fn apply_headers(
    map: &mut HeaderMap,
    defaults: Headers,
    extra: &[(String, String)],
) -> Result<()> {
    let defaults = defaults
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value));
    for (name, value) in defaults.chain(extra.iter().cloned()) {
        let invalid = || Error::InvalidOption(format!("invalid header {name:?}"));
        let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| invalid())?;
        let value = HeaderValue::from_str(&value).map_err(|_| invalid())?;
        map.insert(name, value);
    }
    Ok(())
}

async fn connect(tts: &EdgeTTS) -> Result<Socket> {
    let connector = tls_connector()?;
    let mut retried = false;
    loop {
        let url = format!(
            "{}?Ocp-Apim-Subscription-Key={TRUSTED_CLIENT_TOKEN}&Sec-MS-GEC={}&Sec-MS-GEC-Version={}&ConnectionId={}",
            tts.wss_url,
            sec_ms_gec(now()),
            tts.sec_ms_gec_version,
            random_hex(),
        );
        let mut request = url.into_client_request().map_err(|err| {
            Error::InvalidOption(format!("invalid WebSocket URL {:?}: {err}", tts.wss_url))
        })?;
        apply_headers(request.headers_mut(), wss_headers(), &tts.headers)?;

        let connecting =
            connect_async_tls_with_config(request, None, false, Some(connector.clone()));
        match timeout(tts.timeout, connecting).await {
            Err(_) => return Err(Error::Timeout(tts.timeout)),
            Ok(Ok((socket, _))) => return Ok(socket),
            Ok(Err(tungstenite::Error::Http(response))) => {
                let status = response.status().as_u16();
                let date = response.headers().get(DATE).and_then(|d| d.to_str().ok());
                // NOTE: a refused signature usually means the local clock is off.
                if status == 403 && !retried && adjust_clock(date) {
                    retried = true;
                    continue;
                }
                return Err(Error::Handshake { status });
            }
            Ok(Err(err)) => return Err(Error::Network(Box::new(err))),
        }
    }
}
