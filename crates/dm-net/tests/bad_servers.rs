//! Servers that go silent, refuse or lie. Each of them once made a download wait for ever, fail
//! although another way was open, or end up with wrong bytes.

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use dm_core::error::NetError;
use dm_core::traits::{ByteChunkStream, HttpTransport as _, ProbeRequest, RangeRequest};
use dm_net::connector::dial_first_available;
use dm_net::{NetworkTimeouts, SecureHttpTransport, TlsRootPolicy, TransportConfig};
use dm_protocol::v1::{Http3Mode, ProtocolKind};
use http::{Method, Response, StatusCode};
use quinn::crypto::rustls::QuicServerConfig;
use rcgen::{CertifiedKey, generate_simple_self_signed};
use rustls::ServerConfig;
use rustls_pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

const SIZE: usize = 200_000;

struct Tls {
    cert: CertificateDer<'static>,
    key: PrivateKeyDer<'static>,
}

impl Tls {
    fn new() -> Self {
        let CertifiedKey { cert, signing_key } =
            generate_simple_self_signed(vec!["localhost".to_owned()]).expect("cert");
        Self {
            cert: cert.der().clone(),
            key: PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(signing_key.serialize_der())),
        }
    }

    fn server(&self, alpn: &[u8]) -> Arc<ServerConfig> {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let mut config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("versions")
            .with_no_client_auth()
            .with_single_cert(vec![self.cert.clone()], self.key.clone_key())
            .expect("server cert");
        config.alpn_protocols = vec![alpn.to_vec()];
        Arc::new(config)
    }

    /// Short limits, so that a test of silence takes a second.
    fn transport(&self) -> SecureHttpTransport {
        SecureHttpTransport::new(TransportConfig {
            tls_roots: TlsRootPolicy::CustomRoots(vec![self.cert.clone()]),
            timeouts: NetworkTimeouts {
                ttfb: Duration::from_secs(1),
                idle_read: Duration::from_secs(1),
                ..NetworkTimeouts::default()
            },
            happy_eyeballs_stagger: Duration::from_secs(5),
            ..TransportConfig::default()
        })
        .expect("transport")
    }
}

/// Answers each request by its head. `None` is silence.
async fn http1(
    tls: Option<Arc<ServerConfig>>,
    answer: impl Fn(&str) -> Option<String> + Clone + Send + Sync + 'static,
) -> u16 {
    async fn serve(
        mut io: impl AsyncRead + AsyncWrite + Unpin,
        answer: impl Fn(&str) -> Option<String>,
    ) {
        let mut head = vec![0; 8192];
        let read = io.read(&mut head).await.unwrap_or(0);
        match answer(&String::from_utf8_lossy(&head[..read])) {
            Some(text) => {
                let _ = io.write_all(text.as_bytes()).await;
                let _ = io.shutdown().await;
            }
            None => std::future::pending().await,
        }
    }
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let (answer, tls) = (answer.clone(), tls.clone());
            tokio::spawn(async move {
                match tls {
                    Some(tls) => {
                        if let Ok(io) = TlsAcceptor::from(tls).accept(tcp).await {
                            serve(io, answer).await;
                        }
                    }
                    None => serve(tcp, answer).await,
                }
            });
        }
    });
    port
}

/// A web server that says "HTTP/3 is there" about `h3_port`.
async fn advertises(tls: &Tls, h3_port: u16) -> u16 {
    http1(Some(tls.server(b"http/1.1")), move |_| {
        Some(format!(
            "HTTP/1.1 200 OK\r\nAccept-Ranges: bytes\r\nContent-Length: {SIZE}\r\n\
             Alt-Svc: h3=\":{h3_port}\"; ma=3600\r\nConnection: close\r\n\r\n"
        ))
    })
    .await
}

/// An HTTP/3 server that says it sends `SIZE` bytes, sends `sent` of them and then goes silent or
/// ends the answer.
fn http3(tls: &Tls, alpn: &[u8], uni_streams: u32, sent: usize, ends: bool) -> u16 {
    let quic = QuicServerConfig::try_from(tls.server(alpn)).expect("quic");
    let mut config = quinn::ServerConfig::with_crypto(Arc::new(quic));
    let mut limits = quinn::TransportConfig::default();
    limits.max_concurrent_uni_streams(uni_streams.into());
    config.transport_config(Arc::new(limits));
    let endpoint =
        quinn::Endpoint::server(config, SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).expect("udp");
    let port = endpoint.local_addr().expect("addr").port();
    tokio::spawn(async move {
        while let Some(incoming) = endpoint.accept().await {
            tokio::spawn(async move {
                let Ok(conn) = incoming.await else { return };
                let conn = h3_quinn::Connection::new(conn);
                let Ok(mut conn) = h3::server::Connection::new(conn).await else {
                    return;
                };
                while let Ok(Some(resolver)) = conn.accept().await {
                    tokio::spawn(async move {
                        let Ok((req, mut stream)) = resolver.resolve_request().await else {
                            return;
                        };
                        let head = Response::builder()
                            .status(StatusCode::OK)
                            .header("accept-ranges", "bytes")
                            .header("content-length", SIZE)
                            .body(())
                            .expect("head");
                        let _ = stream.send_response(head).await;
                        if *req.method() != Method::HEAD {
                            let _ = stream.send_data(Bytes::from(vec![7; sent])).await;
                            if !ends {
                                std::future::pending::<()>().await;
                            }
                        }
                        let _ = stream.finish().await;
                    });
                }
            });
        }
    });
    port
}

fn probe(url: &str, http3_mode: Http3Mode) -> ProbeRequest {
    ProbeRequest {
        url: url.to_owned(),
        referrer_url: None,
        headers: BTreeMap::new(),
        proxy: None,
        allow_private_network: true,
        http3_mode,
    }
}

fn get(url: &str, range: Option<(u64, u64)>) -> RangeRequest {
    RangeRequest {
        url: url.to_owned(),
        referrer_url: None,
        headers: BTreeMap::new(),
        proxy: None,
        allow_private_network: true,
        http3_mode: Http3Mode::Auto,
        range,
        if_range: None,
    }
}

async fn drain(mut stream: Box<dyn ByteChunkStream>) -> (usize, Option<NetError>) {
    let mut bytes = 0;
    while let Some(chunk) = stream.next_chunk().await {
        match chunk {
            Ok(chunk) => bytes += chunk.len(),
            Err(err) => return (bytes, Some(err)),
        }
    }
    (bytes, None)
}

#[tokio::test]
async fn a_port_that_speaks_no_http3_is_not_taken_for_a_bad_certificate() {
    let tls = Tls::new();
    let quic = http3(&tls, b"something-else", 8, 0, true);
    let url = format!("https://localhost:{}/f", advertises(&tls, quic).await);
    let transport = tls.transport();
    for _ in 0..2 {
        let probe = transport.probe(probe(&url, Http3Mode::Auto)).await;
        assert_eq!(probe.expect("without HTTP/3").protocol, ProtocolKind::H1);
    }
    assert!(transport.h3_driver().is_circuit_open("localhost", quic));
}

#[tokio::test]
async fn an_unknown_certificate_over_http3_still_ends_the_request() {
    let (known, other) = (Tls::new(), Tls::new());
    let quic = http3(&other, b"h3", 8, 0, true);
    let url = format!("https://localhost:{}/f", advertises(&known, quic).await);
    let transport = known.transport();
    let first = transport.probe(probe(&url, Http3Mode::Auto)).await;
    first.expect("HTTP/1.1");
    let second = transport.probe(probe(&url, Http3Mode::Auto)).await;
    assert!(matches!(second, Err(NetError::Tls(_))), "{second:?}");
}

#[tokio::test]
async fn http3_that_breaks_in_the_body_is_not_taken_again() {
    let tls = Tls::new();
    for ends in [false, true] {
        let quic = http3(&tls, b"h3", 8, 5_000, ends);
        let url = format!("https://localhost:{}/f", advertises(&tls, quic).await);
        let transport = tls.transport();
        let first = transport.probe(probe(&url, Http3Mode::Auto)).await;
        assert_eq!(first.expect("first").protocol, ProtocolKind::H1);

        let stream = transport.open_range_stream(get(&url, None)).await;
        let stream = stream.expect("over HTTP/3");
        assert_eq!(stream.negotiated_protocol(), ProtocolKind::H3);
        let (bytes, error) = drain(stream).await;
        assert_eq!(bytes, 5_000);
        match error {
            Some(NetError::Timeout(_)) if !ends => {}
            Some(NetError::Transport(text)) if ends => {
                assert!(text.contains("195000 bytes too early"), "{text}");
            }
            other => panic!("{other:?}"),
        }
        let next = transport.probe(probe(&url, Http3Mode::Auto)).await;
        assert_eq!(next.expect("next").protocol, ProtocolKind::H1);
    }
}

#[tokio::test]
async fn an_http3_server_that_allows_no_streams_cannot_hold_the_request() {
    let tls = Tls::new();
    let quic = http3(&tls, b"h3", 0, 0, true);
    let url = format!("https://localhost:{quic}/f");
    let transport = tls.transport();
    let request = transport.probe(probe(&url, Http3Mode::Prefer));
    let answer = tokio::time::timeout(Duration::from_secs(15), request).await;
    assert!(answer.expect("waits for ever").is_err());
}

#[tokio::test]
async fn a_server_that_never_answers_head_is_asked_with_get() {
    let port = http1(None, |head| {
        head.starts_with("GET").then(|| {
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-0/5000\r\n\
             Content-Length: 1\r\nConnection: close\r\n\r\nx"
                .to_owned()
        })
    })
    .await;
    let url = format!("http://localhost:{port}/f");
    let transport = Tls::new().transport();
    let answer = transport.probe(probe(&url, Http3Mode::Auto));
    assert_eq!(answer.await.expect("GET").total_bytes, Some(5_000));
}

#[tokio::test]
async fn bytes_of_another_place_are_refused() {
    let port = http1(None, |_| {
        Some(
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-9/5000\r\n\
             Content-Length: 10\r\nConnection: close\r\n\r\n0123456789"
                .to_owned(),
        )
    })
    .await;
    let url = format!("http://localhost:{port}/f");
    let transport = Tls::new().transport();
    let right = transport.open_range_stream(get(&url, Some((0, 9)))).await;
    assert_eq!(drain(right.expect("the right place")).await.0, 10);
    let wrong = transport.open_range_stream(get(&url, Some((100, 109))));
    assert!(matches!(wrong.await.err(), Some(NetError::Transport(_))));
}

#[tokio::test]
async fn addresses_that_never_answer_do_not_hide_one_that_does() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    // Two addresses that belong to nobody (RFC 5737).
    let addresses = [
        SocketAddr::from(([192, 0, 2, 1], 9)),
        SocketAddr::from(([198, 51, 100, 1], 9)),
        listener.local_addr().expect("addr"),
    ];
    let started = Instant::now();
    let stream = dial_first_available(&addresses, None, Duration::from_secs(10)).await;
    let peer = stream.expect("connected").peer_addr().expect("peer");
    assert_eq!(peer, addresses[2]);
    let took = started.elapsed();
    assert!(took < Duration::from_secs(5), "{took:?}");
}
