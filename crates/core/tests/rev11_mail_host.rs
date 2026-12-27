//! Review rev11 proof: the mail host guard (`check_outbound_host`) fails closed, refuses the
//! extra IPv6 forms, and the SMTP path goes to the address that passed the check.
use std::time::Duration;

use twb_core::http::{check_outbound_host, is_private, resolve_outbound_host};
use twb_core::{App, Mail, Options};

fn refused(result: &Result<(), twb_core::Error>, host: &str) {
    let err = result
        .as_ref()
        .expect_err(&format!("{host} should be refused"));
    assert!(!err.message.trim().is_empty(), "{host}: clear text");
}

#[tokio::test]
async fn rev11_literal_and_resolved_hosts() {
    let refused_hosts = [
        "127.0.0.1",
        "127.0.0.2",
        "10.0.0.1",
        "172.16.5.4",
        "192.168.1.10",
        "169.254.1.1",
        "100.64.0.1",
        "0.0.0.0",
        "::1",
        "::",
        "::ffff:127.0.0.1",
        "::ffff:7f00:1",
        "::ffff:10.0.0.1",
        "::ffff:0:127.0.0.1",
        "0:0:0:0:0:ffff:127.0.0.1",
        "::127.0.0.1",
        "fe80::1",
        "fc00::1",
        "fd12:3456::1",
        "fec0::1",
        "2002:7f00:0001::1",
        "64:ff9b::127.0.0.1",
        "[::1]",
        "[::ffff:127.0.0.1]",
        "localhost",
        "LOCALHOST",
        "localhost.",
        "a.localhost",
        "a.localhost.",
    ];
    for host in refused_hosts {
        let result = check_outbound_host(host, false).await;
        refused(&result, host);
    }
    println!(
        "ALL {count} private literal/name forms refused",
        count = refused_hosts.len()
    );
    assert!(is_private("::ffff:0:127.0.0.1".parse().unwrap()));
    assert!(is_private("fec0::1".parse().unwrap()));

    // Legacy IPv4 spellings: refused (an unresolvable name is refused now, and a resolver that
    // reads them gives a private address that is refused too).
    for host in [
        "2130706433",
        "0x7f000001",
        "0177.0.0.1",
        "127.1",
        "127.0.1",
        "127.000.000.001",
        "0x7f.0.0.1",
        "017700000001",
        "2130706433.",
        "127.0.0.1.",
    ] {
        let result = check_outbound_host(host, false).await;
        println!(
            "LEGACY {host:?}: guard={:?} message={:?}",
            result.as_ref().err().map(|e| e.code),
            result.as_ref().err().map(|e| e.message.as_str())
        );
        refused(&result, host);
    }

    // Public literals are allowed. Nothing is contacted; only the guard is asked.
    for host in ["8.8.8.8", "1.1.1.1", "2606:4700:4700::1111"] {
        assert!(!is_private(host.parse().unwrap()), "{host}");
        check_outbound_host(host, false)
            .await
            .unwrap_or_else(|e| panic!("{host} should pass: {} {}", e.code, e.message));
    }
    // allow_private = true lets localhost through and gives the address to connect to.
    check_outbound_host("localhost", true)
        .await
        .expect("allowed");
    check_outbound_host("127.0.0.1", true)
        .await
        .expect("allowed");
    let pinned = resolve_outbound_host("127.0.0.1", 2525, true)
        .await
        .expect("address");
    assert_eq!(
        pinned,
        vec!["127.0.0.1:2525".parse().expect("socket address")]
    );
    let local = resolve_outbound_host("localhost", 2525, true)
        .await
        .expect("localhost");
    assert!(
        !local.is_empty() && local.iter().all(|a| a.port() == 2525),
        "{local:?}"
    );

    // A name that cannot be resolved is refused, with plain words.
    let lost = check_outbound_host("twb-rev11-no-such-name.invalid", false).await;
    println!(
        "UNRESOLVED guard={:?} message={:?}",
        lost.as_ref().err().map(|e| e.code),
        lost.as_ref().err().map(|e| e.message.as_str())
    );
    refused(&lost, "unresolvable name");
    let lost = resolve_outbound_host("twb-rev11-no-such-name.invalid", 25, false).await;
    assert!(lost.is_err(), "an unresolvable name has no address");
    assert!(!lost.unwrap_err().message.trim().is_empty());

    // Blank hosts are refused with plain words.
    for blank in ["", "   ", "[]"] {
        let result = check_outbound_host(blank, false).await;
        let err = result.as_ref().expect_err(&format!("{blank:?} refused"));
        println!("BLANK {blank:?}: message={:?}", err.message);
        assert!(
            err.message.to_ascii_lowercase().contains("mail server"),
            "{blank:?}: {}",
            err.message
        );
        refused(&result, blank);
    }

    // Extra IPv6 spellings: refused by the guard.
    for host in [
        "::ffff:0:127.0.0.1",
        "64:ff9b:1::7f00:1",
        "fec0::1",
        "[::1].",
        "2130706433",
        "127.1",
        "0x7f000001",
        "0177.0.0.1",
        "127.0.0.1",
        "localhost",
    ] {
        let result = check_outbound_host(host, false).await;
        println!(
            "EXTRA {host:?} guard={:?}",
            result.as_ref().err().map(|e| e.code)
        );
        refused(&result, host);
    }
}

/// An SMTP server on 127.0.0.1 that takes one mail and says whether it got it.
async fn stand_in_smtp() -> (u16, tokio::task::JoinHandle<String>) {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let (read, mut write) = socket.into_split();
        let mut lines = BufReader::new(read).lines();
        let mut got = String::new();
        let mut data = false;
        write.write_all(b"220 test\r\n").await.unwrap();
        while let Ok(Some(line)) = lines.next_line().await {
            got.push_str(&line);
            got.push('\n');
            let reply: &[u8] = if data {
                if line != "." {
                    continue;
                }
                data = false;
                b"250 taken\r\n"
            } else if line.starts_with("DATA") {
                data = true;
                b"354 go on\r\n"
            } else if line.starts_with("QUIT") {
                write.write_all(b"221 bye\r\n").await.unwrap();
                break;
            } else {
                b"250 ok\r\n"
            };
            write.write_all(reply).await.unwrap();
            if got.contains("\n.\n") {
                break;
            }
        }
        got
    });
    (port, task)
}

/// The host name is resolved once by the guard; the mail goes to one of the addresses that
/// passed, even when `localhost` names two families and only one takes connections.
#[tokio::test]
async fn rev11_mail_goes_to_the_resolved_address() {
    let dir = std::env::temp_dir().join(format!("twb-mail-pin-{}", std::process::id()));
    let app = App::open(
        Options {
            data_dir: dir.clone(),
            trusted_proxies: vec![],
        },
        vec![],
    )
    .await
    .unwrap();
    let (port, server) = stand_in_smtp().await;
    app.write(move |tx| {
        tx.set_setting("mail_enabled", "true")?;
        tx.set_setting("mail_server", "localhost")?;
        tx.set_setting("allow_private_addresses", "true")?;
        tx.set_setting("mail_port", &port.to_string())?;
        tx.set_setting("mail_use_tls", "false")?;
        tx.set_setting("mail_default_sender", "office@example.test")
    })
    .await
    .unwrap();
    let mail = Mail::to("someone@example.test", "Pinned", "Text");
    twb_core::mail::send_now(&app, &mail).await.expect("sent");
    let got = tokio::time::timeout(Duration::from_secs(10), server)
        .await
        .expect("mail arrived")
        .unwrap();
    assert!(got.contains("Subject: Pinned"), "{got}");
    drop(app);
    let _ = std::fs::remove_dir_all(dir);
}
