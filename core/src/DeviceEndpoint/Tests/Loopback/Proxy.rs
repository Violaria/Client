use super::*;
use ArmillaryProtocol::{DeviceTransportWebSocketProtocol, LimitDeviceCarrierFrameBytes};
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::{
    accept_hdr_async,
    tungstenite::{Message, handshake::server},
};

#[tokio::test]
async fn ProxyUpgradeRequiresPkiAndAnExactUncompressedProtocol() {
    tokio::time::timeout(Duration::from_secs(20), CheckUpgradeCases())
        .await
        .unwrap();
}

async fn CheckUpgradeCases() {
    let Host = Host::New();
    for Mode in [
        "UnknownIssuer",
        "WrongName",
        "Missing",
        "Extensions",
        "Redirect",
        "Binary",
        "Text",
        "TooLarge",
    ] {
        let mut Roots = rustls::RootCertStore::empty();
        if Mode != "UnknownIssuer" {
            Roots.add(Host.Leaf.clone()).unwrap();
        }
        let mut Config = Host.Acceptor(true).config().as_ref().clone();
        Config.alpn_protocols = vec![b"http/1.1".to_vec()];
        let (Client, Server) = tokio::io::duplex(2048);
        let Task = tokio::spawn(async move {
            let Accepted = TlsAcceptor::from(Arc::new(Config)).accept(Server).await;
            if matches!(Mode, "UnknownIssuer" | "WrongName") {
                assert!(Accepted.is_err());
                return;
            }
            let Stream = Accepted.unwrap();
            assert_eq!(
                Stream.get_ref().1.alpn_protocol(),
                Some(b"http/1.1".as_slice())
            );
            let Socket = accept_hdr_async(
                Stream,
                move |Request: &server::Request, mut Reply: server::Response| {
                    assert_eq!(Request.uri(), "/Api/V3/DeviceEndpoint/Carrier");
                    assert!(!Request.headers().contains_key(header::AUTHORIZATION));
                    assert!(!Request.headers().contains_key(header::COOKIE));
                    assert_eq!(
                        Request.headers()[header::SEC_WEBSOCKET_PROTOCOL],
                        DeviceTransportWebSocketProtocol
                    );
                    if Mode == "Redirect" {
                        let mut Error = server::ErrorResponse::new(None);
                        *Error.status_mut() = StatusCode::TEMPORARY_REDIRECT;
                        Error
                            .headers_mut()
                            .insert(header::LOCATION, "https://localhost/".parse().unwrap());
                        return Err(Error);
                    }
                    if Mode != "Missing" {
                        Reply.headers_mut().insert(
                            header::SEC_WEBSOCKET_PROTOCOL,
                            DeviceTransportWebSocketProtocol.parse().unwrap(),
                        );
                    }
                    if Mode == "Extensions" {
                        Reply.headers_mut().insert(
                            header::SEC_WEBSOCKET_EXTENSIONS,
                            "permessage-deflate".parse().unwrap(),
                        );
                    }
                    Ok(Reply)
                },
            )
            .await;
            match Mode {
                "Binary" => {
                    let mut Ws = Socket.unwrap();
                    let mut Data = Vec::new();
                    while Data.len() < 100000 {
                        let Message::Binary(Chunk) = Ws.next().await.unwrap().unwrap() else {
                            panic!()
                        };
                        assert!(Chunk.len() <= LimitDeviceCarrierFrameBytes as usize);
                        Data.extend_from_slice(&Chunk);
                    }
                    assert_eq!(Data, vec![19; 100000]);
                    Ws.send(Message::binary(b"abcdef".to_vec())).await.unwrap();
                }
                "Text" => {
                    Socket
                        .unwrap()
                        .send(Message::text("invalid"))
                        .await
                        .unwrap();
                }
                "TooLarge" => {
                    let _ = Socket
                        .unwrap()
                        .send(Message::binary(vec![
                            1;
                            LimitDeviceCarrierFrameBytes as usize
                                + 1
                        ]))
                        .await;
                }
                _ => {}
            }
        });
        let Address = DeviceEndpointAddress::Parse(if Mode == "WrongName" {
            "wss://other.example"
        } else {
            "wss://localhost"
        })
        .unwrap();
        let Result = Carrier::Connect(&Address, Client, Roots).await;
        match Mode {
            "UnknownIssuer" | "WrongName" => assert!(matches!(Result, Err(Failure::Tls))),
            "Missing" | "Extensions" | "Redirect" => {
                assert!(matches!(Result, Err(Failure::Carrier)))
            }
            "Binary" => {
                let mut Stream = Result.unwrap();
                Stream.write_all(&vec![19; 100000]).await.unwrap();
                Stream.flush().await.unwrap();
                let mut Data = [0; 6];
                Stream.read_exact(&mut Data[..2]).await.unwrap();
                Stream.read_exact(&mut Data[2..]).await.unwrap();
                assert_eq!(&Data, b"abcdef");
            }
            _ => {
                assert!(Result.unwrap().read_u8().await.is_err());
            }
        }
        Task.await.unwrap();
    }
}
