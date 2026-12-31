//! What happens when the model says nothing at all - before the answer, or during it.
//!
//! note: this is the one thing a scripted provider cannot imitate, and it is worth a socket: a
//! provider that only checks the interrupt *between* fragments is stuck for ever when no fragment
//! ever arrives, and the key somebody pressed to stop it does nothing whatever. From the outside
//! it looks identical to a program that is working.

#![cfg(any(feature = "openai", feature = "gemini", feature = "anthropic"))]

use std::{sync::Arc, time::Duration};

use nachalnik::{Config, ContextItem, Kernel};
use tokio::{io::AsyncReadExt, net::TcpListener, sync::oneshot};

/// How long after a server has reached its point the interrupt waits, for the client to reach its
/// own: headers written are not yet headers read.
///
/// note: a margin on top of a signal rather than a sleep in place of one. The signal is what
/// stops an interrupt landing before the request has gone out, where it would be answered by the
/// kernel before the provider was ever asked and the test would pass without testing anything.
#[cfg(feature = "openai")]
const MARGIN: Duration = Duration::from_millis(100);

/// Accepts one request, answers it as a stream, and then holds the socket open saying nothing.
///
/// note: Not a closed connection and not an error - those are already handled. This is the
/// awkward case: a perfectly good response that never continues.
#[cfg(feature = "openai")]
async fn silent_server() -> (String, oneshot::Receiver<()>) {
    use tokio::io::AsyncWriteExt as _;

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let address = listener.local_addr().expect("its own address");
    let (reached, reaching) = oneshot::channel();

    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.expect("the request");
        let mut discard = [0u8; 4096];
        let _ = socket.read(&mut discard).await;
        let _ = socket
            .write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
                  Transfer-Encoding: chunked\r\n\r\n",
            )
            .await;
        let _ = socket.flush().await;
        let _ = reached.send(());

        // and now nothing, for longer than any test will wait
        tokio::time::sleep(Duration::from_secs(600)).await;
    });

    (format!("http://{address}"), reaching)
}

#[cfg(feature = "openai")]
#[tokio::test]
async fn a_model_that_says_nothing_at_all_can_still_be_stopped() {
    let kernel = Kernel::new(Config::default());
    let (address, reached) = silent_server().await;
    kernel.set_provider(Arc::new(nachalnik_providers::OpenAiCompatible::new(
        "silent",
        address,
        "no key needed",
    )));
    kernel.push(ContextItem::user("are you there?"));

    let running = tokio::spawn({
        let kernel = kernel.clone();
        async move { kernel.turn().await }
    });

    // once the headers have gone back, so that the interrupt lands while the stream is waiting
    // rather than before it starts
    reached.await.expect("the server answered");
    tokio::time::sleep(MARGIN).await;
    kernel.interrupt();

    let stopped = tokio::time::timeout(Duration::from_secs(5), running)
        .await
        .expect("the interrupt should reach a stream that has not said anything")
        .expect("the turn is not a panic");

    // and it stops as a turn that was stopped, rather than as a provider that went wrong: an
    // error here would put a red line on the screen for doing exactly what it was told
    stopped.expect("an interrupted request is not a failed one");

    // nothing was said, so nothing was recorded as having been said
    assert!(
        kernel.last_response().is_none_or(|r| r.content.is_none()),
        "a stream that carried no text should not have produced any"
    );
}

/// Accepts the connection, reads the request, and never answers it.
///
/// note: One step earlier than [`silent_server`], and it was the gap: the headers never arrive,
/// so there is no stream to watch and nothing to check the interrupt between. A request that
/// stalls here used to hold the terminal until the operating system's own timeout felt like
/// noticing, which in the worst measured case was eighteen minutes.
async fn deaf_server() -> String {
    heard_by_a_deaf_server().await.0
}

/// [`deaf_server`], and word once it has heard the request.
async fn heard_by_a_deaf_server() -> (String, oneshot::Receiver<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let address = listener.local_addr().expect("its own address");
    let (heard, hearing) = oneshot::channel();

    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.expect("the request");
        let mut discard = [0u8; 4096];
        let _ = socket.read(&mut discard).await;
        let _ = heard.send(());

        // the request was heard in full and gets no reply, ever
        tokio::time::sleep(Duration::from_secs(600)).await;
    });

    (format!("http://{address}"), hearing)
}

#[cfg(feature = "openai")]
#[tokio::test]
async fn a_model_that_never_answers_at_all_can_still_be_stopped() {
    let kernel = Kernel::new(Config::default());
    let (address, heard) = heard_by_a_deaf_server().await;
    kernel.set_provider(Arc::new(nachalnik_providers::OpenAiCompatible::new(
        "deaf",
        address,
        "no key needed",
    )));
    kernel.push(ContextItem::user("are you there?"));

    let running = tokio::spawn({
        let kernel = kernel.clone();
        async move { kernel.turn().await }
    });

    // once the request has been heard, so that the interrupt lands inside the send rather than
    // before it
    heard.await.expect("the server heard it");
    kernel.interrupt();

    let stopped = tokio::time::timeout(Duration::from_secs(5), running)
        .await
        .expect("the interrupt should reach a request whose answer has not started")
        .expect("the turn is not a panic");

    stopped.expect("an interrupted request is not a failed one");

    assert!(
        kernel.last_response().is_none_or(|r| r.content.is_none()),
        "a request that was never answered should not have produced any text"
    );
}

/// A model that has not answered is said so, through `take_notice`, while it is still being waited
/// for.
///
/// note: the notice is the only thing that tells a silence apart from a model thinking hard. On a
/// paused clock, so that the minute is not sat through.
#[cfg(feature = "openai")]
#[tokio::test(start_paused = true)]
async fn a_model_that_has_not_answered_is_said_so() {
    let provider = Arc::new(nachalnik_providers::OpenAiCompatible::new(
        "deaf",
        deaf_server().await,
        "no key needed",
    ));
    let kernel = Kernel::new(Config::default());
    kernel.set_provider(provider.clone());
    kernel.push(ContextItem::user("are you there?"));

    let waiting = tokio::time::timeout(Duration::from_secs(60), kernel.turn()).await;
    assert!(
        waiting.is_err(),
        "nothing answered, so the turn is still waiting"
    );
    let notice = provider.take_notice().expect("a minute of silence is news");
    assert!(
        notice.contains("deaf") && notice.contains("not answered"),
        "{notice}"
    );
}

#[cfg(feature = "gemini")]
#[tokio::test]
async fn the_other_dialect_is_watched_the_same_way() {
    // the two providers in this crate send their requests down different URLs with different
    // headers, and the watching was written into one of them. This one's `send` was a bare `?`:
    // a stall got neither the doubling a busy server gets nor any of the noticing a stream gets
    let kernel = Kernel::new(Config::default());
    let (address, heard) = heard_by_a_deaf_server().await;
    kernel.set_provider(Arc::new(nachalnik_providers::Gemini::new(
        "deaf",
        address,
        "no key needed",
    )));
    kernel.push(ContextItem::user("are you there?"));

    let running = tokio::spawn({
        let kernel = kernel.clone();
        async move { kernel.turn().await }
    });

    heard.await.expect("the server heard it");
    kernel.interrupt();

    tokio::time::timeout(Duration::from_secs(5), running)
        .await
        .expect("the interrupt should reach this dialect too")
        .expect("the turn is not a panic")
        .expect("an interrupted request is not a failed one");
}

/// A question about an endpoint that never answers gives up, in either dialect, rather than
/// holding whatever asked it.
///
/// note: a listing and a probe are not turns - nothing watches them for silence and no interrupt
/// reaches them - and they ran on a client with no timeout, so an endpoint that took the connection
/// and said nothing held a startup, a `/model` or a `/models` for ever. On a paused clock, so that
/// the bound is waited out without its real fifteen seconds; the guard around each is the same
/// clock, and without a bound the guard is what fires.
#[tokio::test(start_paused = true)]
async fn a_question_nobody_answers_gives_up() {
    #[cfg(feature = "openai")]
    use nachalnik::Provider as _;
    #[cfg(feature = "gemini")]
    use nachalnik_providers::Endpoint as _;

    #[cfg(feature = "openai")]
    {
        let asked = nachalnik_providers::OpenAiCompatible::new("deaf", deaf_server().await, "k");
        let listed = tokio::time::timeout(Duration::from_secs(60), asked.models())
            .await
            .expect("the listing waited for ever");
        assert!(listed.is_empty(), "{listed:?}");
        tokio::time::timeout(Duration::from_secs(600), asked.probe())
            .await
            .expect("the probe waited for ever");
        assert_eq!(asked.info().context_limit, None);
    }
    #[cfg(feature = "gemini")]
    {
        let asked = nachalnik_providers::Gemini::new("deaf", deaf_server().await, "k");
        let listed = tokio::time::timeout(Duration::from_secs(60), asked.models())
            .await
            .expect("the listing waited for ever");
        assert!(listed.is_empty(), "{listed:?}");
        tokio::time::timeout(Duration::from_secs(60), asked.probe())
            .await
            .expect("the probe waited for ever");
    }
}

/// Accepts one request and sends the headers of a whole answer, and then nothing of its body.
#[cfg(feature = "openai")]
async fn headers_only() -> (String, oneshot::Receiver<()>) {
    use tokio::io::AsyncWriteExt as _;

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let address = listener.local_addr().expect("its own address");
    let (reached, reaching) = oneshot::channel();

    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.expect("the request");
        let mut discard = [0u8; 4096];
        let _ = socket.read(&mut discard).await;
        let _ = socket
            .write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                  Content-Length: 4096\r\n\r\n",
            )
            .await;
        let _ = socket.flush().await;
        let _ = reached.send(());

        tokio::time::sleep(Duration::from_secs(600)).await;
    });

    (format!("http://{address}"), reaching)
}

/// A whole answer whose headers arrived and whose body has not can still be stopped.
///
/// note: the body was read in one `text()`, with nothing watching it - so the wait for an answer
/// that is written before it is sent, which is minutes, could not be interrupted, and a server
/// that stopped after its headers held the turn for as long as the client's own timeout, which
/// the default client does not have.
#[cfg(feature = "openai")]
#[tokio::test]
async fn a_whole_answer_that_never_arrives_can_still_be_stopped() {
    let kernel = Kernel::new(Config::default());
    let (address, reached) = headers_only().await;
    kernel.set_provider(Arc::new(
        nachalnik_providers::OpenAiCompatible::new("slow", address, "no key needed")
            .streaming(false),
    ));
    kernel.push(ContextItem::user("are you there?"));

    let running = tokio::spawn({
        let kernel = kernel.clone();
        async move { kernel.turn().await }
    });

    reached.await.expect("the server answered");
    tokio::time::sleep(MARGIN).await;
    kernel.interrupt();

    tokio::time::timeout(Duration::from_secs(5), running)
        .await
        .expect("the interrupt should reach a body that has not arrived")
        .expect("the turn is not a panic")
        .expect("an interrupted request is not a failed one");
}

/// Answers every request with a `429` asking to be left for half a minute, and counts them.
#[cfg(feature = "openai")]
async fn busy_server(
    requests: Arc<std::sync::atomic::AtomicUsize>,
) -> (String, oneshot::Receiver<()>) {
    use tokio::io::AsyncWriteExt as _;

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let address = listener.local_addr().expect("its own address");
    let (answered, answering) = oneshot::channel();
    let mut answered = Some(answered);

    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            requests.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let mut discard = [0u8; 4096];
            let _ = socket.read(&mut discard).await;
            let body = r#"{"error":{"message":"slow down","code":429}}"#;
            let _ = socket
                .write_all(
                    format!(
                        "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 30\r\n\
                         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                )
                .await;
            let _ = socket.shutdown().await;
            if let Some(answered) = answered.take() {
                let _ = answered.send(());
            }
        }
    });

    (format!("http://{address}"), answering)
}

/// A stop pressed while the provider waits out a busy server ends the wait, and sends nothing more.
///
/// note: the wait was one sleep for as long as the server asked - thirty seconds here - and the
/// request went out again at the end of it, stopped or not: answered, and paid for, by a turn that
/// somebody had already put down.
#[cfg(feature = "openai")]
#[tokio::test]
async fn a_stop_pressed_during_a_backoff_is_not_sent_again() {
    let requests = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let kernel = Kernel::new(Config::default());
    let (address, answered) = busy_server(requests.clone()).await;
    kernel.set_provider(Arc::new(nachalnik_providers::OpenAiCompatible::new(
        "busy",
        address,
        "no key needed",
    )));
    kernel.push(ContextItem::user("are you there?"));

    let running = tokio::spawn({
        let kernel = kernel.clone();
        async move { kernel.turn().await }
    });

    // once the first answer has gone back, and the wait has begun
    answered.await.expect("the server answered");
    tokio::time::sleep(MARGIN).await;
    kernel.interrupt();

    let stopped = tokio::time::timeout(Duration::from_secs(5), running)
        .await
        .expect("the interrupt should end a backoff")
        .expect("the turn is not a panic");
    stopped.expect("an interrupted request is not a failed one");
    assert_eq!(
        requests.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "a stopped request was sent again"
    );
}

/// A stream nobody answers is asked for once, and given up on after one try's wait.
///
/// note: it was sent again, on the reading that a stream's headers come before its first token and
/// so a stream with none is one the server has not started on. An endpoint that holds them until
/// the first token - ollama loading a model - had then been asked, and billed, four times. On a
/// paused clock, since the try waits out `PATIENCE`.
#[cfg(feature = "openai")]
#[tokio::test(start_paused = true)]
async fn a_stream_nobody_answers_is_asked_for_once() {
    let requests = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let kernel = Kernel::new(Config::default());
    kernel.set_provider(Arc::new(nachalnik_providers::OpenAiCompatible::new(
        "deaf",
        counting_deaf_server(requests.clone()).await,
        "no key needed",
    )));
    kernel.push(ContextItem::user("are you there?"));

    let failed = tokio::time::timeout(Duration::from_secs(3600), kernel.turn())
        .await
        .expect("it gave up");
    let said = failed
        .expect_err("an answer that never came is a failure")
        .to_string();
    assert_eq!(requests.load(std::sync::atomic::Ordering::SeqCst), 1);
    // and the error is one try's wait, not a count of tries there were none of
    assert!(said.contains("never answered; giving up after"), "{said}");
}

/// A provider given more patience waits that long for a stream that says nothing, and says how
/// long it waited.
///
/// note: two and a half minutes was fixed, and a free endpoint under load can hold a request in
/// its queue longer than that before answering it normally - so every request was given up on,
/// and the model was unusable though it would have answered. On a paused clock, as above.
#[cfg(feature = "openai")]
#[tokio::test(start_paused = true)]
async fn a_patient_provider_waits_as_long_as_it_was_told() {
    let requests = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let kernel = Kernel::new(Config::default());
    kernel.set_provider(Arc::new(
        nachalnik_providers::OpenAiCompatible::new(
            "deaf",
            counting_deaf_server(requests.clone()).await,
            "no key needed",
        )
        .with_patience(Duration::from_secs(300)),
    ));
    kernel.push(ContextItem::user("are you there?"));

    let mut turn = Box::pin(kernel.turn());
    assert!(
        tokio::time::timeout(Duration::from_secs(200), &mut turn)
            .await
            .is_err(),
        "it gave up before the patience it was given"
    );
    let said = tokio::time::timeout(Duration::from_secs(3600), turn)
        .await
        .expect("it gave up")
        .expect_err("an answer that never came is a failure")
        .to_string();
    assert!(said.contains("300s"), "{said}");
}

/// The other dialects, given their patience as every dialect is, wait as long too.
#[cfg(any(feature = "gemini", feature = "anthropic"))]
#[tokio::test(start_paused = true)]
async fn every_dialect_waits_as_long_as_it_was_told() {
    use nachalnik_providers::Dialect as _;

    async fn waits_for_300s(provider: Arc<dyn nachalnik::Provider>) {
        let kernel = Kernel::new(Config::default());
        kernel.set_provider(provider);
        kernel.push(ContextItem::user("are you there?"));

        let mut turn = Box::pin(kernel.turn());
        assert!(
            tokio::time::timeout(Duration::from_secs(200), &mut turn)
                .await
                .is_err(),
            "it gave up before the patience it was given"
        );
        let said = tokio::time::timeout(Duration::from_secs(3600), turn)
            .await
            .expect("it gave up")
            .expect_err("an answer that never came is a failure")
            .to_string();
        assert!(said.contains("300s"), "{said}");
    }

    #[cfg(feature = "gemini")]
    {
        let gemini = nachalnik_providers::Gemini::new("deaf", deaf_server().await, "k");
        gemini.set_patience(Duration::from_secs(300));
        waits_for_300s(Arc::new(gemini)).await;
    }
    #[cfg(feature = "anthropic")]
    {
        let anthropic = nachalnik_providers::Anthropic::new("deaf", deaf_server().await, "k");
        anthropic.set_patience(Duration::from_secs(300));
        waits_for_300s(Arc::new(anthropic)).await;
    }
}

/// Every dialect says a model is silent when it was told to, and not before.
#[tokio::test(start_paused = true)]
async fn every_dialect_mentions_a_silence_when_it_was_told_to() {
    use nachalnik_providers::Dialect;

    async fn mentions_it_at_60s(provider: impl Dialect + 'static) {
        let provider = Arc::new(provider);
        provider.set_notice_after(Duration::from_secs(60));
        let kernel = Kernel::new(Config::default());
        kernel.set_provider(provider.clone());
        kernel.push(ContextItem::user("are you there?"));

        let mut turn = Box::pin(kernel.turn());
        let _ = tokio::time::timeout(Duration::from_secs(50), &mut turn).await;
        assert_eq!(provider.take_notice(), None, "it was said too early");
        let _ = tokio::time::timeout(Duration::from_secs(15), &mut turn).await;
        let said = provider.take_notice().expect("the silence is mentioned");
        assert!(said.contains("has not answered for 60s"), "{said}");
    }

    #[cfg(feature = "openai")]
    {
        use nachalnik_providers::OpenAiCompatible;

        mentions_it_at_60s(OpenAiCompatible::new("deaf", deaf_server().await, "k")).await;
        mentions_it_at_60s(OpenAiCompatible::new("deaf", deaf_server().await, "k").responses(true))
            .await;
    }
    #[cfg(feature = "gemini")]
    mentions_it_at_60s(nachalnik_providers::Gemini::new(
        "deaf",
        deaf_server().await,
        "k",
    ))
    .await;
    #[cfg(feature = "anthropic")]
    mentions_it_at_60s(nachalnik_providers::Anthropic::new(
        "deaf",
        deaf_server().await,
        "k",
    ))
    .await;
}

/// A client whose DNS never answers, so that every attempt fails before a connection is made.
///
/// note: a resolver that hangs rather than one that fails, because the answer has to be the one a
/// loaded resolver gives: `is_timeout` and `is_connect` both true, which is what
/// `worth_waiting_out` reads and what `may_have_been_heard` reads it not to be. A name that did
/// not resolve would be `is_dns` instead, which is a definite answer and a different path. No
/// socket is involved, and none can be: this is the failure before one would be opened.
#[cfg(feature = "openai")]
#[derive(Clone, Copy)]
struct SilentResolver;

#[cfg(feature = "openai")]
impl reqwest::dns::Resolve for SilentResolver {
    fn resolve(&self, _: reqwest::dns::Name) -> reqwest::dns::Resolving {
        Box::pin(std::future::pending())
    }
}

/// A connection that never reached anybody is asked again, and then given up on.
///
/// note: a connect timeout is the one failure certain not to have reached a server, so sending it
/// again cannot pay for it twice - a timeout after connecting may be a server already working on
/// the request. On a paused clock, since the doublings between tries are waited out on tokio's.
#[cfg(feature = "openai")]
#[tokio::test(start_paused = true)]
async fn a_connection_never_made_is_asked_again_and_then_given_up_on() {
    let provider = Arc::new(
        nachalnik_providers::OpenAiCompatible::new(
            "unreachable",
            "http://nowhere.invalid/v1",
            "no key needed",
        )
        .with_client(
            reqwest::Client::builder()
                .dns_resolver(Arc::new(SilentResolver))
                // under the stream's own patience, so that what ends each try is the transport's
                // connect timeout rather than the silence
                .connect_timeout(Duration::from_secs(30))
                .build()
                .expect("a client"),
        ),
    );
    let kernel = Kernel::new(Config::default());
    kernel.set_provider(provider.clone());
    kernel.push(ContextItem::user("are you there?"));

    let failed = tokio::time::timeout(Duration::from_secs(3600), kernel.turn())
        .await
        .expect("it gave up")
        .expect_err("a connection that was never made is a failure");

    // asked again, and then given up on: how many tries is the crate's own figure
    assert!(
        provider.attempts() > 1,
        "a connection that was never made is worth another try"
    );
    assert!(
        failed.to_string().contains("Connect"),
        "and it says what it was: {failed}"
    );
}

/// Takes every request, counts it, and never answers any.
#[cfg(feature = "openai")]
async fn counting_deaf_server(requests: Arc<std::sync::atomic::AtomicUsize>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let address = listener.local_addr().expect("its own address");

    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((mut socket, _)) = listener.accept().await {
            requests.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let mut discard = [0u8; 4096];
            let _ = socket.read(&mut discard).await;
            held.push(socket);
        }
    });

    format!("http://{address}")
}

/// A whole answer that has not arrived is not asked for again: its headers come with its last
/// token, so no answer yet is a model still writing one.
///
/// note: it was taken for a busy server and sent again three times, each a whole generation
/// billed, and failed anyway once the last had waited as long as the first. On a paused clock,
/// since what is waited out is `WHOLE_ANSWER`, ten minutes a try.
#[cfg(feature = "openai")]
#[tokio::test(start_paused = true)]
async fn a_whole_answer_still_being_written_is_asked_for_once() {
    // and the same where the client's own timeout ends the wait first, which reaches the provider
    // as a transport error rather than as a silence it counted
    for timeout in [None, Some(Duration::from_secs(30))] {
        let requests = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let kernel = Kernel::new(Config::default());
        let mut provider = nachalnik_providers::OpenAiCompatible::new(
            "thinking",
            counting_deaf_server(requests.clone()).await,
            "no key needed",
        )
        .streaming(false);
        if let Some(timeout) = timeout {
            provider =
                provider.with_client(nachalnik_providers::OpenAiCompatible::client_with(timeout));
        }
        kernel.set_provider(Arc::new(provider));
        kernel.push(ContextItem::user("think hard"));

        let failed = tokio::time::timeout(Duration::from_secs(3600), kernel.turn())
            .await
            .expect("it gave up");
        assert!(failed.is_err(), "an answer that never came is a failure");
        assert_eq!(
            requests.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "it was asked for again, client timeout: {timeout:?}"
        );
    }
}

/// Sends a stream's headers, and then a byte at a time with no newline for as long as it is read.
#[cfg(feature = "openai")]
async fn trickling_server() -> (String, oneshot::Receiver<()>) {
    use tokio::io::AsyncWriteExt as _;

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let address = listener.local_addr().expect("its own address");
    let (reached, reaching) = oneshot::channel();
    let mut reached = Some(reached);

    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.expect("the request");
        let mut discard = [0u8; 4096];
        let _ = socket.read(&mut discard).await;
        let _ = socket
            .write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
                  Transfer-Encoding: chunked\r\n\r\n",
            )
            .await;
        while socket.write_all(b"1\r\nx\r\n").await.is_ok() {
            let _ = socket.flush().await;
            if let Some(reached) = reached.take() {
                let _ = reached.send(());
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    });

    (format!("http://{address}"), reaching)
}

/// A stream that trickles without ever ending a line can still be stopped.
///
/// note: the interrupt was asked in the quiet and between lines, and this is neither: every byte
/// resets the silence watch and none of them ends a line, so escape did nothing for as long as the
/// server went on trickling.
#[cfg(feature = "openai")]
#[tokio::test]
async fn a_stream_that_never_ends_a_line_can_still_be_stopped() {
    let kernel = Kernel::new(Config::default());
    let (address, reached) = trickling_server().await;
    kernel.set_provider(Arc::new(nachalnik_providers::OpenAiCompatible::new(
        "trickle",
        address,
        "no key needed",
    )));
    kernel.push(ContextItem::user("are you there?"));

    let running = tokio::spawn({
        let kernel = kernel.clone();
        async move { kernel.turn().await }
    });
    reached.await.expect("the server began trickling");
    tokio::time::sleep(MARGIN).await;
    kernel.interrupt();

    tokio::time::timeout(Duration::from_secs(5), running)
        .await
        .expect("the interrupt should reach a stream that trickles")
        .expect("the turn is not a panic")
        .expect("an interrupted request is not a failed one");
}

/// Sends a stream's headers, one event if asked for, and then more than this crate reads of one
/// response: as one line that never ends, or as lines none of which is an event.
#[cfg(feature = "openai")]
async fn endless(first: bool, lines: bool) -> String {
    use tokio::io::AsyncWriteExt as _;

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let address = listener.local_addr().expect("its own address");

    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.expect("the request");
        let mut discard = [0u8; 4096];
        let _ = socket.read(&mut discard).await;
        let _ = socket
            .write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
                  Transfer-Encoding: chunked\r\n\r\n",
            )
            .await;
        if first {
            let event = b"data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hi\"}}]}\n\n";
            let framed = [
                format!("{:x}\r\n", event.len()).into_bytes(),
                event.to_vec(),
                b"\r\n".to_vec(),
            ]
            .concat();
            let _ = socket.write_all(&framed).await;
        }
        // note: not a power of two, so that the ceiling is passed rather than met exactly
        let mut chunk = vec![b'x'; (1 << 20) + 1];
        if lines {
            chunk[1 << 20] = b'\n';
        }
        let framed = [
            format!("{:x}\r\n", chunk.len()).into_bytes(),
            chunk,
            b"\r\n".to_vec(),
        ]
        .concat();
        // a little past the ceiling and then held open, so that a reader with no ceiling waits
        // rather than reading until the machine runs out
        for _ in 0..80 {
            if socket.write_all(&framed).await.is_err() {
                return;
            }
        }
        tokio::time::sleep(Duration::from_secs(600)).await;
    });

    format!("http://{address}")
}

/// A line that never ends is not held for ever: past the ceiling, a stream that has said nothing
/// is refused with a sentence, and one that has keeps what it said, as a stream cut off does.
#[cfg(feature = "openai")]
#[tokio::test]
async fn a_line_that_never_ends_is_not_read_for_ever() {
    for first in [false, true] {
        let kernel = Kernel::new(Config::default());
        kernel.set_provider(Arc::new(nachalnik_providers::OpenAiCompatible::new(
            "endless",
            endless(first, false).await,
            "no key needed",
        )));
        kernel.push(ContextItem::user("are you there?"));

        let ended = tokio::time::timeout(Duration::from_secs(60), kernel.turn())
            .await
            .unwrap_or_else(|_| panic!("it read for ever, with an event first: {first}"));
        match first {
            false => {
                let said = ended
                    .expect_err("nothing but a line is a failure")
                    .to_string();
                assert!(said.contains("MiB"), "{said}");
            }
            true => {
                ended.expect("what arrived before the line is kept");
                let kept = kernel.last_response().expect("a response");
                assert_eq!(
                    kept.content
                        .as_ref()
                        .map(|it| it.to_text().into_owned())
                        .as_deref(),
                    Some("hi")
                );
            }
        }
    }
}

/// A body of lines that are not events, and a whole answer, are not held for ever either: past the
/// ceiling each is refused with a sentence.
///
/// note: neither has a line left unended for the check above to find. A body that never was a
/// stream is kept whole for as long as nothing in it is an event, and a whole answer is kept until
/// it ends, so each has its own ceiling.
#[cfg(feature = "openai")]
#[tokio::test]
async fn a_body_that_is_not_a_stream_is_not_read_for_ever() {
    for streaming in [true, false] {
        let kernel = Kernel::new(Config::default());
        kernel.set_provider(Arc::new(
            nachalnik_providers::OpenAiCompatible::new(
                "endless",
                endless(false, true).await,
                "no key needed",
            )
            .streaming(streaming),
        ));
        kernel.push(ContextItem::user("are you there?"));

        let said = tokio::time::timeout(Duration::from_secs(60), kernel.turn())
            .await
            .unwrap_or_else(|_| panic!("it read for ever, streaming: {streaming}"))
            .expect_err("more than is read is a failure")
            .to_string();
        assert!(said.contains("MiB"), "streaming: {streaming}: {said}");
    }
}

/// Accepts one request, answers it with a stream's headers and `body`, and then holds the socket
/// open saying nothing - no `[DONE]` and no close.
#[cfg(feature = "openai")]
async fn held_open(body: &'static str) -> String {
    use tokio::io::AsyncWriteExt as _;

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let address = listener.local_addr().expect("its own address");

    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.expect("the request");
        let mut discard = [0u8; 16384];
        let _ = socket.read(&mut discard).await;
        let _ = socket
            .write_all(
                format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n{body}")
                    .as_bytes(),
            )
            .await;
        let _ = socket.flush().await;
        tokio::time::sleep(Duration::from_secs(3600)).await;
    });

    format!("http://{address}")
}

/// A stream that goes quiet keeps what it said: a finished answer is the answer once the quiet is
/// worth mentioning, and one quiet mid-answer is cut off once the stall watch gives up.
///
/// note: both were thrown away. A server that sent the finish and the usage and then neither
/// `[DONE]` nor a close sat out the whole stall bound and was reported as a failure, with no turn
/// and no usage; a stall part-way through lost what had streamed. On a paused clock, so that the
/// bound is not sat through.
#[cfg(feature = "openai")]
#[tokio::test(start_paused = true)]
async fn a_stream_that_goes_quiet_keeps_what_it_said() {
    for (body, stop, within) in [
        (
            "data: {\"choices\":[{\"delta\":{\"content\":\"all of it\"}}]}\n\n\
             data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n\
             data: {\"choices\":[],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":2}}\n\n",
            nachalnik::StopReason::EndTurn,
            Duration::from_secs(30),
        ),
        (
            "data: {\"choices\":[{\"delta\":{\"content\":\"all of it\"}}]}\n\n",
            nachalnik::StopReason::Other("cut off".to_owned()),
            Duration::from_secs(600),
        ),
    ] {
        let kernel = Kernel::new(Config::default());
        kernel.set_provider(Arc::new(nachalnik_providers::OpenAiCompatible::new(
            "quiet",
            held_open(body).await,
            "no key needed",
        )));
        kernel.push(ContextItem::user("are you there?"));

        tokio::time::timeout(within, kernel.step())
            .await
            .unwrap_or_else(|_| panic!("still waiting after {within:?}, expecting {stop:?}"))
            .unwrap_or_else(|e| panic!("what arrived is kept, expecting {stop:?}: {e}"));
        let kept = kernel.last_response().expect("a response");
        assert_eq!(
            kept.content.as_ref().map(|it| it.to_text().into_owned()),
            Some("all of it".to_owned())
        );
        assert_eq!(kept.stop, stop);
        if stop == nachalnik::StopReason::EndTurn {
            assert_eq!(kept.usage.and_then(|usage| usage.input_tokens), Some(3));
        }
    }
}

/// Answers one request with a stream's headers and `first`, says nothing for `pause`, sends
/// `then`, and holds the socket open - no `[DONE]` and no close.
#[cfg(feature = "openai")]
async fn paused(first: &'static str, pause: Duration, then: &'static str) -> String {
    use tokio::io::AsyncWriteExt as _;

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let address = listener.local_addr().expect("its own address");

    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.expect("the request");
        let mut discard = [0u8; 16384];
        let _ = socket.read(&mut discard).await;
        let _ = socket
            .write_all(
                format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n{first}")
                    .as_bytes(),
            )
            .await;
        let _ = socket.flush().await;
        tokio::time::sleep(pause).await;
        let _ = socket.write_all(then.as_bytes()).await;
        let _ = socket.flush().await;
        tokio::time::sleep(Duration::from_secs(3600)).await;
    });

    format!("http://{address}")
}

/// A finish is not the end of the stream while the usage that follows it is still on its way.
///
/// note: what may follow a finish is the usage, and an ordinary pause before it - two seconds,
/// well under the quiet worth mentioning - is waited out, so the turn keeps what it cost. On a
/// paused clock, so that the quiet after it is not sat through.
#[cfg(feature = "openai")]
#[tokio::test(start_paused = true)]
async fn a_finish_waits_out_an_ordinary_pause_for_the_usage() {
    let kernel = Kernel::new(Config::default());
    kernel.set_provider(Arc::new(nachalnik_providers::OpenAiCompatible::new(
        "paused",
        paused(
            "data: {\"choices\":[{\"delta\":{\"content\":\"all of it\"},\
             \"finish_reason\":\"stop\"}]}\n\n",
            Duration::from_secs(2),
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":2}}\n\n",
        )
        .await,
        "no key needed",
    )));
    kernel.push(ContextItem::user("are you there?"));

    tokio::time::timeout(Duration::from_secs(60), kernel.step())
        .await
        .expect("the quiet after the usage ends the wait")
        .expect("an answer");
    let kept = kernel.last_response().expect("a response");
    assert_eq!(kept.usage.and_then(|usage| usage.input_tokens), Some(3));
}

/// A finished answer on a connection left open ends after the usual ten seconds, however late or
/// early the silence notice is set to come, and with no notice about it.
///
/// note: the two were one figure, so a notice put off for two minutes would have held every turn
/// from such a server for two minutes.
#[cfg(feature = "openai")]
#[tokio::test(start_paused = true)]
async fn a_finished_answer_does_not_wait_for_the_silence_notice() {
    for notice_after in [0, 1, 120] {
        let provider = Arc::new(
            nachalnik_providers::OpenAiCompatible::new(
                "paused",
                paused(
                    "data: {\"choices\":[{\"delta\":{\"content\":\"all of it\"},\
                     \"finish_reason\":\"stop\"}]}\n\n",
                    Duration::from_secs(5),
                    "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":2}}\n\n",
                )
                .await,
                "no key needed",
            )
            .with_notice_after(Duration::from_secs(notice_after)),
        );
        let kernel = Kernel::new(Config::default());
        kernel.set_provider(provider.clone());
        kernel.push(ContextItem::user("are you there?"));

        tokio::time::timeout(Duration::from_secs(30), kernel.step())
            .await
            .expect("the quiet after the usage ends the wait")
            .expect("an answer");
        let kept = kernel.last_response().expect("a response");
        assert_eq!(kept.usage.and_then(|usage| usage.input_tokens), Some(3));
        assert_eq!(provider.take_notice(), None);
    }
}

/// A stream that never says anything at all is a stall, and is reported as one.
///
/// note: with nothing arrived there is nothing to keep, so the stall watch giving up is the turn's
/// failure, in its own words. On a paused clock, so that the bound is not sat through.
#[cfg(feature = "openai")]
#[tokio::test(start_paused = true)]
async fn a_stream_that_never_says_anything_is_a_stall() {
    let kernel = Kernel::new(Config::default());
    kernel.set_provider(Arc::new(nachalnik_providers::OpenAiCompatible::new(
        "silent",
        held_open("").await,
        "no key needed",
    )));
    kernel.push(ContextItem::user("are you there?"));

    let failed = tokio::time::timeout(Duration::from_secs(600), kernel.step())
        .await
        .expect("the stall watch gives up")
        .expect_err("nothing arrived to keep");
    assert!(
        failed.to_string().contains("said nothing for 150s"),
        "{failed}"
    );
}

/// A Responses stream stopped after the server said the response exists, and before it said any of
/// it, stops as a turn that was stopped.
///
/// note: `response.created` is an event the reader has seen, so the reader hands it on as a stream
/// that was interrupted - and the Responses dialect, finding no item started, read that as a
/// stream that was never one, and failed the turn with a red line for doing what it was told.
#[cfg(feature = "openai")]
#[tokio::test]
async fn a_responses_stream_stopped_after_its_preface_is_not_a_failure() {
    use tokio::io::AsyncWriteExt as _;

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let address = listener.local_addr().expect("its own address");
    let (reached, reaching) = oneshot::channel();
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.expect("the request");
        let mut discard = [0u8; 65536];
        let _ = socket.read(&mut discard).await;
        let event = "event: response.created\n\
                     data: {\"type\":\"response.created\",\"response\":{\"id\":\"r\",\"status\":\"in_progress\"}}\n\n";
        let _ = socket
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
                     Transfer-Encoding: chunked\r\n\r\n{:x}\r\n{event}\r\n",
                    event.len()
                )
                .as_bytes(),
            )
            .await;
        let _ = socket.flush().await;
        let _ = reached.send(());
        tokio::time::sleep(Duration::from_secs(600)).await;
    });

    let kernel = Kernel::new(Config::default());
    kernel.set_provider(Arc::new(
        nachalnik_providers::OpenAiCompatible::new("m", format!("http://{address}"), "k")
            .responses(true),
    ));
    kernel.push(ContextItem::user("are you there?"));
    let running = tokio::spawn({
        let kernel = kernel.clone();
        async move { kernel.turn().await }
    });

    reaching.await.expect("the server answered");
    tokio::time::sleep(MARGIN).await;
    kernel.interrupt();

    let stopped = tokio::time::timeout(Duration::from_secs(5), running)
        .await
        .expect("the interrupt should reach the stream")
        .expect("the turn is not a panic");
    stopped.expect("an interrupted request is not a failed one");
}

/// A turn the server has finished is kept as finished when a stop lands while the connection is
/// still open after it.
///
/// note: an endpoint can send its finish and hold the stream open a while before `[DONE]` or the
/// usage. A stop pressed in that pause was taken as the answer cut short, and the server's own
/// finish was written over with `interrupted`.
#[cfg(feature = "openai")]
#[tokio::test]
async fn a_stop_after_the_server_finished_does_not_unfinish_the_turn() {
    use tokio::io::AsyncWriteExt as _;

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let address = listener.local_addr().expect("its own address");
    let (reached, reaching) = oneshot::channel();
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.expect("the request");
        let mut discard = [0u8; 16384];
        let _ = socket.read(&mut discard).await;
        let _ = socket
            .write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n\
                  data: {\"choices\":[{\"delta\":{\"content\":\"all of it\"},\
                  \"finish_reason\":\"stop\"}]}\n\n",
            )
            .await;
        let _ = socket.flush().await;
        let _ = reached.send(());
        // and nothing after the finish, not even `[DONE]`
        tokio::time::sleep(Duration::from_secs(600)).await;
    });

    let kernel = Kernel::new(Config::default());
    kernel.set_provider(Arc::new(nachalnik_providers::OpenAiCompatible::new(
        "finished",
        format!("http://{address}"),
        "no key needed",
    )));
    kernel.push(ContextItem::user("say it"));
    let running = tokio::spawn({
        let kernel = kernel.clone();
        async move { kernel.turn().await }
    });

    reaching.await.expect("the server answered");
    tokio::time::sleep(MARGIN).await;
    kernel.interrupt();
    tokio::time::timeout(Duration::from_secs(5), running)
        .await
        .expect("the stop should reach a stream held open")
        .expect("the turn is not a panic")
        .expect("a stopped turn is not a failed one");

    let response = kernel.last_response().expect("the answer that came");
    assert_eq!(
        response
            .content
            .as_ref()
            .map(|it| it.to_text().into_owned())
            .as_deref(),
        Some("all of it")
    );
    assert_eq!(response.stop, nachalnik::StopReason::EndTurn);
}

/// A stream that breaks off mid-answer is said to have, with what the transport said was wrong.
///
/// note: the transport's own words for a body cut short are only `error decoding response body`;
/// the cause beneath them is what says the connection closed. The notice used to stop at the first.
#[cfg(feature = "openai")]
#[tokio::test]
async fn a_stream_cut_off_mid_answer_says_why() {
    use tokio::io::AsyncWriteExt as _;

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let address = listener.local_addr().expect("its own address");
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.expect("the request");
        let mut discard = [0u8; 16384];
        let _ = socket.read(&mut discard).await;
        let event = "data: {\"choices\":[{\"delta\":{\"content\":\"half\"}}]}\n\n";
        let _ = socket
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
                     Transfer-Encoding: chunked\r\n\r\n{:x}\r\n{event}\r\n",
                    event.len()
                )
                .as_bytes(),
            )
            .await;
        let _ = socket.flush().await;
        // and the connection closes with the body unfinished
    });

    let provider = Arc::new(nachalnik_providers::OpenAiCompatible::new(
        "broken",
        format!("http://{address}"),
        "no key needed",
    ));
    let kernel = Kernel::new(Config::default());
    kernel.set_provider(provider.clone());
    kernel.push(ContextItem::user("say it"));

    kernel.turn().await.expect("what arrived is kept");
    let notice = provider.take_notice().expect("a cut-off answer is news");
    assert!(notice.contains("cut off mid-answer"), "{notice}");
    assert!(
        notice.contains("error reading a body from connection"),
        "the cause is said: {notice}"
    );
}
