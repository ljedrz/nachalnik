//! `upload`: a file from the client's machine, attached as `/attach` attaches one from the
//! session's.
//!
//! note: the point of these is that an uploaded file is the same item `/attach` builds, except for
//! what it is called. Its label says it was uploaded, because the model has a filesystem tool and
//! would try to read a label that looks like a path on the session's machine.

use std::sync::Arc;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use kamchatka::{
    app::{Did, Speaker},
    remote::protocol::{Command, Message},
};
use nachalnik::{
    Capability, ModelResponse,
    test::{ConstTool, call},
};
use serde_json::json;

use crate::{Peer, served};

/// A PNG's first eight bytes, which are not valid UTF-8.
const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

/// A text file goes in as text under its own name, and the question sent with it starts a turn.
///
/// note: the client sent a whole path, and only its last part is kept. The path is on the client's
/// machine, and on the session's it names nothing.
#[tokio::test]
async fn an_uploaded_file_is_attached_and_asked_about() {
    let session = served(vec![ModelResponse::text("it says hello")], |_| {}).await;

    let (mut peer, _) = Peer::attached(&session.at).await;
    peer.send(Command::Upload {
        name: "/home/somebody/notes.md".to_owned(),
        data: STANDARD.encode("# hello\n"),
        asked: "what does it say?".to_owned(),
    })
    .await;
    peer.until_words("it says hello").await;

    peer.send(Command::Submit {
        line: "/quit".to_owned(),
    })
    .await;
    let (app, ended) = session.ended().await;
    ended.expect("the session failed");

    let items = app.kernel.items();
    let at = items
        .iter()
        .position(|item| item.label == "notes.md (uploaded)")
        .expect("the file is in the context under its name");
    assert_eq!(items[at].source, "file");
    assert_eq!(items[at].content.as_text(), Some("# hello\n"));
    assert_eq!(
        items[at + 1].content.as_text(),
        Some("what does it say?"),
        "the question goes in after the file, as `/attach` puts it"
    );
}

/// A picture goes in as bytes, and what cannot be attached is said rather than put in.
#[tokio::test]
async fn an_uploaded_picture_is_bytes_and_a_bad_one_is_refused() {
    let session = served(vec![], |_| {}).await;

    let (mut peer, _) = Peer::attached(&session.at).await;
    peer.send(Command::Upload {
        name: "shot.png".to_owned(),
        data: STANDARD.encode(PNG),
        asked: String::new(),
    })
    .await;
    let heard = peer
        .until(|message| matches!(message, Message::Replied { .. }))
        .await;
    let Some(Message::Replied { did, busy, .. }) = heard.last() else {
        unreachable!("just matched")
    };
    assert_eq!(*did, Did::Ran);
    assert!(!busy, "nothing was asked, so no turn started");

    peer.send(Command::Upload {
        name: "other.png".to_owned(),
        data: "this is not base64!".to_owned(),
        asked: String::new(),
    })
    .await;
    // note: `until` the line rather than the reply, because what the session says goes to every
    // client on its own, and may arrive on either side of the answer to the one that asked
    let heard = peer
        .until(|message| {
            matches!(
                message,
                Message::Said {
                    speaker: Speaker::Error,
                    ..
                }
            )
        })
        .await;
    let Some(Message::Said { text, .. }) = heard.last() else {
        unreachable!("just matched")
    };
    assert!(
        text.contains("other.png did not arrive as base64"),
        "{text}"
    );

    peer.send(Command::Submit {
        line: "/quit".to_owned(),
    })
    .await;
    let (app, ended) = session.ended().await;
    ended.expect("the session failed");

    let items = app.kernel.items();
    assert!(
        !items.iter().any(|item| item.label.starts_with("other.png")),
        "a file that did not arrive is not in the context"
    );
    let shot = items
        .iter()
        .find(|item| item.label == "shot.png (uploaded)")
        .expect("the picture is in the context");
    let blobs = shot.content.blobs();
    assert_eq!(blobs.len(), 1, "the picture travels as bytes");
    assert_eq!(&*blobs[0].media_type, "image/png");
    assert_eq!(*blobs[0].data, *STANDARD.encode(PNG));
    assert!(
        shot.content
            .to_text()
            .contains("not a file on this machine"),
        "the caption says where the file is not: {}",
        shot.content.to_text()
    );
}

/// A file sent while a call waits on a question is refused, as `/attach` is then.
///
/// note: put in there, the file would land between the call and its result, a shape most APIs
/// refuse. The session says why, and nothing is added.
#[tokio::test]
async fn a_file_sent_during_a_turn_is_refused() {
    let script = vec![ModelResponse::tool_calls(vec![call(
        "c1",
        "peek",
        json!({}),
    )])];
    let session = served(script, |app| {
        app.kernel.add_tool(Arc::new(
            ConstTool::new("peek", "the answer").with_capabilities([Capability::fs("read")]),
        ));
    })
    .await;

    let (mut peer, _) = Peer::attached(&session.at).await;
    peer.send(Command::Submit {
        line: "go".to_owned(),
    })
    .await;
    peer.until_record("permission.requested").await;

    peer.send(Command::Upload {
        name: "notes.md".to_owned(),
        data: STANDARD.encode("# hello\n"),
        asked: String::new(),
    })
    .await;
    let heard = peer
        .until(|message| {
            matches!(
                message,
                Message::Said {
                    speaker: Speaker::Error,
                    ..
                }
            )
        })
        .await;
    let Some(Message::Said { text, .. }) = heard.last() else {
        unreachable!("just matched")
    };
    assert!(text.contains("not while a turn is running"), "{text}");

    peer.send(Command::Submit {
        line: "/quit".to_owned(),
    })
    .await;
    let (app, ended) = session.ended().await;
    ended.expect("the session failed");
    assert!(
        !app.kernel
            .items()
            .iter()
            .any(|item| item.label.starts_with("notes.md")),
        "a file refused during a turn is not in the context"
    );
}
