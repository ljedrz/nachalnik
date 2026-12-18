//! A client of somebody else's session, over a port.
//!
//! ```console
//! $ kamchatka --serve tcp:127.0.0.1:7878 -m mercury-2
//! ```
//!
//! ```console
//! $ cargo run --example attached -- tcp:127.0.0.1:7878 "what is 2+2"
//! ```
//!
//! It prints a line naming the session it attached to and what that holds, the conversation so
//! far, the answer as it is written, and then the item that answer was recorded as.
//!
//! note: this reaches for [`kamchatka::remote::protocol`], `tokio`, and two of the three plain
//! data types that `protocol` itself names - `Speaker` and `Did`, an enum of seven and an enum of
//! three; the third, `Page`, is two strings in a page this client never opens. It touches no
//! `App`, no wiring and not `remote::Client`. `remote/` says that when something which is not
//! `kamchatka` needs to speak this, `protocol` is what moves, and this is the check on that
//! sentence: `protocol` **and those three**. They are the program's own vocabulary rather than the
//! wire's second copy of it, which is why they are borrowed instead of redeclared.
//!
//! note: a client in another language needs none of that and no Rust at all. The wire is
//! newline-delimited JSON, one object per line:
//!
//! ```text
//! → {"do":"attach","since":null,"session":null,"version":2}
//! ← {"is":"attached","version":2,"session":"…","seq":9,"busy":false,"conversation":[…], …}
//! → {"do":"submit","line":"what is 2+2"}
//! ← {"is":"replied","did":{"asked":1},"page":null,"busy":true}
//! ← {"is":"record","seq":10,"at":1789226532741,"event":{"event":"context.added","id":1, …}}
//! ← {"is":"progress","after":12,"event":{"event":"model.delta","delta":{"text":"4"}}}
//! ← {"is":"busy","busy":false}
//! ```
//!
//! note: it refuses every permission question it is asked, and says so. That is what an unattended
//! client should do - it is the same default `--on-ask` has - and a real one puts the question in
//! front of a person instead.

use std::time::Duration;

use kamchatka::remote::protocol::{self, Address, Command, Message};
use nachalnik::{Delta, Event, Grant};
use tokio::{io::BufReader, net::TcpStream};

/// How long to wait for a session that has said nothing at all.
const PATIENCE: Duration = Duration::from_secs(120);

#[tokio::main]
async fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let address = args.next().ok_or(
        "usage: attached tcp:HOST:PORT [MESSAGE]...\n\
         start a session with `kamchatka --serve tcp:127.0.0.1:7878` first",
    )?;
    let question = args.collect::<Vec<_>>().join(" ");

    let Address::Tcp(host) = protocol::address(&address)? else {
        return Err("this example speaks to a port; `--serve tcp:127.0.0.1:PORT`".to_owned());
    };
    let stream = TcpStream::connect(host)
        .await
        .map_err(|e| format!("could not reach {host}: {e}"))?;
    // Send small frames when written, not after the last one is acknowledged. A port wants this; a
    // socket file does not
    let _ = stream.set_nodelay(true);
    let (read, mut write) = tokio::io::split(stream);
    let mut lines = protocol::Frames::new(BufReader::new(read));

    // a connection says where it stands before it is told anything. `since: None` means "I have
    // nothing", answered with the projection and then every record after it
    protocol::write(
        &mut write,
        &Command::Attach {
            since: None,
            // nothing to name and nothing to resume: this client attaches once and leaves
            session: None,
            version: Some(protocol::VERSION),
            relaying: None,
        },
    )
    .await?;
    // a session that will not take the attach - a protocol version it does not speak, say - says
    // why, and the why is the part worth printing
    let attached = match next(&mut lines).await? {
        Some(Message::Attached(attached)) => attached,
        Some(Message::Failed { about, error }) => {
            return Err(format!("the session refused the attach ({about}): {error}"));
        }
        _ => return Err("the session did not answer an attach with a projection".to_owned()),
    };
    println!(
        "--- {}, {} records, {} items, ~{} tokens{} ---",
        attached.session,
        attached.seq,
        attached.items.len(),
        attached.budget.used(),
        match &attached.model {
            Some(model) => format!(", {}", model.model),
            None => String::new(),
        }
    );
    // note: the conversation comes from here and nowhere else. Records name things rather than
    // carrying them: `context.added` says there is a user message of eleven tokens and not one word
    // of what it says. A client fed nothing but the stream can follow a turn as it arrives, but
    // cannot render what happened before it connected
    for line in &attached.conversation {
        // a line can arrive cut down, where the whole projection was too long for one frame; what
        // it says it lost goes on the end, and an `inspect` of its item is the rest of it
        match (line.clipped, line.item) {
            (Some(gone), Some(id)) => println!(
                "{} {} … [{gone} more bytes; an `inspect` of item {id} has the rest]",
                mark(line.speaker),
                line.text
            ),
            (Some(gone), None) => {
                println!("{} {} … [{gone} more bytes]", mark(line.speaker), line.text)
            }
            (None, _) => println!("{} {}", mark(line.speaker), line.text),
        }
    }
    if question.is_empty() {
        println!("--- nothing to ask, so nothing was asked ---");

        return Ok(());
    }

    // note: open questions are refused here because they never come as records: the stream starts
    // after `seq`, and theirs were written before it. Otherwise the line below would wait behind
    // them for the whole of `PATIENCE`
    for request in &attached.asking {
        println!("? {} wanted {}; refusing", request.tool, request.args);
        protocol::write(
            &mut write,
            &Command::Decide {
                id: request.id,
                grant: Grant::Deny,
                remember: false,
            },
        )
        .await?;
    }

    // Running commands waiting to hear whether they may reach the network are not the kernel's
    // questions and are never records. The session sends the list whenever it changes. Each is
    // refused once because the list comes again with it still in it until the answer lands
    let mut refused = std::collections::BTreeSet::new();
    refuse_reaching(&mut write, &attached.reaching, &mut refused).await?;

    println!("ask: {question}");
    protocol::write(&mut write, &Command::Submit { line: question }).await?;

    // note: `busy` says the turn is over, and it has to be: a turn is a loop over transitions, so
    // `state.changed` reaches `Idle` between two requests of one turn. Every command is answered
    // exactly once; the answer to a `submit` carries `busy`, which is how this knows a turn started
    let mut busy = true;
    let mut records = 0;
    let mut answer = None;
    while busy {
        let Some(message) = next(&mut lines).await? else {
            return Err("the session went away mid-turn".to_owned());
        };
        match message {
            Message::Replied { did, busy: now, .. } => {
                println!("--- the session took it: {did:?} ---");
                busy = now;
            }
            Message::Busy { busy: now, .. } => busy = now,
            // a fragment of a model still writing: unnumbered, best-effort, and gone once past
            Message::Progress {
                event:
                    Event::ModelDelta {
                        delta: Delta::Text(text),
                    },
                ..
            } => {
                // flushed because a model's sentence arriving as written is what this is showing.
                // stdout is line-buffered, so without this the streaming shows up a line at a time
                print!("{text}");
                let _ = std::io::Write::flush(&mut std::io::stdout());
            }
            Message::Record(record) => {
                records += 1;
                match &record.event {
                    Event::ToolRequested { tool, args, .. } => println!("\n⟩ {tool}({args})"),
                    Event::ModelFinished { item, .. } => answer = Some(*item),
                    // refused, and said out loud. An unattended client that allowed things would
                    // decide on somebody's behalf the one thing this program exists not to decide
                    // on their behalf
                    Event::PermissionRequested { request } => {
                        println!("\n? {} wanted {}; refusing", request.tool, request.args);
                        protocol::write(
                            &mut write,
                            &Command::Decide {
                                id: request.id,
                                grant: Grant::Deny,
                                remember: false,
                            },
                        )
                        .await?;
                    }
                    _ => {}
                }
            }
            Message::Reaching { waiting } => {
                refuse_reaching(&mut write, &waiting, &mut refused).await?
            }
            Message::Said { text, .. } => println!("\n· {text}"),
            // a submit refused, or this client replaced by another that attached, is all the answer
            // there will be: no turn is coming to end the wait
            Message::Failed { about, error } if about == "submit" || about == "replaced" => {
                return Err(format!("the session refused the message: {error}"));
            }
            Message::Failed { about, error } => println!("\n· {about}: {error}"),
            _ => {}
        }
    }

    // The whole of what any one item holds is one command away: the other half of records naming
    // things rather than carrying them
    if let Some(item) = answer {
        // the reading of it rather than its text: this prints an item for somebody to look at,
        // which is what `raw` is false for
        protocol::write(
            &mut write,
            &Command::Inspect {
                id: item,
                raw: false,
                version: None,
            },
        )
        .await?;
        match next(&mut lines).await? {
            Some(Message::Item { body, .. }) => {
                // note: the same words twice, on purpose. Above they were fragments of a model
                // still writing, in no log and gone once past. This is the item they were recorded
                // as, which is what a client that missed them would ask for
                println!(
                    "\n--- the turn ended; {records} records arrived, and item {item} is where \
                     those fragments ended up ---"
                );
                println!("{body}");
            }
            // an item that is gone, or one too large for a line, is answered with why
            Some(Message::Failed { about, error }) => println!("\n· {about}: {error}"),
            _ => {}
        }
    }

    // note: nothing ends the session here. Dropping the connection detaches; the session is the
    // serving program's and carries on without this one. That is the invariant the protocol is
    // arranged around. `/quit` as a `submit` is how a client says it meant to end one
    Ok(())
}

/// The one character a line of the conversation is printed under.
///
/// note: a client decides this for itself, which is the reason `Speaker` is on the wire at all. The
/// session hands over who was talking; how it looks is the client's business. This one uses seven
/// characters, and a speaker a newer session names is printed as a note.
fn mark(speaker: kamchatka::app::Speaker) -> &'static str {
    use kamchatka::app::Speaker::*;

    match speaker {
        User => ">",
        Model => " ",
        Reasoning => "~",
        Call => "⟩",
        Result => "<",
        Error => "!",
        _ => "·",
    }
}

/// The next message, or a failure saying none came.
async fn next<R: tokio::io::AsyncRead + Unpin>(
    lines: &mut protocol::Frames<BufReader<R>>,
) -> Result<Option<Message>, String> {
    tokio::time::timeout(PATIENCE, protocol::read(lines))
        .await
        .map_err(|_| format!("the session said nothing for {}s", PATIENCE.as_secs()))?
}

/// Refuses every running command in the list that has not been refused already.
async fn refuse_reaching(
    write: &mut (impl tokio::io::AsyncWrite + Unpin),
    waiting: &[protocol::Reached],
    refused: &mut std::collections::BTreeSet<u64>,
) -> Result<(), String> {
    for reached in waiting.iter().filter(|reached| refused.insert(reached.id)) {
        println!("\n? `{}` reached for the network; refusing", reached.cmd);
        protocol::write(
            write,
            &Command::Reach {
                id: reached.id,
                grant: Grant::Deny,
                remember: false,
            },
        )
        .await?;
    }

    Ok(())
}
