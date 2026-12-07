use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

use super::*;
use crate::providers::mail::MailSecret;

const ALICE: &[u8] = b"From: Alice <alice@example.com>\r\nSubject: Hi\r\n\r\nHello world\r\n";
const BOB: &[u8] = b"From: bob@example.com\r\nSubject: Second\r\n\r\nAnother body\r\n";

fn creds(port: u16) -> ImapCredentials {
    ImapCredentials {
        host: "127.0.0.1".into(),
        port,
        username: "alice".into(),
        password: MailSecret::new("pw"),
    }
}

#[test]
fn parse_message_extracts_headers_and_text_body() {
    let message = parse_message(ALICE);
    assert_eq!(message.from_email, "alice@example.com");
    assert_eq!(message.from_name, "Alice");
    assert_eq!(message.subject, "Hi");
    assert!(message.body.contains("Hello world"));
}

#[test]
fn parse_message_leaves_absent_fields_empty() {
    let message = parse_message(BOB);
    assert_eq!(message.from_name, "");
    assert_eq!(message.from_email, "bob@example.com");
    assert_eq!(parse_message(b""), InboundEmail::default());
}

/// A plaintext IMAP server holding UIDs 3 (Alice) and 7 (Bob), both unseen.
/// Returns every command line it received.
async fn fake_imap() -> (u16, tokio::task::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = tokio::spawn(async move {
        let (sock, _) = listener.accept().await.unwrap();
        let (read, mut write) = sock.into_split();
        let mut lines = BufReader::new(read).lines();
        let mut seen = Vec::new();
        write.write_all(b"* OK fake ready\r\n").await.unwrap();
        while let Ok(Some(line)) = lines.next_line().await {
            seen.push(line.clone());
            let (tag, command) = line.split_once(' ').unwrap_or((line.as_str(), ""));
            let upper = command.to_ascii_uppercase();
            let mut reply = Vec::new();
            if upper.starts_with("SELECT") {
                reply.extend_from_slice(b"* 2 EXISTS\r\n* FLAGS (\\Seen)\r\n");
            } else if upper.starts_with("UID SEARCH") {
                reply.extend_from_slice(b"* SEARCH 7 3\r\n");
            } else if upper.starts_with("UID FETCH") {
                for (seq, uid, raw) in [(1, 3, ALICE), (2, 7, BOB)] {
                    reply.extend_from_slice(
                        format!("* {seq} FETCH (UID {uid} BODY[] {{{}}}\r\n", raw.len()).as_bytes(),
                    );
                    reply.extend_from_slice(raw);
                    reply.extend_from_slice(b")\r\n");
                }
            } else if upper.starts_with("LOGOUT") {
                reply.extend_from_slice(b"* BYE\r\n");
            }
            reply.extend_from_slice(format!("{tag} OK done\r\n").as_bytes());
            if write.write_all(&reply).await.is_err() || upper.starts_with("LOGOUT") {
                break;
            }
        }
        seen
    });
    (port, handle)
}

#[tokio::test]
async fn unseen_mail_is_fetched_by_uid_without_being_marked() {
    let (port, server) = fake_imap().await;
    let tcp = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut session = open_session(tcp, &creds(port), "INBOX").await.unwrap();
    let fetched = fetch_unseen_on(&mut session).await.unwrap();
    store_seen_on(&mut session, &[3, 7]).await.unwrap();
    let _ = session.logout().await;

    assert_eq!(
        fetched.iter().map(|f| f.uid).collect::<Vec<_>>(),
        vec![3, 7]
    );
    assert_eq!(fetched[0].email.subject, "Hi");
    assert_eq!(fetched[1].email.from_email, "bob@example.com");

    let commands = server.await.unwrap();
    let joined = commands.join("\n");
    assert!(joined.contains("SELECT \"INBOX\""), "{joined}");
    assert!(joined.contains("UID SEARCH UNSEEN"), "{joined}");
    // PEEK is the point: a plain BODY[] fetch would set \Seen, and a message
    // that then failed to file would never be fetched again.
    assert!(
        joined.contains("UID FETCH 3,7 (UID BODY.PEEK[])"),
        "{joined}"
    );
    let fetch_at = commands
        .iter()
        .position(|c| c.contains("UID FETCH"))
        .unwrap();
    let store_at = commands
        .iter()
        .position(|c| c.contains("UID STORE"))
        .unwrap();
    assert!(fetch_at < store_at, "nothing is marked during the fetch");
    assert!(
        joined.contains("UID STORE 3,7 +FLAGS.SILENT (\\Seen)"),
        "{joined}"
    );
}

#[tokio::test]
async fn marking_nothing_never_dials() {
    // Port 9 (discard) is not listening; a dial would fail.
    AsyncImapReceiver::new()
        .mark_seen(&creds(9), &[])
        .await
        .unwrap();
}

#[tokio::test]
async fn a_stalled_server_times_out() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let _hold = tokio::spawn(async move {
        let (sock, _) = listener.accept().await.unwrap();
        tokio::time::sleep(Duration::from_secs(30)).await;
        drop(sock);
    });
    let error = AsyncImapReceiver::new()
        .with_timeout(Duration::from_millis(200))
        .fetch_new(&creds(port))
        .await
        .unwrap_err();
    assert_eq!(error, MailError::TimedOut);
}

#[test]
fn the_mailbox_defaults_to_inbox_and_is_configurable() {
    assert_eq!(AsyncImapReceiver::new().mailbox(), "INBOX");
    assert_eq!(
        AsyncImapReceiver::default()
            .with_mailbox("Archive")
            .mailbox(),
        "Archive"
    );
}

#[tokio::test]
async fn imap_tls_refuses_plaintext_before_sending_mailbox_credentials() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        socket
            .write_all(b"* OK plaintext server\r\n")
            .await
            .unwrap();
        let mut bytes = [0; 1024];
        let count = tokio::io::AsyncReadExt::read(&mut socket, &mut bytes)
            .await
            .unwrap();
        assert!(!String::from_utf8_lossy(&bytes[..count]).contains("LOGIN"));
    });
    let error = AsyncImapReceiver::new()
        .with_timeout(Duration::from_secs(1))
        .fetch_new(&creds(port))
        .await
        .unwrap_err();
    assert!(matches!(error, MailError::Transport(detail) if detail.contains("tls connect")));
    server.await.unwrap();
}

#[tokio::test]
async fn imap_acknowledgment_propagates_connection_failure() {
    let error = AsyncImapReceiver::new()
        .with_timeout(Duration::from_secs(1))
        .mark_seen(&creds(0), &[3])
        .await
        .unwrap_err();
    assert!(matches!(error, MailError::Transport(detail) if detail.contains("imap connect")));
}

/// A plaintext IMAP server whose untagged reply and final status for each
/// command come from `respond`; a `MALFORMED` status answers with an unparsable
/// line. Returns every command line it received.
async fn scripted_imap(
    respond: fn(&str) -> (Vec<u8>, &'static str),
) -> (u16, tokio::task::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = tokio::spawn(async move {
        let (sock, _) = listener.accept().await.unwrap();
        let (read, mut write) = sock.into_split();
        let mut lines = BufReader::new(read).lines();
        let mut seen = Vec::new();
        write.write_all(b"* OK fake ready\r\n").await.unwrap();
        while let Ok(Some(line)) = lines.next_line().await {
            seen.push(line.clone());
            let (tag, command) = line.split_once(' ').unwrap_or((line.as_str(), ""));
            let upper = command.to_ascii_uppercase();
            let (mut reply, status) = respond(&upper);
            if status == "MALFORMED" {
                let _ = write.write_all(b"* 1 FETCH (UID \x01\x02 ((((\r\n").await;
                let _ = write
                    .write_all(format!("{tag} OK done\r\n").as_bytes())
                    .await;
                continue;
            }
            reply.extend_from_slice(format!("{tag} {status}\r\n").as_bytes());
            if write.write_all(&reply).await.is_err() || upper.starts_with("LOGOUT") {
                break;
            }
        }
        seen
    });
    (port, handle)
}

async fn session_on(port: u16) -> Session<TcpStream> {
    let tcp = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    open_session(tcp, &creds(port), "INBOX").await.unwrap()
}

#[tokio::test]
async fn rejected_login_never_selects_a_mailbox() {
    let (port, server) = scripted_imap(|command| {
        if command.starts_with("LOGIN") {
            (Vec::new(), "NO bad credentials")
        } else {
            (Vec::new(), "OK done")
        }
    })
    .await;
    let tcp = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let error = open_session(tcp, &creds(port), "INBOX").await.unwrap_err();
    assert!(matches!(&error, MailError::Transport(detail) if detail.starts_with("imap login")));
    let commands = server.await.unwrap();
    assert!(
        !commands.iter().any(|c| c.contains("SELECT")),
        "{commands:?}"
    );
}

#[tokio::test]
async fn a_missing_mailbox_fails_the_session() {
    let (port, _server) = scripted_imap(|command| {
        if command.starts_with("SELECT") {
            (Vec::new(), "NO no such mailbox")
        } else {
            (Vec::new(), "OK done")
        }
    })
    .await;
    let tcp = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let error = open_session(tcp, &creds(port), "Missing")
        .await
        .unwrap_err();
    assert!(matches!(&error, MailError::Transport(detail) if detail.starts_with("imap select")));
}

#[tokio::test]
async fn an_empty_search_fetches_nothing() {
    let (port, server) = scripted_imap(|command| {
        if command.starts_with("UID SEARCH") {
            (b"* SEARCH\r\n".to_vec(), "OK done")
        } else {
            (Vec::new(), "OK done")
        }
    })
    .await;
    let mut session = session_on(port).await;
    assert!(fetch_unseen_on(&mut session).await.unwrap().is_empty());
    let _ = session.logout().await;
    let commands = server.await.unwrap();
    assert!(
        !commands.iter().any(|c| c.contains("UID FETCH")),
        "{commands:?}"
    );
}

#[tokio::test]
async fn a_malformed_search_reply_is_a_transport_error() {
    let (port, _server) = scripted_imap(|command| {
        if command.starts_with("UID SEARCH") {
            (Vec::new(), "MALFORMED")
        } else {
            (Vec::new(), "OK done")
        }
    })
    .await;
    let mut session = session_on(port).await;
    let error = fetch_unseen_on(&mut session).await.unwrap_err();
    assert!(matches!(&error, MailError::Transport(detail) if detail.starts_with("imap search")));
}

#[tokio::test]
async fn fetch_responses_without_a_body_are_skipped() {
    let (port, _server) = scripted_imap(|command| {
        if command.starts_with("UID SEARCH") {
            (b"* SEARCH 3 7\r\n".to_vec(), "OK done")
        } else if command.starts_with("UID FETCH") {
            let mut reply = b"* 1 FETCH (UID 3)\r\n".to_vec();
            reply.extend_from_slice(
                format!("* 2 FETCH (UID 7 BODY[] {{{}}}\r\n", BOB.len()).as_bytes(),
            );
            reply.extend_from_slice(BOB);
            reply.extend_from_slice(b")\r\n");
            (reply, "OK done")
        } else {
            (Vec::new(), "OK done")
        }
    })
    .await;
    let mut session = session_on(port).await;
    let fetched = fetch_unseen_on(&mut session).await.unwrap();
    assert_eq!(fetched.iter().map(|f| f.uid).collect::<Vec<_>>(), vec![7]);
    assert_eq!(fetched[0].email.subject, "Second");
}

#[tokio::test]
async fn a_malformed_fetch_reply_is_a_transport_error() {
    let (port, _server) = scripted_imap(|command| {
        if command.starts_with("UID SEARCH") {
            (b"* SEARCH 3\r\n".to_vec(), "OK done")
        } else if command.starts_with("UID FETCH") {
            (Vec::new(), "MALFORMED")
        } else {
            (Vec::new(), "OK done")
        }
    })
    .await;
    let mut session = session_on(port).await;
    let error = fetch_unseen_on(&mut session).await.unwrap_err();
    assert!(matches!(&error, MailError::Transport(detail) if detail.starts_with("imap fetch")));
}

#[tokio::test]
async fn a_malformed_store_reply_is_a_transport_error() {
    let (port, _server) = scripted_imap(|command| {
        if command.starts_with("UID STORE") {
            (Vec::new(), "MALFORMED")
        } else {
            (Vec::new(), "OK done")
        }
    })
    .await;
    let mut session = session_on(port).await;
    let error = store_seen_on(&mut session, &[3]).await.unwrap_err();
    assert!(matches!(&error, MailError::Transport(detail) if detail.starts_with("imap store")));
}
