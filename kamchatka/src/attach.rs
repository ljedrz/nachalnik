//! Putting a file in the context: text as text, everything else as bytes.
//!
//! note: one function, reached two ways: `-f` at startup and `/attach` at the prompt. A separate
//! flag and command would make `-f report.pdf` fail with a decoding error, so `-f` takes any file
//! as what it is.
//!
//! It is also where `/download` reads a file to send to a client, since that is the same read with
//! the same dangers: a pipe, a device, a file too large to carry.
//!
//! note: the extension decides, and only for the types listed below. Sniffing content fails: an
//! uncompressed PDF is valid UTF-8 for pages at a time, so it looks like text and the model gets
//! PDF source instead of the document. The table names the media types this program is prepared to
//! claim; guessing one builds a request the model cannot read.

use std::path::Path;

use anyhow::{Context as _, Result, bail};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use nachalnik::{Blob, Block, Content, ContextItem};
use serde_json::json;

/// The most a single attachment may be, on disk.
///
/// note: base64 is a third larger, so this is a little over 21 MB on the wire, past what the
/// endpoints accept. Without the cap, a mistyped path at a video file builds a request nothing will
/// take, spends a minute uploading it, and leaves a session log that cannot be written. Refusing
/// costs a sentence.
pub const MOST: u64 = 16 * 1024 * 1024;

/// What this program is prepared to call a file, by extension.
///
/// note: short, because every entry is a claim that this media type is what an endpoint should be
/// told, and the ones here are the ones the dialects next door carry: pictures and documents
/// everywhere, recordings and films where Google's own API or chat completions is being spoken
/// (chat completions takes a recording only as mp3 or wav). Anything not named here is read as text
/// and refused if it is not, which is right for nearly everything a person points this at: source,
/// markdown, logs, CSV, JSON.
const TYPES: &[(&str, &str)] = &[
    ("pdf", "application/pdf"),
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("mp3", "audio/mpeg"),
    ("wav", "audio/wav"),
    ("ogg", "audio/ogg"),
    ("mp4", "video/mp4"),
];

/// The media type for a path, if this program is prepared to name one.
fn media_type(path: &str) -> Option<&'static str> {
    let extension = Path::new(path).extension()?.to_str()?.to_lowercase();

    TYPES
        .iter()
        .find(|(suffix, _)| *suffix == extension)
        .map(|(_, media_type)| *media_type)
}

/// Reads a file and builds the context item for it - a text reference, or one carrying bytes.
///
/// The item is neither pinned nor given a reason; that is the caller's, because the two callers
/// have different ones to give.
///
/// note: the bytes case is a [`Content::Blocks`] of two rather than a bare [`Content::Blob`],
/// because [`LinearProjector`](nachalnik::LinearProjector) labels a reference by prepending its
/// label to the *text*, so a reference that is not text loses its label on the way out: the model
/// would be handed a document with nothing saying which file it was, in a conversation where the
/// person had just typed the name. Both dialects already carry a sentence beside a payload - the
/// shape of a turn that asks about a screenshot - so the name travels as one.
///
/// note: the payload first and the name after it, the opposite of how a person would caption
/// something, because of a different reader. The context pane shows the **first line** of
/// `to_text()`, so with the path first every attachment's most useful column would repeat the label
/// from two columns over, clipped, and what the payload is would be on a second line nothing
/// displays. Payload first makes that cell `[application/pdf, 292.47kB]` at any terminal width, and
/// costs the model nothing: a document followed by the path it came from reads as a caption.
pub fn attached(path: &str) -> Result<ContextItem> {
    let bytes = contents(path, Act::Attach)?;
    // note: use `name`, not the whole path, because the attachment part of the conventional dialect
    // treats `filename` as a label, not a location on this machine. See `Blob::meta`: nothing in
    // the runtime knows this key
    let name = Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(path);

    built(path, name, bytes, format!("(attached from {path})"))
}

/// What attaching `what`, of `bytes`, is refused with when it is over [`MOST`], whether it came
/// from this machine or from a client.
fn too_large_to_attach(what: &str, bytes: u64) -> anyhow::Error {
    anyhow::anyhow!(
        "{what} is {} MB, and this will not attach anything over {} MB: what goes on the wire is a \
         third larger again, and no endpoint here would take it",
        bytes.div_ceil(1024 * 1024),
        MOST / (1024 * 1024),
    )
}

/// Builds the context item for a file a client sent, as [`attached`] does for one on this machine.
///
/// `name` is what the client called the file and `data` is its contents in standard base64.
///
/// note: the label says the file was uploaded, because the model has a filesystem tool and a label
/// that looks like a path is one it will try to read. The file is not on this machine, and a `read`
/// that fails is a turn spent finding that out. For the same reason only the last part of the name
/// is kept: a client may send a whole path, and it is a path on the client's machine.
///
/// note: the size is checked on the encoded text before it is decoded, so a client sending a
/// hundred megabytes does not get them decoded only to be refused.
pub fn uploaded(name: &str, data: &str) -> Result<ContextItem> {
    let name = upload_name(name);
    let too_large = |bytes: u64| too_large_to_attach(&name, bytes);
    // three bytes to four characters, and a little over for padding and a stray newline
    let encoded = data.len() as u64;
    if encoded / 4 * 3 > MOST + 3 {
        return Err(too_large(encoded / 4 * 3));
    }
    let bytes = STANDARD
        .decode(data.trim())
        .with_context(|| format!("{name} did not arrive as base64"))?;
    if bytes.len() as u64 > MOST {
        return Err(too_large(bytes.len() as u64));
    }
    let label = format!("{name} (uploaded)");
    let caption = format!("(uploaded by a client as {name}; it is not a file on this machine)");

    built(&label, &name, bytes, caption)
}

/// A file on this machine, as `/download` sends it to a client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Download {
    /// The last part of the path, which is what the client saves it as.
    pub name: String,
    /// What the file is, where `/attach` would name a type for it, and `application/octet-stream`
    /// otherwise.
    pub media_type: &'static str,
    /// The contents, in standard base64.
    pub data: String,
    /// How many bytes the file is.
    pub size: usize,
}

/// Reads a file to send to a client, refusing what [`attached`] refuses.
///
/// note: any type, not only those `/attach` names. The client saves bytes; it does not hand them to
/// an endpoint, so a media type nothing here names is no reason to refuse. It goes as
/// `application/octet-stream`, which a browser saves rather than tries to show.
pub fn download(path: &str) -> Result<Download> {
    let bytes = contents(path, Act::Download)?;
    let name = Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("download")
        .to_owned();

    Ok(Download {
        media_type: media_type(&name).unwrap_or("application/octet-stream"),
        data: STANDARD.encode(&bytes),
        size: bytes.len(),
        name,
    })
}

/// The name an uploaded file goes by: the last part of what the client sent, on one line.
///
/// note: a name with nothing left in it is called `upload`, because a label has to say something
/// and the chat line for the item starts with it.
fn upload_name(sent: &str) -> String {
    let last = sent.rsplit(['/', '\\']).next().unwrap_or(sent);
    let name: String = last
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(200)
        .collect();

    match name.trim() {
        "" => "upload".to_owned(),
        name => name.to_owned(),
    }
}

/// The item for a file's bytes: text as text, or the bytes with a caption after them.
///
/// `label` names the item, `name` is what the file is called, which decides its media type and
/// travels with the payload, and `caption` is the sentence that follows the payload.
fn built(label: &str, name: &str, bytes: Vec<u8>, caption: String) -> Result<ContextItem> {
    let Some(media_type) = media_type(name) else {
        // read as text, and the conversion's own error when the file is not text: `TYPES` is the
        // list of things that is not an error for
        let content =
            String::from_utf8(bytes).with_context(|| format!("could not read {label}"))?;

        return Ok(ContextItem::file(label, content));
    };

    let blob = Blob::new(media_type, STANDARD.encode(&bytes)).with_meta(json!({ "name": name }));

    Ok(ContextItem::file(
        label,
        Content::blocks([
            Block::text(Content::Blob(blob.into())),
            Block::text(Content::text(caption)),
        ]),
    ))
}

/// What a file is being read for, which decides what a refusal says.
#[derive(Clone, Copy)]
enum Act {
    Attach,
    Download,
}

/// Returns the whole contents of a file no larger than [`MOST`].
///
/// note: accept only a regular file, including a symlink to one. A pipe, a device, or a file under
/// `/proc` reports a length of zero, so reading it would continue until it ends: a pipe with no
/// writer never ends, and `/dev/zero` would read all of memory. The read runs on the session
/// thread, so no deadline or signal is seen while it waits.
///
/// note: read only up to [`MOST`] rather than trusting the reported length, because a file being
/// written to while this reads it is longer by the end than it was at the start.
///
/// note: opened without blocking and then asked what it is, rather than asked by path and then
/// opened, so a file swapped for a pipe in between is still refused. Opening a pipe with no
/// writer would otherwise wait.
fn contents(path: &str, act: Act) -> Result<Vec<u8>> {
    use std::io::Read as _;
    use std::os::unix::fs::OpenOptionsExt as _;

    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32)
        .open(path)
        .with_context(|| format!("could not read {path}"))?;
    let meta = file
        .metadata()
        .with_context(|| format!("could not read {path}"))?;
    if !meta.is_file() {
        let done = match act {
            Act::Attach => "attached",
            Act::Download => "downloaded",
        };
        bail!(
            "{path} is not a file, and only a file can be {done}: anything else is read until it \
             ends, which a pipe or a device may never do"
        );
    }
    // a read of a regular file is meant to block, and a filesystem may honour the flag for one
    let flags = rustix::fs::fcntl_getfl(&file).with_context(|| format!("could not read {path}"))?;
    rustix::fs::fcntl_setfl(&file, flags - rustix::fs::OFlags::NONBLOCK)
        .with_context(|| format!("could not read {path}"))?;
    let too_large = |size: u64| {
        let (mb, most) = (size.div_ceil(1024 * 1024), MOST / (1024 * 1024));
        match act {
            Act::Attach => too_large_to_attach(path, size),
            Act::Download => anyhow::anyhow!(
                "{path} is {mb} MB, and this will not send anything over {most} MB to a client: \
                 it goes as base64 in one message, which makes it a third larger"
            ),
        }
    };
    if meta.len() > MOST {
        return Err(too_large(meta.len()));
    }

    let mut bytes = Vec::new();
    file.take(MOST + 1)
        .read_to_end(&mut bytes)
        .with_context(|| format!("could not read {path}"))?;
    if bytes.len() as u64 > MOST {
        return Err(too_large(bytes.len() as u64));
    }

    Ok(bytes)
}

/// What an item is carrying, or `None` for one that is only text.
///
/// note: read back off the item rather than returned beside it, so the sentence read cannot
/// describe something other than what was pushed.
///
/// note: the blob's own `Display` (`[application/pdf, 292.47kB]`), not a size formatted here. That
/// notation is what the context pane shows, what a dialect with nowhere to put a payload sends, and
/// what `nachalnik-mcp` answers with; a second format would give one file two sizes on one screen.
pub fn describe(item: &ContextItem) -> Option<String> {
    let blobs = item.content.blobs();

    Some(blobs.first()?.to_string())
}

/// What somebody has to be told about an item they just put in, or `None` for nothing.
///
/// note: an empty file of a type that is not text goes in as asked - what to attach is the person's
/// to decide - and the endpoint refuses the request carrying it, and every request after it while
/// it is in. The refusal is the endpoint's own sentence, `Invalid image data-url` or a bare 502,
/// and names no item, so the consequence and the way out are said here.
///
/// note: a picture that does not start the way its type does is said for the same reason: the
/// endpoint refuses what it cannot read, every request after it as well, and names no item. It is
/// said rather than refused because the type is the person's claim and INVARIANTS.md keeps it
/// theirs; the claim is checked against the few bytes each picture type this program names begins
/// with, and nothing is chosen in its place. A document, a sound or a video is not checked.
pub fn caution(item: &ContextItem) -> Option<String> {
    let blobs = item.content.blobs();
    if let Some(empty) = blobs.iter().find(|blob| blob.byte_len() == 0) {
        return Some(format!(
            "{} is empty, and goes out as {} with nothing in it. Endpoints refuse that, so every \
             request is refused while it is in the context: `/exclude {}` takes it out",
            item.label, empty.media_type, item.id
        ));
    }
    let unlike = blobs
        .iter()
        .find(|blob| starts_as(&blob.media_type, &blob.data) == Some(false))?;

    Some(format!(
        "{} goes out as {} and does not start as one. An endpoint refuses a picture it cannot \
         read, so if it is not one, every request is refused while it is in the context: \
         `/exclude {}` takes it out",
        item.label, unlike.media_type, item.id
    ))
}

/// Whether a picture's base64 bytes start the way its type's do; `None` for a type this does not
/// know the start of.
///
/// note: read off the base64 rather than decoded, since a signature of a few bytes is a few fixed
/// characters there. A WebP file is `RIFF`, four bytes of size and then `WEBP`, so the characters
/// the size lands in are passed over.
fn starts_as(media_type: &str, data: &str) -> Option<bool> {
    let at = |range: std::ops::Range<usize>, said: &str| data.get(range) == Some(said);
    Some(match media_type {
        "image/png" => at(0..11, "iVBORw0KGgo"),
        "image/jpeg" => at(0..4, "/9j/"),
        "image/gif" => at(0..6, "R0lGOD"),
        "image/webp" => at(0..4, "UklG") && at(11..16, "XRUJQ"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use nachalnik::{Content, ContextItem};

    use super::{MOST, caution, download, upload_name, uploaded};

    /// A picture whose bytes do not start as its type does is said with the `/exclude` that takes
    /// it out; one that does is said nothing about.
    ///
    /// note: the endpoint refuses a picture it cannot read, and every request after it while it is
    /// in, with a sentence that names no item. Each start below is the real format's; a WebP's has
    /// a size between `RIFF` and `WEBP` that differs from file to file.
    #[test]
    fn a_picture_that_does_not_start_as_one_is_said() {
        let item = |media_type: &str, bytes: &[u8]| {
            ContextItem::file(
                "shot",
                Content::blob(media_type.to_owned(), STANDARD.encode(bytes)),
            )
        };

        for (media_type, start) in [
            ("image/png", &b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"[..]),
            ("image/jpeg", &b"\xff\xd8\xff\xe0\0\x10JFIF"[..]),
            ("image/gif", &b"GIF89a\x01\0\x01\0"[..]),
            ("image/webp", &b"RIFF\x24\x01\0\0WEBPVP8 "[..]),
            ("image/webp", &b"RIFF\xff\xff\xff\x7fWEBPVP8L"[..]),
        ] {
            assert_eq!(
                caution(&item(media_type, start)),
                None,
                "{media_type} that is one"
            );
            let said = caution(&item(media_type, b"this is a text file, really"))
                .unwrap_or_else(|| panic!("{media_type} that is text was said nothing about"));
            assert!(
                said.contains(&format!(
                    "goes out as {media_type} and does not start as one"
                )) && said.contains("`/exclude "),
                "{said}"
            );
        }

        // a RIFF container that is not a WebP (here an AVI) opens with the same four bytes, and is
        // still said about: `WEBP` after the size is what makes it one
        let avi = caution(&item("image/webp", b"RIFF\x24\x01\0\0AVI LIST"))
            .expect("a RIFF that is not a WebP was said nothing about");
        assert!(
            avi.contains("goes out as image/webp and does not start as one"),
            "{avi}"
        );

        // a type it knows no start of is the person's claim, and nothing is said
        assert_eq!(caution(&item("application/pdf", b"not a pdf")), None);
    }

    /// An uploaded file goes by the last part of the name it was sent with, on one line, and by
    /// something even when that is empty.
    #[test]
    fn an_upload_goes_by_the_last_part_of_its_name() {
        assert_eq!(upload_name("/home/somebody/notes.md"), "notes.md");
        assert_eq!(upload_name(r"C:\Users\somebody\shot.png"), "shot.png");
        assert_eq!(upload_name("two\nlines.txt"), "two lines.txt");
        assert_eq!(upload_name("dir/"), "upload");
        assert_eq!(upload_name("   "), "upload");
    }

    /// An upload larger than an attachment may be is refused before it is decoded; one exactly
    /// that large is taken.
    #[test]
    fn an_upload_is_refused_over_the_most_an_attachment_may_be() {
        let most = usize::try_from(MOST).expect("it fits");
        let exact = STANDARD.encode(vec![0u8; most]);
        let taken = uploaded("big.png", &exact).expect("a file exactly at the limit is attached");
        assert_eq!(*taken.content.blobs()[0].data, *exact);

        let over = STANDARD.encode(vec![0u8; most + 3]);
        let refused = uploaded("big.png", &over).expect_err("a file over the limit is refused");
        assert!(
            refused.to_string().contains("big.png is 17 MB")
                && refused.to_string().contains("over 16 MB"),
            "{refused}"
        );

        // before it is decoded: text that is not base64 at all is refused for its size, which only
        // a check on the encoded length can do
        let unread = "!".repeat(over.len());
        let refused = uploaded("big.png", &unread).expect_err("a file over the limit is refused");
        assert!(refused.to_string().contains("over 16 MB"), "{refused}");
    }

    /// A download goes by the last part of its path, as bytes in base64, with a media type where
    /// one is named and `application/octet-stream` where none is; a directory and a file over the
    /// limit are refused, and say it is a download that was refused.
    #[test]
    fn a_download_is_any_file_up_to_the_most_an_attachment_may_be() {
        let dir = std::env::temp_dir().join(format!("kamchatka-download-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch directory");

        let bytes = [0x00, 0xff, 0x80, b'\n'];
        for (name, media_type) in [
            ("plot.png", "image/png"),
            ("data.parquet", "application/octet-stream"),
        ] {
            let path = dir.join(name);
            std::fs::write(&path, bytes).expect("written");
            let sent = download(path.to_str().expect("a path")).expect("a file is sent");
            assert_eq!(sent.name, name);
            assert_eq!(sent.media_type, media_type);
            assert_eq!(STANDARD.decode(&sent.data).expect("base64"), bytes);
            assert_eq!(sent.size, bytes.len());
        }

        let refused = download(dir.to_str().expect("a path")).expect_err("a directory");
        assert!(
            refused
                .to_string()
                .contains("only a file can be downloaded"),
            "{refused}"
        );

        // sparse, so this costs no disk
        let big = dir.join("big.bin");
        std::fs::File::create(&big)
            .and_then(|file| file.set_len(MOST + 1))
            .expect("a large file");
        let refused = download(big.to_str().expect("a path")).expect_err("over the limit");
        assert!(
            refused
                .to_string()
                .contains("is 17 MB, and this will not send anything over 16 MB"),
            "{refused}"
        );

        let _ = std::fs::remove_dir_all(dir);
    }
}
