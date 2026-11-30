//! `/download`: a file on the session's machine, sent to the client that asked for it, the other
//! way from an upload.

use std::{path::PathBuf, sync::Arc};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use kamchatka::remote::protocol::{Command, Message};
use nachalnik::{ModelResponse, test::call};
use serde_json::json;

use crate::{Peer, Slow, quit, served};

/// Bytes that are not text, so nothing on the way can treat them as text.
const BYTES: &[u8] = &[0x89, b'P', b'N', b'G', 0x00, 0xff, 0xfe, b'\n', 0x80];

/// A scratch directory of this test's own, emptied first.
fn scratch(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("kamchatka-download-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");

    dir
}

/// Whether a message is a line the session said with these words in it.
fn said(message: &Message, words: &str) -> bool {
    matches!(message, Message::Said { text, .. } if text.contains(words))
}

/// A client's `/download` sends the file to that client, ahead of the answer to the line, under
/// the last part of its path, and the session says it did.
#[tokio::test]
async fn a_clients_download_is_sent_back_to_the_client() {
    let dir = scratch("sent");
    let path = dir.join("made by the model.bin");
    std::fs::write(&path, BYTES).expect("the file");

    let session = served(vec![], |_| {}).await;
    let (mut peer, _) = Peer::attached(&session.at).await;
    peer.send(Command::Submit {
        line: format!("/download {}", path.display()),
    })
    .await;
    let heard = peer
        .until(|message| matches!(message, Message::Replied { .. }))
        .await;
    let sent = heard
        .iter()
        .find_map(|message| match message {
            Message::File {
                name,
                media_type,
                data,
            } => Some((name.clone(), media_type.clone(), data.clone())),
            _ => None,
        })
        .unwrap_or_else(|| panic!("the file, before the answer to the line: {heard:?}"));
    assert_eq!(
        sent.0, "made by the model.bin",
        "only the last part of the path"
    );
    assert_eq!(sent.1, "application/octet-stream");
    assert_eq!(STANDARD.decode(&sent.2).expect("base64"), BYTES);
    let receipt = "sent to the client that asked for it: 9 bytes";
    if !heard.iter().any(|message| said(message, receipt)) {
        peer.until(|message| said(message, receipt)).await;
    }

    quit(&session.at).await;
    let (app, outcome) = session.ended().await;
    outcome.expect("the session failed");
    assert!(app.offered.is_none(), "nothing is left waiting to be sent");
    let _ = std::fs::remove_dir_all(dir);
}

/// A path that is not there, or is not a file, is refused with the reason, and nothing is sent.
#[tokio::test]
async fn a_download_that_cannot_be_read_sends_nothing() {
    let dir = scratch("refused");
    let session = served(vec![], |_| {}).await;
    let (mut peer, _) = Peer::attached(&session.at).await;

    for (path, why) in [
        (dir.join("not there"), "could not read"),
        (dir.clone(), "only a file can be downloaded"),
    ] {
        peer.send(Command::Submit {
            line: format!("/download {}", path.display()),
        })
        .await;
        // the answer and the line saying why come by different ways, in either order
        let mut heard = peer
            .until(|message| matches!(message, Message::Replied { .. }))
            .await;
        if !heard.iter().any(|message| said(message, why)) {
            heard.extend(peer.until(|message| said(message, why)).await);
        }
        assert!(
            !heard.iter().any(|m| matches!(m, Message::File { .. })),
            "{heard:?}"
        );
    }

    quit(&session.at).await;
    let (_, outcome) = session.ended().await;
    outcome.expect("the session failed");
    let _ = std::fs::remove_dir_all(dir);
}

/// A client's `/download` held behind a switch and handed in after the turn is said not to be sent,
/// since the reply that would have carried the file has already gone.
#[tokio::test]
async fn a_clients_download_held_for_later_is_not_sent() {
    let dir = scratch("held");
    let path = dir.join("report.pdf");
    std::fs::write(&path, BYTES).expect("the file");

    let script = vec![ModelResponse::tool_calls(vec![call(
        "c1",
        "wait",
        json!({}),
    )])];
    let session = served(script, |app| {
        app.kernel.add_tool(Arc::new(Slow));
    })
    .await;
    let (mut peer, _) = Peer::attached(&session.at).await;
    peer.send(Command::Submit {
        line: "go".to_owned(),
    })
    .await;
    peer.until_record("tool.started").await;

    // a switch typed into a running turn waits for the end of it, and so does what follows it
    let download = format!("/download {}", path.display());
    for line in ["/model other", download.as_str(), "/stop"] {
        peer.send(Command::Submit {
            line: line.to_owned(),
        })
        .await;
    }
    let heard = peer
        .until(|message| said(message, "report.pdf was not sent"))
        .await;
    assert!(
        !heard
            .iter()
            .any(|message| matches!(message, Message::File { .. })),
        "{heard:?}"
    );

    quit(&session.at).await;
    let (app, outcome) = session.ended().await;
    outcome.expect("the session failed");
    assert!(app.offered.is_none());
    let _ = std::fs::remove_dir_all(dir);
}
