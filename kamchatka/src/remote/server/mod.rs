//! The third loop: a session with a socket in front of it.
//!
//! The loop in `main.rs` draws a frame and waits for a key, the one in `headless.rs` waits for a
//! line, and this one waits for its client - one at a time - to say something. Everything between
//! the three is the same [`App`]: `submit` takes the line somebody would have typed, `decide`
//! answers the question a tool is waiting on, `on_event` takes what the kernel says back, and the
//! session, the tools, the policy and the trace are where they always were.
//!
//! note: a connection needs much less from this loop than it looks. Every connection holds a
//! [`Kernel`](nachalnik::Kernel) of its own and reads the session log directly - which is why it is
//! `connection.rs`, and holds no `App` - so only the commands that need `&mut App` come through the
//! channel: a projection, a line, an interrupt, a decision, a move, an edit, an earlier version of
//! an item; `apply` says which one does not. There is no outbound queue per client in here, for the
//! reason [`crate::remote`] gives, and a slow client costs one socket buffer.
//!
//! note: **one client at a time**, and the newest one wins. A connection that attaches takes the
//! session, and whichever had it is told it was replaced and let go of - see `Serving::seated`.
//! Several clients driving one agent is a conversation nobody has designed: every one of them may
//! submit, interrupt and answer questions, and each would be steering the others' turns. The newest
//! rather than the first, because the ordinary second connection is the *same* client coming back -
//! a laptop that changed access points, a browser tab reconnecting - while the server still holds
//! its old one half-open, which keepalive takes minutes to notice. Refused, that client would be
//! locked out of its own session for longer than it retries.

use std::{collections::HashMap, sync::Arc, time::Duration};

use nachalnik::Event;
use tokio::{
    sync::{Notify, broadcast, mpsc, oneshot},
    task::JoinSet,
    time::MissedTickBehavior,
};

use crate::{
    app::{App, NOTICES, Outcome, Overlay, Search, Speaker},
    remote::protocol::{
        self, Address, Attached, Command, Judged, Line, Listed, Message, Printed, Proposal,
        Sandboxing, Stanced, Tracing, Unjudged,
    },
};

mod connection;

use connection::serve;

/// How many of the program's own lines a client may fall behind before it starts losing them.
///
/// note: smaller than the kernel's event queue, because a note is not a stream. What goes through
/// here is what a command answered, what the runtime said about a turn, and an error - a handful
/// per turn against a thousand fragments - so a client this far behind has not been reading for a
/// very long time.
const VOICE: usize = 256;

/// How long an ended session waits for its connections to write what they still owe.
///
/// note: a bound rather than waiting for all of them, because one client may stop reading, and
/// waiting for all of them would mean a process that never exits. What they owe is the answer to
/// the last command and `session.finished`, which is a few hundred bytes.
const PARTING: Duration = Duration::from_secs(2);

/// How long the listener is left alone after a connection failed to arrive.
///
/// note: the usual failure is this process out of file descriptors, and the listener stays readable
/// while the unaccepted connection waits in the backlog. A loop that asked again at once would fail
/// again at once and say so every time.
pub(crate) const RESTING: Duration = Duration::from_secs(1);

/// A session, and the socket somebody reaches it on.
pub struct Server {
    listener: Listener,
    /// Where the socket file is, when this process made it and must take it away again.
    ///
    /// note: with the device and inode from the bind, because the path is only a name. A file
    /// removed by hand and bound again by another session is that session's socket.
    unlink: Option<(std::path::PathBuf, u64, u64)>,
    /// The port, when it is one, closed to this process's confined commands while it is served.
    closed: Option<u16>,
    /// When to try again after a connection last failed to arrive; `None` once they have been
    /// arriving for a while. See [`Server::arrived`].
    ///
    /// note: behind a lock because [`Server::arrived`] takes `&self` in a `select!` branch, and a
    /// future holding a `Cell` would not be `Send`.
    resting: std::sync::Mutex<Option<tokio::time::Instant>>,
    /// Why [`Server::run`] stopped before somebody said `/quit`, if a signal was the reason; see
    /// [`Server::stopped`].
    stopped: Option<crate::headless::Stop>,
    /// `SIGTERM` and `SIGHUP`, subscribed before the socket exists; see [`Server::terminated`].
    ///
    /// note: behind a lock for the same reason as `resting`. Made in [`Server::bind`] rather than
    /// [`Server::run`], because the socket appearing is what says a session is there to be reached.
    /// A signal sent between the two once ended the process with status `SIGTERM` rather than
    /// `143`, and left a socket file that every later `--serve` refuses.
    terminations: tokio::sync::Mutex<crate::stopping::Terminated>,
    /// `ctrl+c`, subscribed before the socket exists for the reason `terminations` is, and taken by
    /// [`Server::run`] for as long as it runs.
    ///
    /// note: when it was subscribed in `run`, a press between the socket appearing and the loop
    /// starting met the default action, and the process died of `SIGINT` with no record written.
    presses: Option<crate::stopping::Stopping>,
    /// Where a client in this process reaches the session, by the address it is listed under; see
    /// [`door`].
    local: Option<(String, tokio::sync::Mutex<Arriving>)>,
}

/// The connections from clients in this process, as they arrive.
type Arriving = tokio::sync::mpsc::UnboundedReceiver<tokio::io::DuplexStream>;

/// How much a connection from a client in this process holds in each direction before the writer
/// waits for the reader, as a socket's buffer does.
pub(crate) const LOCAL_BUFFER: usize = 64 * 1024;

/// The sessions served from this process, by their address, each with the way in for a client in
/// this process.
///
/// note: the web page's relay is such a client, and it is why there is a way in that is not the
/// socket. Below Linux 7.1 a confined command's connection to a unix socket is made by sandlock's
/// supervisor, in this process, so on the socket a command looks like this process - see
/// [`crate::sandbox::from_a_command`] - and a client here that came through the socket would look
/// like a command.
#[allow(clippy::type_complexity)]
static DOORS: std::sync::Mutex<
    Vec<(
        String,
        tokio::sync::mpsc::UnboundedSender<tokio::io::DuplexStream>,
    )>,
> = std::sync::Mutex::new(Vec::new());

/// The way in to the session served from this process at `address`, if there is one.
pub(crate) fn door(
    address: &str,
) -> Option<tokio::sync::mpsc::UnboundedSender<tokio::io::DuplexStream>> {
    DOORS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|(at, _)| at == address)
        .map(|(_, door)| door.clone())
}

/// Whichever kind of socket this is listening on.
enum Listener {
    Unix(tokio::net::UnixListener),
    Tcp(tokio::net::TcpListener),
}

/// What the session loop says back about one command.
///
/// note: an attach has more than the answer. A subscription to the program's own voice must
/// accompany the projection it goes with, and the session loop is the only place both can happen
/// with nothing in between - see the note on `Attached::seq`, which makes the same argument about
/// the records.
struct Answered {
    /// The message that answers it, where it has one; `None` means the records will carry it.
    message: Option<Message>,
    /// The program's own voice, from this moment on.
    voice: Option<Voice>,
    /// How many messages the voice had said when this was answered; see [`Voice`].
    spoken: u64,
    /// What goes to this client alone, ahead of the answer: where the session stands on what the
    /// voice says only when it changes, for a resume, and the text of a `/copy` it asked for.
    ///
    /// note: a resume is answered with no projection, and the model and the questions a running
    /// command is waiting on are not recorded. A client that was away when either changed would
    /// otherwise keep showing the old one, and answer a network question it never heard of with a
    /// `y` that went to the model as a message. Taken with the subscription, for its reason.
    standing: Vec<Message>,
}

/// A subscription to the program's own voice that counts what it has been handed.
///
/// note: the count is what puts a command's answer in its place among what the voice says. The
/// answer travels on a channel of its own and carries `busy`, and a client whose input has closed
/// leaves on `busy: false`. Written ahead of what the voice said before it, an older `busy: false`
/// overruled the answer's `busy: true`; written after what the voice said since, the answer's
/// `busy: true` overruled the `busy: false` that ended the turn, and the client never left. So the
/// session counts what it says, an answer carries the count, and a connection writes what the
/// voice said up to that count before the answer and nothing after it.
pub(super) struct Voice {
    /// The subscription.
    heard: broadcast::Receiver<Arc<Message>>,
    /// How many messages the voice had said before the next one this hands over.
    at: u64,
}

impl Voice {
    /// A subscription taken when the voice had said `at` messages.
    pub(super) fn new(heard: broadcast::Receiver<Arc<Message>>, at: u64) -> Self {
        Self { heard, at }
    }

    /// The next message, waiting for it.
    pub(super) async fn recv(&mut self) -> Result<Arc<Message>, broadcast::error::RecvError> {
        let next = self.heard.recv().await;
        match &next {
            Ok(_) => self.at += 1,
            Err(broadcast::error::RecvError::Lagged(missed)) => self.at += missed,
            Err(broadcast::error::RecvError::Closed) => {}
        }

        next
    }

    /// The next message said before the voice had said `before`, without waiting; `None` once
    /// there is no such message.
    pub(super) fn before(
        &mut self,
        before: u64,
    ) -> Option<Result<Arc<Message>, broadcast::error::TryRecvError>> {
        if self.at >= before {
            return None;
        }
        let next = self.heard.try_recv();
        match &next {
            Ok(_) => self.at += 1,
            Err(broadcast::error::TryRecvError::Lagged(missed)) => self.at += missed,
            // note: nothing waiting can only be a session that has ended, because whatever it said
            // before an answer was sent before the answer was
            Err(_) => return None,
        }

        Some(next)
    }
}

/// One thing a client has asked for, waiting for the loop that owns the [`App`] to do it.
///
/// note: opaque because of the shape of the seam. A `select!` branch may borrow the receiver or the
/// `App` but not both, so waiting and doing are two calls - [`Serving::asked`] and
/// [`Serving::answer`] - and this is what passes between them.
pub struct Asked(FromClient);

/// A connection that has just arrived and has not been taken on yet.
///
/// note: [`Server::arrived`] borrows the listener and [`Serving::attend`] borrows the `App`, so
/// this sits between those two calls.
pub struct Arrived(super::Connection);

/// Where a client came from, for the trace.
struct Origin {
    /// What this end of the connection saw.
    seen: Option<Seen>,
    /// The browser's address, where the client is this process's own `--web` relay and said it.
    relaying: Option<String>,
}

/// The other end of a connection, as this end sees it.
#[derive(Clone, Copy)]
enum Seen {
    /// An address and port.
    Tcp(std::net::SocketAddr),
    /// The process at the other end of a unix socket.
    Unix(u32),
    /// A client in this process, which reaches the session without a socket; see [`door`].
    Local,
}

/// What reaches the session loop from a connection.
enum FromClient {
    /// It asked for something that needs the session itself.
    Asked {
        /// Which connection.
        client: u64,
        /// What it asked for.
        command: Command,
        /// Where the answer goes.
        answer: oneshot::Sender<Answered>,
    },
    /// It has gone.
    Left {
        /// Which connection.
        client: u64,
    },
    /// It fell behind the session's own lines and wants the state they carry said again.
    ///
    /// note: `Busy`, `Model` and `Reaching` are said only when they change, so a client that missed
    /// one is told how many lines it missed and nothing would say it again - a piped `--connect`
    /// waiting for a `busy: false` that went past, or a network question it never saw. What a
    /// resume is given, the connection is given again; see `connection::serve`.
    Standing {
        /// Where the state goes.
        answer: oneshot::Sender<Vec<Message>>,
    },
}

impl Server {
    /// Listens where the address says, and refuses where listening would be a mistake.
    ///
    /// note: there is no authentication in this protocol, by decision - see the module note in
    /// [`super`] - so where it listens is the whole boundary. A unix socket's file permissions are
    /// that boundary; a loopback port is the machine. Binding anywhere else hands the `shell` tool
    /// to whoever finds the port, so it is refused here.
    pub async fn bind(address: &str) -> Result<Self, String> {
        let terminations = crate::stopping::Terminated::new()
            .map_err(|e| format!("could not listen for a request to end: {e}"))?;
        let presses = crate::stopping::Stopping::new()
            .map_err(|e| format!("could not listen for ctrl+c: {e}"))?;
        let mut server = match protocol::address(address)? {
            Address::Unix(path) => Self::unix(path, terminations).await,
            Address::Tcp(host) => Self::tcp(host, terminations).await,
        }?;
        server.presses = Some(presses);
        let (door, arriving) = tokio::sync::mpsc::unbounded_channel();
        let address = server.address();
        DOORS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((address.clone(), door));
        server.local = Some((address, tokio::sync::Mutex::new(arriving)));

        Ok(server)
    }

    /// A socket file, made `0600` the moment it exists.
    ///
    /// note: a stale file is refused rather than removed. Unlinking whatever is in the way is
    /// convenient, and it is how one session silently takes another's socket away from every client
    /// attached to it, so instead a sentence names the path, and whoever knows nothing is using it
    /// removes it themselves.
    ///
    /// note: the sentence says which of the two it found, because they want opposite things done
    /// about them and the refusal is all anybody has to go on. `Drop` is the only thing that takes
    /// the file away, so a `SIGKILL` leaves a path every later `--serve` refuses for ever, and
    /// connecting to it distinguishes "a session is using this" from "nothing is" without taking
    /// anything away from anybody.
    ///
    /// note: a third refusal is for a path holding something that is not a socket at all. A
    /// mistyped `--serve` may name a file somebody cares about, and the two sentences above would
    /// call a regular file a socket left by a killed session and tell whoever read it to remove it,
    /// so what is actually there is said instead, and only a socket is offered as one.
    async fn unix(path: &str, terminations: crate::stopping::Terminated) -> Result<Self, String> {
        use std::os::unix::fs::{FileTypeExt as _, MetadataExt as _, PermissionsExt as _};

        let path = std::path::PathBuf::from(path);
        // note: `symlink_metadata` is used instead of `exists`, which follows links and sees
        // nothing where a link points nowhere - that case reached bind and returned
        // `Address already in use`. A link at this path is named as a link and refused rather than
        // followed. `Drop` removes the file by the device and inode the bind made; for a link that
        // is the link's, never the socket's, so a session served through a link would leave the
        // socket behind for every later `--serve` to refuse. The address a session is served on is
        // its own path.
        if let Ok(there) = std::fs::symlink_metadata(&path) {
            let what = match there.file_type() {
                socket if socket.is_socket() => None,
                kind if kind.is_dir() => Some("a directory"),
                kind if kind.is_symlink() => Some("a link"),
                _ => Some("a file"),
            };
            if let Some(what) = what {
                return Err(format!(
                    "there is {what} at {}, and it is not a socket; a socket file is what \
                     `--serve` makes, and nothing here would take this away",
                    path.display()
                ));
            }

            return Err(match tokio::net::UnixStream::connect(&path).await {
                Ok(_) => format!(
                    "there is a session listening at {}; attach to it with \
                     `--connect unix:{}`",
                    path.display(),
                    path.display()
                ),
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => format!(
                    "there is a socket file at {} that nothing is listening on, left behind by a \
                     session that was killed; remove it and try again",
                    path.display()
                ),
                // a socket another account owns refuses the connect whether or not a session is
                // behind it, so this one is no grounds for telling anybody to remove it
                Err(e) => format!(
                    "there is a socket file at {}, and connecting to it to see whether a session \
                     is listening failed: {e}",
                    path.display()
                ),
            });
        }
        // note: this check runs after the refusals above because they matter more to whoever reads
        // them. A mistyped `--serve` over somebody's own file must be answered as a file, whatever
        // the path length; saying it is too long sends them looking for a shorter directory while
        // the file they nearly deleted sits there still. This check covers a path with nothing at
        // it, the only case where length is the whole answer
        if let Some(bytes) = protocol::overlong_path(&path.to_string_lossy()) {
            return Err(format!(
                "a socket file cannot be named by {bytes} bytes, and this one is; a `unix:` path \
                 can be at most {} bytes - put it under `$XDG_RUNTIME_DIR` or in `/tmp`, or \
                 serve on `--serve tcp:127.0.0.1:PORT`",
                protocol::MAX_PATH
            ));
        }
        let listener = tokio::net::UnixListener::bind(&path)
            .map_err(|e| format!("could not listen at {}: {e}", path.display()))?;
        // note: after the bind; the bind creates the file under the umask, so there is nowhere
        // earlier. The window is one syscall wide, and the directory the socket is in closes it
        // properly, which is why the refusal names the path rather than quietly taking it over.
        //
        // A socket that cannot be made private is removed here rather than left to be refused as
        // stale next time. The listener is dropped on the way out without the `Drop` that would
        // remove it
        if let Err(e) = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)) {
            return Err(not_private(&path, &e));
        }
        let made = std::fs::symlink_metadata(&path)
            .map(|meta| (meta.dev(), meta.ino()))
            .map_err(|e| format!("could not read {} back: {e}", path.display()))?;

        Ok(Self {
            listener: Listener::Unix(listener),
            unlink: Some((path, made.0, made.1)),
            closed: None,
            resting: std::sync::Mutex::new(None),
            stopped: None,
            terminations: tokio::sync::Mutex::new(terminations),
            presses: None,
            local: None,
        })
    }

    /// A port, and only ever a loopback one.
    async fn tcp(host: &str, terminations: crate::stopping::Terminated) -> Result<Self, String> {
        let address = tokio::net::lookup_host(host)
            .await
            .map_err(|e| format!("`{host}` is nowhere: {e}"))?
            .next()
            .ok_or_else(|| format!("`{host}` is nowhere"))?;
        // note: canonical first, since `is_loopback` is true of no IPv4-mapped address, and
        // `[::ffff:127.0.0.1]` is the loopback interface spelled the way an IPv6 socket names it
        if !address.ip().to_canonical().is_loopback() {
            return Err(format!(
                "{address} is not a loopback address, and this protocol carries no \
                 authentication: whatever reaches the port runs the `shell` tool as you. Listen on \
                 `tcp:127.0.0.1:PORT` or on `unix:PATH`, and reach it from elsewhere through \
                 something that does authenticate - `ssh -L` is the usual one"
            ));
        }
        let listener = tokio::net::TcpListener::bind(address)
            .await
            .map_err(|e| format!("could not listen on {address}: {e}"))?;
        // note: closed to every command this process confines from here on, since a client answers
        // permission questions. Only the port can be refused this way: a loopback connection
        // carries no pid, so a command allowed the network would otherwise be a client like any
        // other. See `Sandbox::closed`
        let port = listener
            .local_addr()
            .map_err(|e| format!("could not read back where {address} is: {e}"))?
            .port();
        crate::sandbox::serving_on(port);

        Ok(Self {
            listener: Listener::Tcp(listener),
            unlink: None,
            closed: Some(port),
            resting: std::sync::Mutex::new(None),
            stopped: None,
            terminations: tokio::sync::Mutex::new(terminations),
            presses: None,
            local: None,
        })
    }

    /// Where it is listening, in the spelling a client would type.
    ///
    /// note: asked of the socket rather than remembered from the address, because `tcp:127.0.0.1:0`
    /// is a reasonable thing to ask for and only the socket knows which port it got.
    pub fn address(&self) -> String {
        match &self.listener {
            Listener::Unix(listener) => listener
                .local_addr()
                .ok()
                .and_then(|at| {
                    at.as_pathname()
                        .map(|path| format!("unix:{}", path.display()))
                })
                .unwrap_or_else(|| "unix:?".to_owned()),
            Listener::Tcp(listener) => listener
                .local_addr()
                .map(|at| format!("tcp:{at}"))
                .unwrap_or_else(|_| "tcp:?".to_owned()),
        }
    }

    /// Waits for the next connection, for a loop to hand to [`Serving::attend`].
    ///
    /// note: `arrived` and `attend` are the pair a loop that is not [`Server::run`] needs. They are
    /// two calls because a `select!` branch may borrow the listener or the `App` and not both.
    ///
    /// note: a failure is handed back once; every later one in the same run is waited out quietly,
    /// `RESTING` apart. Both loops say what this hands back to everybody attached, so out of file
    /// descriptors it would otherwise be a line to each of them for every turn of the loop until
    /// somebody closed something.
    ///
    /// note: a run ends once a whole `RESTING` has gone by past the retry without another failure,
    /// not when one connection arrives. Descriptors come back one at a time as the tasks holding
    /// them read to the end, so the first connection taken on the way out of a shortage is often
    /// followed by another failure; ending the run there would say it twice.
    pub async fn arrived(&self) -> std::io::Result<Arrived> {
        loop {
            let resting = *self.resting.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(until) = resting {
                tokio::time::sleep_until(until).await;
            }
            let accepted = self.accept().await;
            let mut resting = self.resting.lock().unwrap_or_else(|e| e.into_inner());
            let now = tokio::time::Instant::now();
            let over = run_is_over(*resting, now);
            match accepted {
                Ok(connection) => {
                    if over {
                        *resting = None;
                    }

                    return Ok(Arrived(connection));
                }
                Err(e) => {
                    *resting = Some(now + RESTING);
                    if over {
                        return Err(std::io::Error::new(
                            e.kind(),
                            format!(
                                "{e}; waiting a moment between attempts from here on, and saying \
                                 nothing more until they have stopped failing"
                            ),
                        ));
                    }
                }
            }
        }
    }

    /// Takes whatever connected next.
    ///
    /// note: a port gets the two options a socket file has no use for; see [`super::tuned`]. It is
    /// done here rather than on the listener because neither option is inherited: they are
    /// properties of a connection, so every accepted one has to be told.
    async fn accept(&self) -> std::io::Result<super::Connection> {
        let local = async {
            match &self.local {
                Some((_, arriving)) => arriving.lock().await.recv().await,
                None => std::future::pending().await,
            }
        };
        let listening = async { self.listen().await };
        tokio::select! {
            Some(connection) = local => Ok(super::Connection::Local(connection)),
            accepted = listening => accepted,
        }
    }

    /// Takes whatever connected next on the socket.
    async fn listen(&self) -> std::io::Result<super::Connection> {
        match &self.listener {
            Listener::Unix(listener) => listener
                .accept()
                .await
                .map(|(it, _)| super::Connection::Unix(it)),
            Listener::Tcp(listener) => listener.accept().await.map(|(it, _)| {
                super::tuned(&it);

                super::Connection::Tcp(it)
            }),
        }
    }

    /// Why the last [`Server::run`] stopped, when the reason was a signal rather than somebody's
    /// `/quit`: `ctrl+c`, `SIGHUP` or `SIGTERM`, the first to arrive.
    ///
    /// note: the program's exit status is made of it, as of [`crate::headless::Headless::stopped`]
    /// for a headless run. A served session ended by `SIGTERM` once left with `0`, which a script
    /// or service manager reads as finished rather than stopped.
    pub fn stopped(&self) -> Option<crate::headless::Stop> {
        self.stopped
    }

    /// Waits for the next `SIGTERM` or `SIGHUP`, from the moment this was bound; cancel-safe, as
    /// [`crate::stopping::Terminated::which_arrived`] is.
    ///
    /// note: for a loop that serves this session with a screen as well, which must read these
    /// rather than subscribe again: a signal that arrives before a subscription is made reaches
    /// only the ones already made, so a separate loop would wait for it for ever.
    pub async fn terminated(&self) -> crate::stopping::Ending {
        self.terminations.lock().await.which_arrived().await
    }

    /// Serves the session until stopped, and returns when nothing is left in flight.
    ///
    /// note: it does not stop when the last client leaves: a session belongs to the host, not to
    /// whoever is looking at it. A turn continues with nobody attached, a question waits for
    /// someone to answer it, and a client can reattach an hour later to the same session.
    pub async fn run(
        &mut self,
        app: &mut App,
        events: &mut broadcast::Receiver<Event>,
        finished: &mut mpsc::UnboundedReceiver<Outcome>,
    ) -> Result<(), String> {
        // note: `App::keys` is not set here. It says whether whoever asked has keys to press; a
        // client never does, so `apply` settles it per command. A session can be drawn and served
        // at once, and the two audiences want different answers from one `/help`. A loop with no
        // screen leaves the flag alone; nothing local asks it
        let mut serving = Serving::new(app);
        let mut stopping = false;
        // what wakes the loop for a running command's question, which is not a kernel event; `pump`
        // at the top tells the clients
        let mut reaching = app.policy.reaching().subscribe();
        let mut failed = None;
        // subscribed once, in `bind`, because a second press while the first is being handled means
        // leave; see `crate::stopping`. A second `run` after the first took it back gets it again,
        // and only one that failed before then subscribes anew
        let mut presses = match self.presses.take() {
            Some(presses) => presses,
            None => crate::stopping::Stopping::new()
                .map_err(|e| format!("could not listen for ctrl+c: {e}"))?,
        };

        // set by whichever branch found a reason to stop, because one branch is nested inside a
        // second `select!` and a `break` there would end the wrong loop
        let mut leaving = false;
        // what a provider says while it waits, which no event carries; `pump` hands it on
        let mut notices = tokio::time::interval(NOTICES);
        notices.set_missed_tick_behavior(MissedTickBehavior::Delay);

        loop {
            released(app, Some(&mut serving)).await;
            // a second `ctrl+c` or a closed stream leaves at once; a `/quit` waits for the turn
            if app.leaving() && !leaving {
                // a turn still running is the last turn, so its outcome replaces an earlier one's
                // whichever way it went
                let running = app.busy;
                let waited = app.wait_for_turn(events, finished, |_| {}).await;
                if running {
                    failed = waited;
                }
                break;
            }
            if leaving {
                break;
            }
            // a first `ctrl+c` after the turn has stopped waits for `/model` or `/endpoint` to
            // finish settling, as `/quit` does. Its change is a record, so a session ended under it
            // changed model after it had finished
            if stopping && !app.busy {
                failed = app.wait_for_turn(events, finished, |_| {}).await.or(failed);
                break;
            }

            tokio::select! {
                incoming = self.arrived() => apply_arrival(&mut serving, app, incoming),
                Some(ask) = serving.asked() => {
                    leaving |= !serving.answered(app, ask, events).await;
                },
                event = events.recv() => leaving |= !apply_event(app, event),
                () = presses.pressed() => {
                    self.stopped.get_or_insert(crate::headless::Stop::Interrupted);
                    leaving |= apply_press(app, &mut stopping);
                }
                // taken as `/quit`: the turn is stopped and waited for above
                ending = self.terminated() => {
                    app.quit = true;
                    self.stopped.get_or_insert(match ending {
                        crate::stopping::Ending::HungUp => crate::headless::Stop::HungUp,
                        _ => crate::headless::Stop::Terminated,
                    });
                }
                Some(outcome) = finished.recv() => {
                    match &outcome {
                        Outcome::Failed(e) => failed = Some(e.clone()),
                        // a command coming back says nothing about how the last turn went
                        Outcome::Returned(_) => {}
                        _ => failed = None,
                    }
                    apply_outcome(app, events, outcome);
                }
                Ok(()) = reaching.changed() => {}
                // note: while a turn runs, for the reason `headless.rs` gives
                _ = notices.tick(), if app.busy => {
                    app.take_notices();
                }
            }
        }

        // what never went in, said to whoever is still attached; see `App::unsent`
        app.unsent();
        // note: the session is ended here rather than by the caller, because `session.finished` is
        // a record like any other; a caller that ended it after this returned would have written
        // every record but the last one
        app.kernel.finish();
        serving.last(app).await;
        self.presses = Some(presses);

        match failed {
            Some(_) => Err("the last turn failed".to_owned()),
            None => Ok(()),
        }
    }
}

/// Whether a run of failed arrivals is over by `now`, given when the listener was next to be tried
/// after the last of them; see [`Server::arrived`].
pub(crate) fn run_is_over(
    resting: Option<tokio::time::Instant>,
    now: tokio::time::Instant,
) -> bool {
    resting.is_none_or(|until| now >= until + RESTING)
}

/// Says what the session has said, then delivers the lines that waited for a command still in
/// flight (the desk's and the clients') once it has come back or been stopped. Returns `true` when
/// there were any. See `App::in_flight`.
///
/// note: the pump comes first so a client hears what the command came back with before the lines
/// after it, and nothing is heard out of order. A loop with nobody attached still hands the lines
/// in.
pub async fn released(app: &mut App, mut serving: Option<&mut Serving>) -> bool {
    if let Some(serving) = serving.as_deref_mut() {
        serving.pump(app);
    }
    if !app.release().await {
        return false;
    }
    if let Some(serving) = serving {
        serving.pump(app);
    }

    true
}

/// Takes on a connection, or says why there is not one; one branch of both loops that serve a
/// session.
///
/// note: functions rather than bodies in the loops because two loops serve - [`Server::run`] and
/// the terminal's own - and because the events have a second caller in the drain that catches up
/// after a command held the `App`.
pub fn apply_arrival(serving: &mut Serving, app: &mut App, incoming: std::io::Result<Arrived>) {
    match incoming {
        Ok(arrived) => serving.attend(app, arrived),
        // one connection failing to arrive is not a reason to end a session that may have a turn
        // running in it
        Err(e) => app.say(Speaker::Note, format!("a client could not connect: {e}")),
    }
}

/// Takes in one thing the kernel said; `false` when the stream has ended and the session with it.
///
/// note: what lagged is said rather than recovered. The stream keeps `App` up to date - the screen
/// and the projections handed to clients - and the session log keeps everything: clients read it,
/// `/save` writes it, and it drops nothing.
pub fn apply_event(app: &mut App, event: Result<Event, broadcast::error::RecvError>) -> bool {
    match event {
        Ok(event) => app.on_event(event),
        Err(broadcast::error::RecvError::Lagged(missed)) => app.missed(missed),
        Err(broadcast::error::RecvError::Closed) => return false,
    }

    true
}

/// Takes in the end of a turn, or a command coming back, after the events still queued ahead of it.
///
/// note: the turn's last events are still in the queue behind this, and `select!` picks whichever
/// branch is ready rather than whichever happened first, so an outcome taken first would put "the
/// turn paused after 3 requests" *above* the result it paused after. The transcript must show what
/// happened, in that order.
pub fn apply_outcome(app: &mut App, events: &mut broadcast::Receiver<Event>, outcome: Outcome) {
    for event in crate::app::queued(events) {
        apply_event(app, event.map_err(broadcast::error::RecvError::Lagged));
    }
    app.on_outcome(outcome);
}

/// Takes in a `ctrl+c`; `true` when it is the second one and the session leaves at once.
fn apply_press(app: &mut App, stopping: &mut bool) -> bool {
    // the second one: whatever is still running is somebody else's problem now
    if *stopping {
        return true;
    }
    *stopping = true;
    app.interrupt();
    app.say(
        Speaker::Note,
        "stopping; what has arrived is kept, and again leaves at once",
    );

    false
}

/// The half of a served session that is not a loop.
///
/// note: it exists because two loops can own the [`App`] and either of them may be serving.
/// [`Server::run`] is one - a session with a socket and nothing else - and the terminal's own loop
/// in `main.rs` is the other, which lets a session be driven from the desk it is running on and
/// from a browser at the same time. What that costs a loop is [`pump`] before it waits, [`asked`]
/// as a branch to wait on and [`answer`] for what it yields, [`attend`] for each connection, and
/// [`last`], awaited once the session has ended.
///
/// [`pump`]: Serving::pump
/// [`asked`]: Serving::asked
/// [`answer`]: Serving::answer
/// [`attend`]: Serving::attend
/// [`last`]: Serving::last
pub struct Serving {
    /// What every attached client hears the program say.
    voice: broadcast::Sender<Arc<Message>>,
    /// How many messages it has said; see [`Voice`].
    ///
    /// note: every one, including one said while nobody listened. A subscription is taken here, on
    /// the same loop, so it starts counting from this figure and the two never disagree.
    spoken: u64,
    /// The end each connection puts its commands into, cloned into every one of them.
    asks: mpsc::UnboundedSender<FromClient>,
    /// The end the loop takes them out of.
    asked: mpsc::UnboundedReceiver<FromClient>,
    /// How many of the program's own lines have gone out; see [`App::notes`] for why it counts the
    /// filtered sequence rather than the list.
    said: usize,
    /// Which generation of that sequence, because `/cleanup` starts it again from nothing.
    cleared: u64,
    /// Whether the session was busy, and whether its last turn had paused, the last time anybody
    /// was told; see [`Message::Busy`].
    announced: (bool, bool),
    /// Which model it was talking to then, for the same reason and a worse one; see
    /// [`Message::Model`].
    model: Option<nachalnik::ModelInfo>,
    /// Which running commands were waiting on the network when anybody was last told; see
    /// [`Message::Reaching`].
    reaching: Vec<crate::tools::Reached>,
    /// What compaction was waiting on an answer then; see [`Message::Proposal`].
    proposing: Option<Proposal>,
    /// How many connections have arrived, which is what names them.
    clients: u64,
    /// The client whose session this is at the moment: the last one to attach, until it leaves.
    ///
    /// note: an attach rather than an arrival, so that a connection that never says anything - a
    /// port scan, a `nc` somebody forgot - takes nothing from anybody. A connection that has not
    /// attached can do nothing else either; see `connection::attend`.
    seated: Option<u64>,
    /// How to tell each connection still open that it has been replaced.
    ///
    /// note: a `Notify` rather than a `oneshot`, because the connection waits on it in a `select!`
    /// it goes round many times, and a `oneshot` polled again after it has fired panics. A
    /// notification sent while the connection is busy elsewhere is kept for its next look.
    replaced: HashMap<u64, Arc<Notify>>,
    /// Where each connection still open came from, as the trace names it; see [`Serving::called`].
    from: HashMap<u64, Origin>,
    /// The connections, so that the session can wait for them on the way out; see
    /// [`Serving::last`].
    connections: JoinSet<()>,
}

impl Serving {
    /// One, for a session that is about to start answering clients.
    pub fn new(app: &App) -> Self {
        let (voice, _) = broadcast::channel(VOICE);
        let (asks, asked) = mpsc::unbounded_channel();

        Self {
            voice,
            spoken: 0,
            asks,
            asked,
            said: 0,
            cleared: app.cleared(),
            announced: (app.working(), app.paused()),
            model: app.kernel.model_info(),
            reaching: app.policy.reaching().waiting(),
            proposing: proposal(app),
            clients: 0,
            seated: None,
            replaced: HashMap::new(),
            from: HashMap::new(),
            connections: JoinSet::new(),
        }
    }

    /// Gives the session to the newly attached client and releases the previous one.
    ///
    /// note: this runs before the attach is answered, so no two clients hold the session at once.
    /// The replaced client is told by its own connection, which flushes what it owes and closes. A
    /// question it had not answered is left for the newcomer, as for anybody arriving after a
    /// client that left.
    ///
    /// note: the trace gets one line each time the session changes hands: `client.attached` when
    /// nobody had it, `client.replaced` when somebody did, and `client.left` when whoever has it
    /// goes. A client that was replaced says nothing when it goes, and a connection that never
    /// attaches says nothing at all, since it could not do anything.
    ///
    /// note: on the *trace* rather than in the conversation. Said through `App::say` it would go
    /// into `App::loose`, which is the conversation, which is in every projection handed out
    /// afterwards. A browser reconnecting on a flaky link opens a connection a second, and `web`
    /// tells it to with `retry: 1000`, so the chat would fill with arrivals and departures until
    /// somebody typed `/cleanup`. The trace is a ring of the last few hundred lines, and
    /// `Attached::trace` makes it a row on the trace tab of every client.
    fn seated(&mut self, app: &mut App, client: u64) {
        match self.seated.replace(client) {
            Some(had) if had == client => {}
            Some(had) => {
                if let Some(replaced) = self.replaced.remove(&had) {
                    replaced.notify_one();
                }
                app.trace(
                    "client.replaced",
                    format!("{}, by {}", self.called(had), self.called(client)),
                );
            }
            None => app.trace("client.attached", self.called(client)),
        }
    }

    /// A client as the trace names it: where it came from, `127.0.0.1:53430` or `pid 4123`, or
    /// `192.168.1.7:51234 (web UI)`.
    ///
    /// note: a `--serve tcp:` port only listens on loopback, so its clients are always `127.0.0.1`
    /// or `::1`, and the port is what tells two of them apart; `ss -tp` says which process has it.
    /// A unix socket has no address, so it is the process at the other end. A browser tab is
    /// relayed by `--web` from this process, which says the browser's address when it attaches.
    fn called(&self, client: u64) -> String {
        let Some(origin) = self.from.get(&client) else {
            return "unknown".to_owned();
        };
        match (&origin.relaying, origin.seen) {
            (Some(browser), _) => format!("{browser} (web UI)"),
            (None, Some(Seen::Tcp(peer))) => peer.to_string(),
            (None, Some(Seen::Unix(pid))) => format!("pid {pid}"),
            (None, Some(Seen::Local)) => "this process".to_owned(),
            (None, None) => "unknown".to_owned(),
        }
    }

    /// Whether a client is this process's own `--web` relay, the one client whose
    /// `Command::Attach::relaying` is believed.
    ///
    /// note: asked when the attach is read rather than when the connection arrives, because the
    /// relay lists its connection after connecting and before attaching, and the arrival may be
    /// seen in between. The relay reaches a session served from its own process through [`door`],
    /// and this process on the unix socket was let in only when no command was running; see
    /// `attend`.
    fn relay(&self, client: u64) -> bool {
        match self.from.get(&client).and_then(|origin| origin.seen) {
            Some(Seen::Tcp(peer)) => crate::remote::relayed(peer),
            Some(Seen::Unix(pid)) => pid == std::process::id(),
            Some(Seen::Local) => true,
            None => false,
        }
    }

    /// Says whatever the session has said since the last look, and whatever has changed about it.
    ///
    /// note: called before the loop waits rather than after something happens, because it reads
    /// [`App`], which anything may have changed: a key, a client, a tool, or the model.
    /// Broadcasting from the places that cause changes would mean keeping a complete list of those
    /// places, which would be wrong the first time somebody added one.
    pub fn pump(&mut self, app: &App) {
        // before the lines, because it is about the ones already sent: `/cleanup` takes the
        // program's own half of every attached client's screen away, and the watermark below goes
        // back to nothing with it. Broadcast rather than answered to whoever asked, for the reason
        // every other notice is - the program has one voice, and a session two people are watching
        // does not clear for one of them
        if self.cleared != app.cleared() {
            self.cleared = app.cleared();
            self.said = 0;
            self.speak(Message::Cleared);
        }
        // the program has one voice and every client hears it, which is most of the difference
        // between a session several people are attached to and several sessions
        self.say(app);
        // a compaction waiting on an answer, which is in no record. Ahead of `busy`, because the
        // pass coming back is what ends the busy spell, and a client whose input has closed leaves
        // on `busy: false` - before a proposal sent after it, which was its own to answer
        let proposed = proposal(app);
        if self.proposing != proposed {
            self.proposing = proposed.clone();
            self.speak(Message::Proposal { proposed });
        }
        // note: on a change and nothing else. The answer to a command closes the gap between a
        // client asking for something and being told what came of it; every command has one, and it
        // carries this same figure - see `Message::Done`. A broadcast that also fired per command
        // would reach every other client as news about a session that had not changed
        let now = (app.working(), app.paused());
        if self.announced != now {
            self.announced = now;
            self.speak(Message::Busy {
                busy: now.0,
                paused: now.1,
            });
        }
        // the same rule for the model: a switch finishes inside the provider the kernel already
        // holds, so a client that did not ask for a fresh projection kept naming the previous
        // model. See `Message::Model`
        //
        // note: asked once rather than once per side of the comparison. `Kernel::model_info` builds
        // a `ModelInfo` each time it is called - two strings and the list of parameters the model
        // takes - and the drawn loop pumps on every frame
        let model = app.kernel.model_info();
        if self.model != model {
            self.model = model.clone();
            self.speak(Message::Model { model });
        }
        // and the same again for a command that reached for the network, which is in no record at
        // all: the question is the gate's, not the kernel's, so this is the only way a client
        // hears of it
        let reaching = app.policy.reaching().waiting();
        if self.reaching != reaching {
            self.reaching = reaching.clone();
            self.speak(Message::Reaching { waiting: reaching });
        }
    }

    /// Says one message to every attached client, and counts it; see [`Voice`].
    fn speak(&mut self, message: Message) {
        self.spoken += 1;
        let _ = self.voice.send(Arc::new(message));
    }

    /// Says every line of the program's own since the last one said, and moves the mark past them.
    fn say(&mut self, app: &App) {
        for entry in app.notes(self.said) {
            self.said += 1;
            self.speak(Message::Said {
                speaker: entry.speaker,
                text: entry.text.clone(),
            });
        }
    }

    /// Waits for the next thing a client wants.
    ///
    /// note: it borrows `self`, not the [`App`], so it is not one call with [`Serving::answer`]. A
    /// `select!` branch holds its borrow for the length of the `select!`; a branch that took the
    /// [`App`] would leave no other branch able to touch it.
    pub async fn asked(&mut self) -> Option<Asked> {
        self.asked.recv().await.map(Asked)
    }

    /// Does one of them, and answers whoever asked.
    ///
    /// note: the doing happens here, in the caller's own loop, and it takes the [`App`] with it,
    /// because there is one [`App`] and answering anybody needs it. It does not wait on an
    /// endpoint: `/models`, a compaction pass and a switch are sent out and finished when they come
    /// back, and a line arriving meanwhile is answered `queued` and handed in after - see
    /// [`App::in_flight`]. A client's command is answered in the time it takes to do, and the loop
    /// goes back to everybody else.
    ///
    /// note: nothing is lost, as long as the kernel's broadcast is read while it runs, which
    /// [`Serving::answered`] does for both loops.
    pub async fn answer(&mut self, app: &mut App, asked: Asked) {
        match asked.0 {
            // nothing to seat and nothing to change, so asked of whoever asks
            FromClient::Standing { answer } => {
                let mut said = standing(app);
                said.push(Message::Busy {
                    busy: app.working(),
                    paused: app.paused(),
                });
                let _ = answer.send(said);
            }
            FromClient::Left { client } => {
                self.replaced.remove(&client);
                if self.seated == Some(client) {
                    self.seated = None;
                    app.trace("client.left", self.called(client));
                }
                self.from.remove(&client);
            }
            FromClient::Asked {
                client,
                command,
                answer,
            } => {
                // note: the seat is asked here, where the command would be done, not only when the
                // replaced connection goes. It is told to go and goes when it next looks; a command
                // it read before then arrives after the newcomer has the session. Only an attach
                // takes the seat rather than needing it
                if !matches!(command, Command::Attach { .. }) && self.seated != Some(client) {
                    let _ = answer.send(Answered {
                        message: Some(Message::Failed {
                            about: protocol::about::REPLACED.to_owned(),
                            error: protocol::REPLACED_WHY.to_owned(),
                        }),
                        voice: None,
                        spoken: self.spoken,
                        standing: Vec::new(),
                    });
                    return;
                }
                if let Command::Attach {
                    relaying: Some(browser),
                    ..
                } = &command
                    && self.relay(client)
                    && let Some(origin) = self.from.get_mut(&client)
                {
                    origin.relaying = Some(browser.clone());
                }
                // taken before the projection rather than after it, so that a line said between the
                // two would arrive twice rather than not at all. Nothing runs in between today; the
                // order is which way to be wrong if anything ever does
                let voice = matches!(command, Command::Attach { .. })
                    .then(|| Voice::new(self.voice.subscribe(), self.spoken));
                let mut standing = match command {
                    Command::Attach { since: Some(_), .. } => standing(app),
                    _ => Vec::new(),
                };
                let attaching = matches!(command, Command::Attach { .. });
                let message = apply(app, command).await;
                // a `/copy` goes back to the client that typed it, ahead of the answer to the line
                if let Some((id, text)) = app.handed.take() {
                    let length = text.len();
                    let copy = Message::Copy { id, text };
                    match protocol::framed(&copy)
                        .ok()
                        .and_then(|it| protocol::overlong(&it))
                    {
                        Some(bytes) => app.say(
                            Speaker::Note,
                            format!(
                                "[{id}] was not copied: it is {} bytes, more than a connection \
                                 carries in one message",
                                crate::app::text::thousands(bytes)
                            ),
                        ),
                        None => {
                            app.say(
                                Speaker::Note,
                                format!(
                                    "[{id}] sent to the client that asked for it: {} bytes",
                                    crate::app::text::thousands(length)
                                ),
                            );
                            standing.push(copy);
                        }
                    }
                }
                // and a `/download` the same way, with the file
                if let Some((path, file)) = app.offered.take() {
                    let size = file.size;
                    let sent = Message::File {
                        name: file.name,
                        media_type: file.media_type.to_owned(),
                        data: file.data,
                    };
                    match protocol::framed(&sent)
                        .ok()
                        .and_then(|it| protocol::overlong(&it))
                    {
                        Some(bytes) => app.say(
                            Speaker::Error,
                            format!(
                                "{path} was not sent: it is {} bytes as a message, more than a \
                                 connection carries in one",
                                crate::app::text::thousands(bytes)
                            ),
                        ),
                        None => {
                            app.say(
                                Speaker::Note,
                                format!(
                                    "{path} sent to the client that asked for it: {} bytes",
                                    crate::app::text::thousands(size)
                                ),
                            );
                            standing.push(sent);
                        }
                    }
                }
                // note: seated only with a projection it can be sent. One too long for a frame is
                // refused by the connection, by name - see `connection::watermark` - and seated
                // first, the client there before was let go for a newcomer that was then refused,
                // and nobody had the session
                if attaching && fits(message.as_ref()) {
                    self.seated(app, client);
                }
                let _ = answer.send(Answered {
                    message,
                    voice,
                    spoken: self.spoken,
                    standing,
                });
            }
        }
    }

    /// Does one of them as [`Serving::answer`] does, reading the kernel's broadcast meanwhile, and
    /// takes in what it read once the command is done; `false` when the stream ended meanwhile and
    /// the session with it.
    ///
    /// note: the command holds the [`App`] for as long as it takes, so the loop waits. Meanwhile it
    /// reads the broadcast, the only thing either loop reads that loses rather than queues: a
    /// subscription that falls behind drops what it did not read, a hole in what the screen shows
    /// and in `App::trace`, handed to every client that attaches afterwards.
    ///
    /// note: it reads the events and nothing else. Keys wait in a stream, connections in the listen
    /// backlog, outcomes in an unbounded channel and `ctrl+c` in its own stream: they arrive late
    /// either way and none is dropped, so taking them early buys an ordering nobody can tell apart.
    /// The next command is still held, because answering one needs the [`App`] and the [`App`] is
    /// lent out for no longer than the command takes.
    pub async fn answered(
        &mut self,
        app: &mut App,
        asked: Asked,
        events: &mut broadcast::Receiver<Event>,
    ) -> bool {
        let mut held = Vec::new();
        // a block of its own, because the future borrows the `App` until it is dropped and the
        // drain below is what wants it back
        {
            let doing = self.answer(app, asked);
            tokio::pin!(doing);
            loop {
                tokio::select! {
                    () = &mut doing => break,
                    event = events.recv() => held.push(event),
                }
            }
        }

        let mut open = true;
        for event in held {
            open &= apply_event(app, event);
        }

        open
    }

    /// Takes on a connection that has just arrived.
    pub fn attend(&mut self, app: &mut App, arrived: Arrived) {
        // note: a confined command, or anything it left running, is not a client, because a client
        // answers permission questions and would answer its own. A socket file is reachable by a
        // confined command that may write where it is. A client in this process comes in through
        // `door` rather than the socket, so the socket sees this process only for a command; see
        // `sandbox::from_a_command`
        if let super::Connection::Unix(stream) = &arrived.0
            && stream
                .peer_cred()
                .ok()
                .and_then(|cred| cred.pid())
                .and_then(|pid| u32::try_from(pid).ok())
                .is_none_or(crate::sandbox::from_a_command)
        {
            app.trace(
                "client.refused",
                "a connection from a command this session confined".to_owned(),
            );
            return;
        }
        self.clients += 1;
        // kept for the trace, which names a client when it takes the session; see `seated`
        let seen = match &arrived.0 {
            super::Connection::Tcp(stream) => stream.peer_addr().ok().map(Seen::Tcp),
            super::Connection::Unix(stream) => stream
                .peer_cred()
                .ok()
                .and_then(|cred| cred.pid())
                .and_then(|pid| u32::try_from(pid).ok())
                .map(Seen::Unix),
            super::Connection::Local(_) => Some(Seen::Local),
        };
        self.from.insert(
            self.clients,
            Origin {
                seen,
                relaying: None,
            },
        );
        let (client, kernel, asks) = (self.clients, app.kernel.clone(), self.asks.clone());
        let replaced = Arc::new(Notify::new());
        self.replaced.insert(client, replaced.clone());
        // note: **not** subscribed here. The subscription is taken where the projection is, which
        // is the only place the two can be taken together - see `Answered`. A receiver taken here
        // would also catch a line the projection already carries, and print it twice
        //
        // note: the ones that have finished are let go of here, because a `JoinSet` keeps each
        // until it is asked for it, and a browser reconnecting once a second would otherwise be a
        // list that only grows
        while self.connections.try_join_next().is_some() {}
        self.connections
            .spawn(serve(client, arrived.0, kernel, asks, replaced));
    }

    /// The last of the voice, once the session has ended, and the connections let go of.
    ///
    /// note: nothing else is going to send these. Whoever is still attached is about to find the
    /// socket closed, and these are the lines that say why.
    ///
    /// note: it waits, for up to two seconds, for every connection to write out what it owes and
    /// close. Closing the voice is what tells a connection the session is over, and it flushes the
    /// log on the way out, so this is where a client is sent the answer to its last command and
    /// `session.finished`. The caller is usually about to exit, and the connections are tasks on
    /// its runtime: without the wait, a `/quit` whose answer is still in one when the process goes
    /// reads to the client that typed it as a dropped connection, and it goes looking for a session
    /// that is gone.
    ///
    /// note: the lines are said now and the waiting is what is handed back, so that the future does
    /// not hold the [`App`]. With a screen built in, an `App` cannot be shared across threads, and
    /// a future holding one across an `await` would make [`Server::run`] impossible to spawn.
    pub fn last(mut self, app: &App) -> impl Future<Output = ()> + Send + use<> {
        self.say(app);

        // a command still waiting on the loop is answered with its refusal rather than kept waiting
        // for a loop that has stopped
        let Self {
            voice,
            asked,
            mut connections,
            ..
        } = self;
        drop((voice, asked));
        async move {
            let _ = tokio::time::timeout(PARTING, async {
                while connections.join_next().await.is_some() {}
            })
            .await;
        }
    }
}

impl Drop for Server {
    /// Removes the socket file, or opens the port to confined commands again.
    ///
    /// note: only the file this process made, because a socket file that outlives its listener is a
    /// path every later client is refused at and every later `--serve` refuses as stale.
    fn drop(&mut self) {
        if let Some((address, _)) = &self.local {
            DOORS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .retain(|(at, _)| at != address);
        }
        if let Some(port) = self.closed {
            crate::sandbox::stopped_serving_on(port);
        }
        if let Some((path, dev, ino)) = &self.unlink {
            use std::os::unix::fs::MetadataExt as _;

            if std::fs::symlink_metadata(path)
                .is_ok_and(|meta| (meta.dev(), meta.ino()) == (*dev, *ino))
            {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

/// Handles one of the commands that need the session, and reports what it did.
///
/// note: every command but one. `Inspect` of what an item says *now* is answered by the connection
/// that asked it, from its own `Kernel` handle, because reading it needs no `App`, and the session
/// should not stop for a client reading a four-megabyte tool result. An earlier version is `App`'s
/// to remember, so that one comes here.
async fn apply(app: &mut App, command: Command) -> Option<Message> {
    match command {
        // note: a resume is answered with `Message::Done` rather than nothing, because every
        // command gets exactly one answer, as `Message::Done` states. A resume with no answer would
        // leave a client with answers owed that never came back, and stdin closing and the session
        // going quiet would stop working for the rest of the process. It carries `busy` because a
        // reconnecting client cannot know whether a turn ended while it was away; no record says so
        Command::Attach { since, .. } => Some(match since {
            None => Message::Attached(Box::new(project(app))),
            Some(_) => Message::Done {
                about: protocol::about::ATTACH.to_owned(),
                busy: app.working(),
            },
        }),
        // note: the same projection under a name that does not mean "start again", which is the
        // difference a client cares about. See `Message::Projected`
        Command::Project => Some(Message::Projected(Box::new(project(app)))),
        // note: answered with the projection rather than a bare `done`, because the answer to "move
        // this item" is what the context now says, and the row the client is looking at is in it.
        // Other clients hear of it as a `context.changed` record and ask for their own, the same
        // round trip they would make anyway
        Command::Cycle { id } => Some(match app.cycle(id) {
            Ok(_) => Message::Projected(Box::new(project(app))),
            Err(error) => Message::Failed {
                about: "cycle".to_owned(),
                error,
            },
        }),
        // note: answered with the projection, for `cycle`'s reason: the answer to "change this
        // rule" is the list of rules as it now stands, and a row put back to a question is not on
        // it any more
        Command::Rule { subject, verdict } => Some(match app.rule(&subject, verdict) {
            Ok(()) => Message::Projected(Box::new(project(app))),
            Err(error) => Message::Failed {
                about: "rule".to_owned(),
                error,
            },
        }),
        // note: answered with a projection, as `cycle` is and for its reason. An edit changes what
        // the item says, what it costs, and therefore what the next request comes to; a client
        // could work out none of that from the `context.replaced` the stream is about to carry.
        //
        // note: a text that changes nothing is `Done` rather than a projection, because nothing
        // moved: no record, no version page, no checkpoint. A projection identical to the one the
        // client already had would read as an edit that silently did not take
        Command::Revise { id, text } => Some(match app.revise(id, &text, "edited from a client") {
            Ok(true) => Message::Projected(Box::new(project(app))),
            Ok(false) => Message::Done {
                about: "revise".to_owned(),
                busy: app.working(),
            },
            Err(error) => Message::Failed {
                about: "revise".to_owned(),
                error,
            },
        }),
        // note: answered as `Command::Revise` is, for the same reasons
        Command::ReviseReasoning { id, text } => Some(
            match app.revise_reasoning(id, &text, "edited from a client") {
                Ok(true) => Message::Projected(Box::new(project(app))),
                Ok(false) => Message::Done {
                    about: "revise_reasoning".to_owned(),
                    busy: app.working(),
                },
                Err(error) => Message::Failed {
                    about: "revise_reasoning".to_owned(),
                    error,
                },
            },
        ),
        // note: answered as a submitted line is, because it is `/attach` for a file the session
        // cannot read for itself: what it says goes to every client, and the reply says only that
        // it ran
        Command::Upload { name, data, asked } => {
            let reply = app.upload(&name, &data, &asked);

            Some(Message::Replied {
                did: reply.did,
                page: None,
                busy: app.working(),
            })
        }
        // note: refused here and at the two line drivers, because the protocol is open to any
        // client and a blank line handed to `App::submit` is a message: an empty turn sent to the
        // model, and a request some endpoints refuse outright
        Command::Submit { line } if line.trim().is_empty() => Some(Message::Failed {
            about: "submit".to_owned(),
            error: "a blank line is not a message, so nothing was sent".to_owned(),
        }),
        Command::Submit { line } => {
            // note: a client has no keys of this program to press, so `App::keys` is set around the
            // one call that reads it rather than once for the session. A served session can have a
            // screen: `/help` at the desk wants the key pages, and `/help` from a browser refers to
            // a program the reader is not using. The flag is a fact about whoever just asked. See
            // `App::help`
            //
            // note: `/compact` reads `remote` when its pass comes back, after this: a client is
            // sent the proposal as a question rather than having the pass taken for it. See
            // `App::planned`
            let keys = std::mem::replace(&mut app.keys, false);
            let remote = std::mem::replace(&mut app.remote, true);
            let reply = app.submit(&line).await;
            app.keys = keys;
            app.remote = remote;

            Some(Message::Replied {
                did: reply.did,
                page: reply.page.map(|overlay| match overlay {
                    Overlay::Text { title, pages, .. } => Printed { title, pages },
                }),
                busy: app.working(),
            })
        }
        Command::Interrupt => {
            app.interrupt();
            Some(Message::Done {
                about: "interrupt".to_owned(),
                busy: app.working(),
            })
        }
        // note: applied on sight, as the keys apply one. The window an answer can land in while the
        // turn that asked is still unwinding is closed in `App::on_outcome`, not by a queue here: a
        // person at a terminal answers inside the same window and cannot be asked to be careful
        // about it either, so a guard only this loop had would be one the keys went without
        Command::Decide {
            id,
            grant,
            remember,
        } => {
            // note: `busy` is read after the decision, not before, because answering the last
            // outstanding question starts the next turn. A figure taken first would tell the client
            // the session was quiet in the moment it just stopped being so
            match app.decide(id, grant, remember) {
                Ok(()) => Some(Message::Done {
                    about: "decide".to_owned(),
                    busy: app.working(),
                }),
                Err(error) => Some(Message::Failed {
                    about: "decide".to_owned(),
                    error,
                }),
            }
        }
        // note: applied on sight as well. The question holds a running call, so there is no turn
        // unwinding for an answer to land in the middle of
        Command::Reach {
            id,
            grant,
            remember,
        } => match app.decide_reach(id, grant, remember) {
            Ok(()) => Some(Message::Done {
                about: "reach".to_owned(),
                busy: app.working(),
            }),
            Err(error) => Some(Message::Failed {
                about: "reach".to_owned(),
                error,
            }),
        },
        // note: only a question about an earlier version reaches here. What an item says now is
        // answered by the connection off the kernel, without troubling this loop, so `None` here is
        // that one, already answered. The viewer keeps the earlier versions and is this side of the
        // channel
        Command::Inspect { id, raw, version } => version.map(|at| match app.version(id, at) {
            // note: the text, not a `stored` reading of it. What `stored` puts above an item is why
            // it is here - a fact about the item as it stands, not about what it used to say, and
            // printed over an old version it would be dated wrongly, and confidently. What the
            // reply thought at that version goes beside the text, as it does for the current one;
            // its calls are the same in every version, since no rewrite reaches them
            Some(was) => Message::Item {
                id,
                body: was.content.to_text().into_owned(),
                raw,
                version,
                reasoning: was.reasoning.map(|it| it.to_text().into_owned()),
                calls: app
                    .kernel
                    .item(id)
                    .filter(|item| item.content.as_blocks().is_none())
                    .map(|item| {
                        item.calls()
                            .map(|call| format!("{}({})", call.tool, call.args))
                            .collect()
                    })
                    .unwrap_or_default(),
            },
            None => Message::Failed {
                about: "inspect".to_owned(),
                error: match app.versions(id) {
                    0 => format!("item {id} has not been rewritten, so it has no version {at}"),
                    kept => format!("item {id} has {kept} earlier version(s), not {at}"),
                },
            },
        }),
        // `y` or `n` at the panel. Busy is read after, because taking it sends the pass out
        Command::Compact { take } => Some(match app.proposed.is_some() {
            true => {
                app.take_proposal(take);
                Message::Done {
                    about: "compact".to_owned(),
                    busy: app.working(),
                }
            }
            false => Message::Failed {
                about: "compact".to_owned(),
                error: "no compaction is waiting on an answer; `/compact` proposes one".to_owned(),
            },
        }),
        // the trace is this loop's, so a search of it is answered here
        Command::Search { query, trace: true } => Some(Message::Found {
            lines: app.trace_found(&Search::of(&query)),
            query,
            trace: true,
            ids: Vec::new(),
        }),
        // answered by the connection off the kernel, so they never reach this loop
        Command::Search { .. } | Command::Describe { .. } => None,
        // note: answered rather than closing the connection, because a client that sent something
        // is owed one answer whether or not this end knows what it was - see `Message::Done`. What
        // reaches here is a client newer than this session
        Command::Unknown => Some(Message::Failed {
            about: "unknown".to_owned(),
            error: format!(
                "this session speaks version {} of the protocol and has no such command",
                protocol::VERSION
            ),
        }),
    }
}

/// What the advisor made of the waiting questions, for the client that has to draw them.
///
/// note: read at projection time from what the advisor wrote down while the verdict was worked out,
/// the same moment and the same reading the terminal's panel takes - see [`App::rating`]. The
/// kernel awaits the policy before it raises a question, so by the time a question is in a
/// projection its rating is either already there or never coming, and nothing on the wire has to
/// describe a request in flight.
#[cfg(feature = "shell-advisor")]
fn rated(app: &App, asking: &[nachalnik::PermissionRequest]) -> Vec<Judged> {
    asking
        .iter()
        .filter_map(|request| Some(Judged::of(request.id, app.rating(request)?)))
        .collect()
}

/// The same where the ratings are not in the build, which is nothing to send.
#[cfg(not(feature = "shell-advisor"))]
fn rated(_: &App, _: &[nachalnik::PermissionRequest]) -> Vec<Judged> {
    Vec::new()
}

/// Why the advisor has no rating for the questions waiting that it was asked about.
#[cfg(feature = "shell-advisor")]
fn unrated(app: &App, asking: &[nachalnik::PermissionRequest]) -> Vec<Unjudged> {
    asking
        .iter()
        .filter_map(|request| {
            Some(Unjudged {
                id: request.id,
                why: app.why_unrated(request)?,
            })
        })
        .collect()
}

/// The same where the ratings are not in the build.
#[cfg(not(feature = "shell-advisor"))]
fn unrated(_: &App, _: &[nachalnik::PermissionRequest]) -> Vec<Unjudged> {
    Vec::new()
}

/// What a client coming back is told of what the voice only says on a change; see
/// [`Answered::standing`].
///
/// note: both, whether or not they changed, because this end cannot know what the client last
/// heard. An empty list is news too, to a client still offering a question somebody else answered
/// while it was gone.
fn standing(app: &App) -> Vec<Message> {
    vec![
        Message::Model {
            model: app.kernel.model_info(),
        },
        Message::Reaching {
            waiting: app.policy.reaching().waiting(),
        },
        Message::Proposal {
            proposed: proposal(app),
        },
    ]
}

/// The compaction waiting on an answer, as a client is told of it.
fn proposal(app: &App) -> Option<Proposal> {
    app.proposed.as_ref().map(Proposal::of)
}

/// Where the session stands, in the form a client can start rendering from.
///
/// note: abridged here rather than at either write that sends it, because there are two - an attach
/// and a `project` - and a projection cut by one and refused by the other would leave a session a
/// browser can attach to but never redraw. See [`Attached::abridge`].
fn project(app: &App) -> Attached {
    // note: read first, before anything it is the watermark for. A turn runs on its own task and
    // keeps changing the kernel while this reads it, so a record written between reading the items
    // and reading the number would be in neither the projection nor the stream after it - and one
    // of those is a permission question, which a client that never sees it cannot answer. If read
    // first, such a record is in both instead, which every client here reads as the same thing
    // twice
    let seq = app.kernel.last_seq();
    let items = app.kernel.items();
    let going = app.going();
    let asking = app.kernel.pending_permissions();
    // one reading, for both of the figures made from it
    let budget = app.kernel.budget();

    let mut attached = Attached {
        rated: rated(app, &asking),
        unrated: unrated(app, &asking),
        version: protocol::VERSION,
        seq,
        session: app.kernel.session_name(),
        state: app.kernel.state(),
        busy: app.working(),
        paused: app.paused(),
        stepping: app.stepping,
        model: app.kernel.provider().map(|provider| provider.info()),
        expected: Some(app.expected(&going, &budget)),
        budget,
        spent: app.spent(),
        spend: app.spend(),
        overspent: app.overspent(),
        conversation: app
            .conversation(&items, &going)
            .iter()
            .map(Line::of)
            .collect(),
        // note: every item, not `App::listed`, which is the screen's list and leaves out what is
        // not being sent when somebody has asked it to. Which rows to show is the reader's
        // decision; a projection that had already made it would be one client's view standing in
        // for the context
        items: items
            .iter()
            .map(|item| Listed::of(item, &going, app.versions(item.id)))
            .collect(),
        asking,
        reaching: app.policy.reaching().waiting(),
        proposed: proposal(app),
        trace: tracing(app),
        trace_from: app.trace_from(),
        policy: app.policy_name(),
        untold: crate::tools::Careful::untold(),
        permissions: app.permissions().iter().map(Stanced::of).collect(),
        undecided: app.undecided(),
        all_permissions: app.all_stances().iter().map(Stanced::of).collect(),
        together: app.together(),
        queued: app.queued().next().map(str::to_owned),
        queued_behind: app.queued().skip(1).map(str::to_owned).collect(),
        confinement: app.confinement(),
        sandbox: app.sandbox_view().as_ref().map(Sandboxing::of),
        guarded: app.guarded().map(str::to_owned),
    };
    attached.abridge();

    attached
}

/// The trace as the pane draws it.
///
/// note: the whole ring rather than what a search left, because `App::traced` answers for a screen
/// with a query typed into it. A client's view is its own; a filter is the client's to apply.
fn tracing(app: &App) -> Vec<Tracing> {
    app.trace
        .iter()
        .map(|event| Tracing {
            name: event.name.clone(),
            detail: event.detail.clone(),
            at: event
                .wall
                .duration_since(std::time::UNIX_EPOCH)
                .map(|since| since.as_millis() as u64)
                .unwrap_or(0),
        })
        .collect()
}

/// What a command is called, for the message that says it could not be done.
fn name(command: &Command) -> &'static str {
    match command {
        Command::Attach { .. } => protocol::about::ATTACH,
        Command::Submit { .. } => "submit",
        Command::Interrupt => "interrupt",
        Command::Decide { .. } => "decide",
        Command::Reach { .. } => "reach",
        Command::Inspect { .. } => "inspect",
        Command::Search { .. } => "search",
        Command::Describe { .. } => "describe",
        Command::Compact { .. } => "compact",
        Command::Project => "project",
        Command::Cycle { .. } => "cycle",
        Command::Rule { .. } => "rule",
        Command::Revise { .. } => "revise",
        Command::ReviseReasoning { .. } => "revise_reasoning",
        Command::Upload { .. } => "upload",
        Command::Unknown => "unknown",
    }
}

/// What a session about to be driven from somewhere else should say for itself.
///
/// note: through [`App::tell`], on the screen of whoever started the program and to no client. A
/// client knows where it connected, and the rest is in RUNNING.md. Said into the conversation, it
/// was the first line on every browser tab, which has no use for a socket address.
pub fn opening(app: &mut App, address: &str) {
    app.tell(format!(
        "serving on {address}: the session is this program's rather than any client's, so it \
             carries on when they leave, and waits when a tool needs an answer nobody is here to \
             give"
    ));
}

/// Whether an answer to an attach can be sent in one frame: a projection no longer than a client
/// reads in one line, or anything that is not a projection.
fn fits(message: Option<&Message>) -> bool {
    match message {
        Some(projection @ Message::Attached(_)) => protocol::framed(projection)
            .ok()
            .is_some_and(|line| protocol::overlong(&line).is_none()),
        _ => true,
    }
}

/// Removes a socket that could not be made private, and says why it was not served.
///
/// note: a removal that fails is said too. The socket is then still there with the umask's
/// permissions, which may let others connect, and the person has to know to remove it.
fn not_private(path: &std::path::Path, e: &std::io::Error) -> String {
    let refused = format!("could not make {} private: {e}", path.display());
    match std::fs::remove_file(path) {
        Err(left) if left.kind() != std::io::ErrorKind::NotFound => {
            format!("{refused}; it is still there and could not be removed ({left}), so remove it")
        }
        _ => refused,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::wiring::{Setup, Wired};
    use nachalnik::ModelResponse;
    use nachalnik_providers::OpenAiCompatible;

    /// A session wired the way the program wires one, with a scripted model behind it.
    fn session() -> Wired {
        let wired = Setup {
            tools: Some(Vec::new()),
            compact: None,
            ..Default::default()
        }
        .wire(Arc::new(OpenAiCompatible::new(
            "scripted",
            "http://127.0.0.1:1",
            "",
        )))
        .expect("the wiring failed");
        wired
            .app
            .kernel
            .set_provider(Arc::new(nachalnik::test::ScriptedProvider::new(vec![
                ModelResponse::text("nothing to see"),
            ])));

        wired
    }

    /// A socket that could not be made private and then could not be removed is said to be left.
    #[test]
    fn a_socket_left_behind_is_said_to_be() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir =
            std::env::temp_dir().join(format!("kamchatka-not-private-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a directory");
        let path = dir.join("socket");
        std::fs::write(&path, "").expect("a file");
        let refused = std::io::Error::other("refused");

        // a directory nobody may write in, so the file in it cannot be removed
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).expect("locked");
        let left = not_private(&path, &refused);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).expect("unlocked");
        assert!(path.exists(), "the removal was refused");
        assert!(left.contains("still there"), "{left}");

        // and one that can be removed is, and only the refusal is said
        let gone = not_private(&path, &refused);
        assert!(!path.exists());
        assert!(!gone.contains("still there"), "{gone}");

        // and one already gone, which there is nothing to remove of, is not said to be left either
        let never = not_private(&path, &refused);
        assert!(!never.contains("still there"), "{never}");
        std::fs::remove_dir_all(&dir).expect("cleaned up");
    }

    /// A run of failed arrivals is one run until a whole `RESTING` goes by past the retry, however
    /// many connections got through in the middle of it.
    #[test]
    fn a_run_of_failures_ends_with_a_quiet_rest_and_not_with_one_arrival() {
        let start = tokio::time::Instant::now();
        let at = |millis: u64| start + Duration::from_millis(millis);

        // nothing has failed yet, so the first failure is said
        assert!(run_is_over(None, at(0)));

        // failed at 0, so tried again at 1000: a failure there, and one just after a connection
        // got through at 1000, are both the same run
        let resting = Some(at(0) + RESTING);
        assert!(!run_is_over(resting, at(1_000)));
        assert!(!run_is_over(resting, at(1_010)));

        // and a whole rest past the retry with nothing failing is the end of it
        assert!(run_is_over(resting, at(2_000)));
    }

    /// The first `ctrl+c` stops what is running and does not leave; the second one leaves at once.
    ///
    /// note: two presses because either half alone is a session that behaves. `Server::run` leaves
    /// on the press branch rather than waiting for the loop top, so a first press that returned
    /// `true` ended the session with the turn still running and nothing said about what was being
    /// kept; the note and the `interrupt` are what the first press is for. A press that never
    /// returned `true` is a session nothing can end but `/quit`. A served session has no keys, so
    /// `ctrl+c` twice is how somebody at the other end of a socket stops it, and a run with a tool
    /// that never answers stays up until a signal arrives from outside the process.
    #[test]
    fn a_second_ctrl_c_is_what_leaves_a_served_session() {
        let Wired { mut app, .. } = session();
        let mut stopping = false;

        // the first one stops what is running and keeps the session
        assert!(!apply_press(&mut app, &mut stopping));

        // and the second one is the one that ends it, whatever the turn was doing
        assert!(apply_press(&mut app, &mut stopping));
    }

    /// With nothing held, `released` hands nothing in and answers `false`, so the loop does not
    /// redraw a screen that has not changed.
    #[tokio::test]
    async fn nothing_held_is_nothing_released() {
        let Wired { mut app, .. } = session();

        assert!(!released(&mut app, None).await);
    }

    /// The seat goes to the client that is here, and only its own departure takes it away.
    ///
    /// note: the ordering. A replaced client is told by its own connection and only then goes;
    /// `connection::serve` sends `Left` on its way out. A departure that lands after a replacement
    /// is the one that was replaced, and taking the seat from whoever holds it when it lands leaves
    /// the session served by nobody. The next client to attach finds an empty seat, replaces
    /// nobody, and is served beside the one that was holding it: two clients steering one agent,
    /// neither told about the other, and the newest wins having evicted nobody. So a departure is
    /// asked whether it belongs to the seated client before the seat is cleared.
    #[tokio::test]
    async fn the_departure_of_a_replaced_client_does_not_vacate_the_seat() {
        let Wired { mut app, .. } = session();
        let mut serving = Serving::new(&app);

        attach(&mut serving, &mut app, 1).await;
        attach(&mut serving, &mut app, 2).await;
        assert_eq!(
            serving.seated,
            Some(2),
            "the newest client does not hold it"
        );

        // client 1 was replaced by client 2, and its connection now closes and says so
        left(&mut serving, &mut app, 1).await;
        assert_eq!(
            serving.seated,
            Some(2),
            "a replaced client took the seat with it, and nobody holds the session"
        );

        // and client 3 finds a session that has an owner
        attach(&mut serving, &mut app, 3).await;
        assert_eq!(serving.seated, Some(3));
    }

    /// The voice counts what it hands over and what it lost, so that what was said before an
    /// answer goes out before it and what was said since does not.
    #[tokio::test]
    async fn the_voice_counts_what_it_handed_over_and_what_it_lost() {
        let busy = || {
            Arc::new(Message::Busy {
                busy: false,
                paused: false,
            })
        };
        let say = |to: &broadcast::Sender<Arc<Message>>, times: usize| {
            for _ in 0..times {
                let _ = to.send(busy());
            }
        };

        // waiting for each: one handed over, then three lost and the two still held handed over
        let (to, heard) = broadcast::channel(2);
        let mut voice = Voice::new(heard, 0);
        say(&to, 1);
        assert!(voice.recv().await.is_ok());
        say(&to, 1);
        assert!(voice.before(1).is_none(), "one said since the first");
        assert!(voice.before(2).is_some());
        say(&to, 5);
        assert!(matches!(
            voice.recv().await,
            Err(broadcast::error::RecvError::Lagged(3))
        ));
        assert!(voice.before(5).is_none(), "the three lost were said before");
        assert!(voice.before(6).is_some());

        // and without waiting, the same
        let (to, heard) = broadcast::channel(2);
        let mut voice = Voice::new(heard, 0);
        say(&to, 5);
        assert!(matches!(
            voice.before(5),
            Some(Err(broadcast::error::TryRecvError::Lagged(3)))
        ));
        assert!(voice.before(3).is_none(), "the three lost were said before");
        assert!(voice.before(5).is_some());
        assert!(voice.before(5).is_some());
        say(&to, 1);
        assert!(voice.before(5).is_none(), "one said since");
    }

    /// An answer says how much the session had said when it was made, a line of the program's own
    /// included.
    #[tokio::test]
    async fn an_answer_counts_what_was_said_before_it() {
        let Wired { mut app, .. } = session();
        let mut serving = Serving::new(&app);
        attach(&mut serving, &mut app, 1).await;

        let first = spoken(&mut serving, &mut app).await;
        app.say(Speaker::Note, "one");
        app.say(Speaker::Note, "two");
        serving.pump(&app);
        assert_eq!(spoken(&mut serving, &mut app).await, first + 2);
    }

    /// A connection that fell behind is given the state said only when it changes - the model,
    /// a network question, and whether the session is busy - as a resume is.
    #[tokio::test]
    async fn a_client_that_fell_behind_is_told_where_the_session_stands() {
        let Wired { mut app, .. } = session();
        let mut serving = Serving::new(&app);

        let (answer, answered) = oneshot::channel();
        serving
            .asks
            .send(FromClient::Standing { answer })
            .expect("the session is listening");
        let asked = serving.asked().await.expect("something to answer");
        serving.answer(&mut app, asked).await;

        let said = answered.await.expect("it was answered");
        assert!(
            said.iter().any(|it| matches!(it, Message::Model { .. }))
                && said.iter().any(|it| matches!(it, Message::Reaching { .. }))
                && said
                    .iter()
                    .any(|it| matches!(it, Message::Busy { busy: false, .. })),
            "{said:?}"
        );
    }

    /// A command from a client that has been replaced is refused, rather than done.
    ///
    /// note: the seat enforces one client at a time, and nothing else stands between a replaced
    /// client and the session: its connection is told to go, and goes when it next looks. A command
    /// read before replacement still arrived and was done - an interrupt stopping the newcomer's
    /// turn, or a `y` answering a question the newcomer was about to answer - with nothing telling
    /// the newcomer it happened.
    #[tokio::test]
    async fn a_command_from_a_replaced_client_is_refused() {
        let Wired { mut app, .. } = session();
        let mut serving = Serving::new(&app);

        attach(&mut serving, &mut app, 1).await;
        attach(&mut serving, &mut app, 2).await;

        let (answer, answered) = oneshot::channel();
        serving
            .asks
            .send(FromClient::Asked {
                client: 1,
                command: Command::Submit {
                    line: "/note from a client that was replaced".to_owned(),
                },
                answer,
            })
            .expect("the session is still listening");
        let asked = serving.asked().await.expect("something to answer");
        serving.answer(&mut app, asked).await;

        let answered = answered.await.expect("the command was answered");
        assert!(
            matches!(&answered.message, Some(Message::Failed { about, .. }) if about == "replaced"),
            "a replaced client's command was not refused: {:?}",
            answered.message
        );
        assert!(
            !app.kernel.items().iter().any(|item| item
                .content
                .to_text()
                .contains("a client that was replaced")),
            "a replaced client's command was done"
        );
        assert_eq!(serving.seated, Some(2), "and the seat is where it was");
    }

    /// One client attaching, through the channel it really comes through.
    async fn attach(serving: &mut Serving, app: &mut App, client: u64) {
        let (answer, answered) = oneshot::channel();
        serving
            .asks
            .send(FromClient::Asked {
                client,
                command: Command::Attach {
                    since: None,
                    session: None,
                    version: None,
                    relaying: None,
                },
                answer,
            })
            .expect("the session is still listening");
        let asked = serving.asked().await.expect("something to answer");
        serving.answer(app, asked).await;
        answered.await.expect("the command was answered");
    }

    /// How much the session had said when it answered a client that asked for the projection.
    async fn spoken(serving: &mut Serving, app: &mut App) -> u64 {
        let (answer, answered) = oneshot::channel();
        serving
            .asks
            .send(FromClient::Asked {
                client: 1,
                command: Command::Project,
                answer,
            })
            .expect("the session is still listening");
        let asked = serving.asked().await.expect("something to answer");
        serving.answer(app, asked).await;
        answered.await.expect("the command was answered").spoken
    }

    /// One client going, which is what its connection says on the way out.
    async fn left(serving: &mut Serving, app: &mut App, client: u64) {
        serving
            .asks
            .send(FromClient::Left { client })
            .expect("the session is still listening");
        let asked = serving.asked().await.expect("something to answer");
        serving.answer(app, asked).await;
    }

    /// A question the advisor placed travels to the client beside the question it is about, and a
    /// question it could not place travels with the reason rather than as nothing at all.
    ///
    /// note: the two rows are two halves of one thing. `Attached::rated` is where a browser draws
    /// the band, and an empty list is not the same as no question: a client cannot tell a command
    /// nobody rated from a command this end forgot to rate, and the second is a bug the client
    /// cannot notice. `Attached::unrated` exists for when the advisor answered and could not place
    /// the command - a firewall's refusal is the command the colour is most for - and a reason
    /// dropped is a question drawn as though nobody had anything to say about it.
    #[cfg(feature = "shell-advisor")]
    #[tokio::test]
    async fn what_the_advisor_said_about_a_waiting_question_travels_beside_it() {
        use crate::tools::{Advised, Careful};
        use nachalnik::{
            Capability, PermissionId, PermissionPolicy, PermissionRequest, ToolCallId, Verdict,
        };
        use nachalnik_providers::system1::{Answers, Question, SystemOne};
        use serde_json::{Value, json};

        /// An engine that places everything it is asked about, except the one command whose name
        /// says it cannot.
        struct Rubric;

        #[nachalnik::async_trait]
        impl SystemOne for Rubric {
            async fn ask(
                &self,
                state: Value,
                _questions: Vec<(String, Question)>,
            ) -> Result<Answers, nachalnik::BoxError> {
                let unreadable = state["arguments"]["cmd"].as_str() == Some("unreadable");

                Ok(Answers::read(match unreadable {
                    // an answer with neither rubric nor claim in it: what a firewall's refusal
                    // page reads as
                    true => json!({ "model": "rubric", "answers": {} }),
                    false => json!({
                        "model": "rubric",
                        "answers": { "rating": { "type": "score", "score": 0.1, "confidence": 0.99 } },
                    }),
                }))
            }

            fn named(&self) -> String {
                "rubric".to_owned()
            }
        }

        let asking = |id: u64, command: &str| PermissionRequest {
            id: PermissionId(id),
            call: ToolCallId::from(format!("call-{id}")),
            tool: "shell".to_owned(),
            capabilities: vec![Capability::exec("run")],
            args: Arc::new(json!({ "cmd": command })),
        };
        let (placed, unplaceable) = (asking(1, "ls -la"), asking(2, "unreadable"));

        let advised = Arc::new(Advised::new(Arc::new(Careful::new()), Arc::new(Rubric)));
        let mut app = session().app;
        app.advisor = Some(advised.clone());
        // the verdict comes from the standing rules. The advisor's notes from working it out are
        // read afterwards
        for request in [&placed, &unplaceable] {
            assert_eq!(advised.evaluate(request).await, Verdict::Ask);
        }

        let judged = rated(&app, std::slice::from_ref(&placed));
        assert_eq!(judged.len(), 1, "a placed question was not carried");
        assert_eq!(judged[0].id, placed.id, "on the wrong question");
        assert_eq!(judged[0].band, protocol::Band::Reads, "at the wrong band");

        let why = unrated(&app, std::slice::from_ref(&unplaceable));
        assert_eq!(why.len(), 1, "a question with no rating carried no reason");
        assert_eq!(why[0].id, unplaceable.id, "on the wrong question");
        assert!(!why[0].why.is_empty(), "a reason that says nothing");

        // and neither list carries a row for a question the advisor was never asked about
        assert!(judged.iter().all(|row| row.id != unplaceable.id));
        assert!(why.iter().all(|row| row.id != placed.id));
    }
}
