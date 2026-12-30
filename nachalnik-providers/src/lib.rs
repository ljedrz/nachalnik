//! Providers for the [`nachalnik`] agent runtime: somebody else's HTTP API, read carefully.
//!
//! The runtime ships no provider and never will: it has no network, and a kernel that opened a
//! socket would have an opinion about who you talk to. Without this crate every adopter would write
//! the same streamed HTTP client before asking a model anything.
//!
//! Everything in here is an [`Endpoint`]: an address, a key, a model identifier, a listing, and
//! something to say when the server is slow. What splits the crate in two is whether the model
//! behind it answers in *turns*.
//!
//! A [`Dialect`] does. It implements [`nachalnik::Provider`], so a kernel can be handed one and a
//! session is what comes out. There are three, each behind the feature of the same name, and
//! `openai` is on by default:
//!
//! - [`openai`] - `POST /chat/completions`, `choices[].delta`, tool calls assembled from fragments.
//!   What llama.cpp, ollama, vLLM, LM Studio and most hosted services speak. With
//!   [`OpenAiCompatible::responses`], OpenAI's Responses API instead: ordered items, and a
//!   reasoning model's thinking sealed and sent back rather than redone every turn.
//! - [`gemini`] - Google's own `generateContent`: `candidates[].content.parts`, whole calls, and
//!   ordered `thought` parts, which is the dialect [`nachalnik::Content::Blocks`] was built for.
//! - [`anthropic`] - Anthropic's Messages API: typed blocks, whole calls whose arguments stream in
//!   fragments, and signed thinking that has to go back as it came. OpenRouter speaks it too.
//!
//! An `Endpoint` that is not a `Dialect` answers something other than a turn, and there is no
//! kernel in its path at all:
//!
//! - [`system1`] - System One models, behind the `system1` feature: on an engine of one's own or a
//!   hosted service, wherever it answers the same route. Typed questions put to a state and
//!   answered with probabilities: no text, no tool calls, nothing to stream. It is for the
//!   decisions a program makes *around* a conversation rather than the conversation itself.
//!
//! ```no_run
//! # use std::sync::Arc;
//! # use nachalnik::{Config, Kernel};
//! # #[cfg(feature = "openai")]
//! # use nachalnik_providers::OpenAiCompatible;
//! # #[cfg(feature = "openai")]
//! # async fn go() -> Result<(), nachalnik::BoxError> {
//! // a llama-server on this machine, which checks no key
//! let provider = Arc::new(OpenAiCompatible::new(
//!     "qwen3-coder",
//!     "http://127.0.0.1:8080/v1",
//!     "",
//! ));
//! provider.probe().await;
//!
//! let kernel = Kernel::new(Config::default());
//! kernel.set_provider(provider);
//! # Ok(())
//! # }
//! ```
//!
//! note: nothing in this crate reads the environment. Where requests go, which key pays and what
//! limit to measure against are the caller's to decide and say: a library that quietly picked up
//! `OPENAI_API_KEY` would spend somebody's money on a variable exported for another reason.
//! [`OpenAiCompatible::new`] takes the address and the key, and
//! [`OpenAiCompatible::with_context_limit`] a limit to use instead of the advertised one.
//!
//! note: every dialect reports fragments through a [`nachalnik::DeltaSink`] and prints nothing: the
//! screen belongs to whoever owns it.

#![deny(unsafe_code)]
#![deny(missing_docs)]

use std::ops::RangeInclusive;

#[cfg(any(feature = "anthropic", feature = "gemini", feature = "openai"))]
use nachalnik::BoxError;
use nachalnik::{Overrun, TooLong};

mod endpoint;

/// How many times a request is sent when the server says it is busy, including the first attempt.
///
/// note: counted per request, not on the provider. A counter every request draws from and any of
/// them resets gives concurrent requests against a busy endpoint one allowance between them, so a
/// request can fail its first attempt and give up without being retried at all.
///
/// note: here rather than in `waiting`, because the System One client asks as often as a dialect
/// does and is built without either of them.
#[cfg(any(
    feature = "anthropic",
    feature = "gemini",
    feature = "openai",
    feature = "system1"
))]
pub(crate) const RETRIES: usize = 4;

/// How long a question about an endpoint is given: a listing of its models, or a probe for a
/// model's context limit.
///
/// note: its own bound, because none of these is a turn. A turn is watched for silence and stopped
/// by an interrupt. A startup, a `/model` or a `/models` awaits these with nothing watching, on a
/// client that may have no timeout. An endpoint that takes the connection and never answers would
/// hold whatever is waiting on it for ever. A timed-out question answers nothing, or no limit.
#[cfg(any(feature = "anthropic", feature = "openai", feature = "gemini"))]
pub(crate) const ASKING: std::time::Duration = std::time::Duration::from_secs(15);
#[cfg(any(
    feature = "anthropic",
    feature = "gemini",
    feature = "openai",
    feature = "system1"
))]
mod markup;

#[cfg(feature = "anthropic")]
pub mod anthropic;
#[cfg(any(feature = "anthropic", feature = "openai", feature = "system1"))]
mod attribution;
#[cfg(feature = "conformance")]
pub mod conformance;

#[cfg(feature = "gemini")]
pub mod gemini;
#[cfg(feature = "openai")]
pub mod openai;
#[cfg(any(feature = "anthropic", feature = "gemini", feature = "openai"))]
pub(crate) mod reading;
#[cfg(feature = "system1")]
pub mod system1;
#[cfg(any(feature = "anthropic", feature = "gemini", feature = "openai"))]
pub(crate) mod waiting;

#[cfg(feature = "anthropic")]
pub use crate::anthropic::Anthropic;
#[cfg(any(feature = "anthropic", feature = "openai", feature = "system1"))]
pub use crate::attribution::Attribution;
pub use crate::endpoint::{Dialect, Endpoint, Published};
#[cfg(feature = "gemini")]
pub use crate::gemini::Gemini;
#[cfg(feature = "openai")]
pub use crate::openai::OpenAiCompatible;
#[cfg(feature = "system1")]
pub use crate::system1::SystemOne;

/// A transport failure, with every cause under it.
///
/// note: the error's own line shows only its category and the URL - `error sending request for url
/// (…)`, or `builder error` - and the part a person can act on, `Connection refused` or `relative
/// URL without a base`, is further down the chain. The kernel records an error as its `Display`, so
/// a cause left in the chain is not shown. A layer that already repeats the one under it is not
/// repeated again.
#[cfg(any(
    feature = "anthropic",
    feature = "gemini",
    feature = "openai",
    feature = "system1"
))]
pub(crate) fn with_causes(e: &(dyn std::error::Error + 'static)) -> String {
    let mut said = e.to_string();
    let mut cause = e.source();
    while let Some(under) = cause {
        let words = under.to_string();
        if !said.contains(&words) {
            said.push_str(": ");
            said.push_str(&words);
        }
        cause = under.source();
    }

    said
}

/// Whether an error means an account is out of free requests for the day, rather than having hit a
/// momentary upstream limit.
///
/// note: both are the same HTTP status, and the difference matters to whoever is deciding what to
/// do next. The first is worth skipping over - it will still be true in a minute - and the second
/// is worth waiting out. A provider here already refuses to sit through a `Retry-After` longer than
/// a minute for the same reason; this is for a caller reading the error afterwards and deciding
/// whether the rest of a run is worth attempting.
pub fn out_of_quota(error: &str) -> bool {
    error.contains("per-day") || error.contains("daily")
}

/// Reads a server's complaint that a request was longer than the model takes, against what the
/// caller already knows the model takes.
///
/// note: the wordings differ per vendor and the arithmetic does not, so this reads the numbers
/// rather than the sentence, and reads exactly one of them: the request, the largest token count a
/// complaint of this kind can name. The limit is not taken from the prose. In
/// `you requested about 92674 tokens (92174 of text input, 500 in the output)`, against a model
/// that takes 65536, the second-largest number is neither of the two, and the difference is what
/// somebody would be told to free.
///
/// note: `limit` is what makes the reading safe: a refusal for length names a request larger than
/// the model takes, and nothing else in the sentence is larger than the limit. Without one, a
/// message naming a single number is left alone, because that number could be the request or the
/// limit, and reading it the wrong way round calibrates a counter down on its way to a refusal.
///
/// note: the sentence has to name the limit, which is the one thing that says it counts in the same
/// units as the session reading it. An aggregator normalises token counts into its own tokenizer
/// and enforces its own window, but the model behind it refuses in its native one, and both
/// refusals arrive from the same address for the same model id. The aggregator's refusal names the
/// limit the session measures against and a request close to the session's own count, which is a
/// correction worth having. The upstream's refusal names neither, because it is another tokenizer's
/// count of the same bytes. Reading it would tell somebody to free tokens that were never there,
/// and teach the counter a scale this session is not held to. An unread refusal is still the
/// server's own sentence, which names the problem in words.
pub fn too_long(said: &str, limit: Option<u64>) -> Option<TooLong> {
    /// What names this kind of refusal, whoever phrased it.
    const COMPLAINTS: [&str; 6] = [
        "context length",
        "context_length",
        "context size",
        "too long",
        "token count",
        "tokens allowed",
    ];
    /// What a token count can be, either side of it. The upper bound is what keeps an identifier
    /// out of the reading.
    const PLAUSIBLE: RangeInclusive<u64> = 256..=100_000_000;
    /// Beyond which a number is something other than a request that overshot.
    const OVERSHOT_BY: u64 = 1_000;

    let lowered = said.to_lowercase();
    if !COMPLAINTS.iter().any(|which| lowered.contains(which)) {
        return None;
    }

    let mut numbers: Vec<u64> = said
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|run| run.parse().ok())
        .filter(|number| PLAUSIBLE.contains(number))
        .collect();

    numbers.sort_unstable();
    numbers.dedup();

    let tokens = numbers.pop()?;
    let read = match limit {
        Some(limit) => {
            numbers.contains(&limit) && tokens > limit && tokens < limit.saturating_mul(OVERSHOT_BY)
        }
        // nothing to check it against, so the sentence has to name a second figure for the
        // largest to be the request rather than the only number in it
        None => !numbers.is_empty(),
    };

    read.then(|| TooLong {
        overrun: Overrun { tokens, limit },
        said: said.to_owned(),
    })
}

/// The error a refused request becomes, reading a complaint about its length as one.
///
/// note: every dialect here ends at the same line: a sentence from a server, boxed and returned.
/// This is that line, so the one refusal a session can act on arrives as [`TooLong`] rather than as
/// prose. `TooLong` prints what the server said and nothing else.
#[cfg(any(feature = "anthropic", feature = "gemini", feature = "openai"))]
pub(crate) fn refused(said: String, limit: Option<usize>) -> BoxError {
    match too_long(&said, limit.map(|limit| limit as u64)) {
        Some(too_long) => too_long.into(),
        None => said.into(),
    }
}

/// A count of tokens an endpoint published, as a `usize`.
///
/// note: saturated rather than cast. On a 32-bit target a figure past `u32::MAX` wraps to a small
/// one, and a listing's window read that way refuses every request as too long.
#[cfg(any(feature = "anthropic", feature = "gemini", feature = "openai"))]
pub(crate) fn tokens(count: u64) -> usize {
    usize::try_from(count).unwrap_or(usize::MAX)
}

/// A call, from the text the model wrote for its arguments.
///
/// note: nothing written means no arguments, which is how a server spells a call to a tool that
/// takes none. Read as JSON it failed, so the model was told its arguments were invalid and sent
/// the same correct call again. Text that is not a JSON object is kept as written on
/// [`ToolCall::unparsed`](nachalnik::ToolCall::unparsed): the kernel answers the call saying so,
/// rather than a tool running on nothing, and the call goes back to the model empty rather than
/// wrapped in a shape of ours that it would copy.
#[cfg(any(feature = "anthropic", feature = "openai"))]
pub(crate) fn called(
    id: impl Into<nachalnik::ToolCallId>,
    name: impl Into<String>,
    written: &str,
) -> nachalnik::ToolCall {
    match written.trim() {
        "" => nachalnik::ToolCall::new(id, name, serde_json::json!({})),
        trimmed => match serde_json::from_str::<serde_json::Value>(trimmed) {
            Ok(args @ serde_json::Value::Object(_)) => nachalnik::ToolCall::new(id, name, args),
            _ => nachalnik::ToolCall::unparsed(id, name, written),
        },
    }
}

/// Whether a listed identifier names the model being asked about, allowing for the decorations a
/// listing adds: Google's `models/` prefix and ollama's implicit `:latest` tag.
pub fn same_model(listed: &str, model: &str) -> bool {
    listed == model
        || listed.strip_prefix("models/") == Some(model)
        || listed.strip_suffix(":latest") == Some(model)
}

/// Three names from a listing, and an ellipsis where there are more.
///
/// note: three, because an endpoint that lists hundreds (OpenRouter does) would put every name on
/// one line, leaving someone who mistyped a name nothing to correct it by.
#[cfg(any(
    feature = "anthropic",
    feature = "gemini",
    feature = "openai",
    feature = "system1"
))]
pub(crate) fn some_of(listed: &[String]) -> String {
    let some: Vec<&str> = listed.iter().take(3).map(String::as_str).collect();
    match listed.len() > some.len() {
        true => format!("{}, …", some.join(", ")),
        false => some.join(", "),
    }
}

/// The message when the model is not listed, and nothing when it is or the list is empty, which is
/// no evidence either way.
///
/// note: nothing for an empty model either. An empty name is a session that has not picked a model,
/// which the program already says in its own words. Treating it as unlisted says ` ` is not served
/// on every `/restart` and `/endpoint` such a session made.
#[cfg(any(feature = "anthropic", feature = "gemini", feature = "openai"))]
pub(crate) fn unlisted(model: &str, listed: &[String]) -> Option<String> {
    if !missing(model, listed) {
        return None;
    }

    Some(format!(
        "{model} is not one of the {} models this address lists ({})",
        listed.len(),
        some_of(listed)
    ))
}

/// Whether `listed` is evidence that `model` is not served: a model is named, the list says
/// something, and none of it is the model. The rule [`unlisted`] says in its words and System One's
/// client in its own, which names the host.
#[cfg(any(
    feature = "anthropic",
    feature = "gemini",
    feature = "openai",
    feature = "system1"
))]
pub(crate) fn missing(model: &str, listed: &[String]) -> bool {
    !model.is_empty() && !listed.is_empty() && !listed.iter().any(|name| same_model(name, model))
}

/// Whether an address is OpenRouter's. Takes a whole URL or a bare authority.
///
/// note: one rule, in one place, because more than one thing in this workspace needs it, and each
/// is a decision about a user's credentials or data: whether to send the app headers that put a
/// program in a public ranking, and, in `kamchatka`, whether a session's own key may be spent on
/// advice. Two copies of a host test can drift apart and still be read as the same rule.
///
/// note: on the authority alone, so a path, a port and a regional subdomain all still count, and
/// `openrouter.ai.example.com` does not. A `contains` check would match that last one, which is why
/// this is not one.
///
/// note: and on the host after any `user:password@`, which a request is sent with and not to.
/// `https://openrouter.ai:x@example.com` goes to `example.com`; read up to its first `:`, it was
/// OpenRouter's, so a key kept for OpenRouter went there too.
pub fn is_openrouter(address: &str) -> bool {
    let host = host_of(
        address
            .split_once("://")
            .map_or(address, |(_, rest)| rest)
            .split('/')
            .next()
            .unwrap_or_default(),
    );

    // a host name is not case-sensitive, and an address typed as `OpenRouter.AI` is OpenRouter's
    let host = host.to_ascii_lowercase();

    host == "openrouter.ai" || host.ends_with(".openrouter.ai")
}

/// The host an authority names: without the `user:password@` in front of it or the port after it.
pub(crate) fn host_of(authority: &str) -> &str {
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);

    host.split(':').next().unwrap_or(host)
}

/// A base URL as the requests are built on it: without the trailing `/` a copied address so often
/// carries.
///
/// note: every path here is appended as `{base}/models` or `{base}/chat/completions`, so a trailing
/// slash doubles, and a server that routes on the path answers the doubled one with a bare 404.
/// Trimmed where an address comes in rather than where one is used, so that
/// [`Endpoint::endpoint`] reports the address the requests actually go to.
///
/// note: never into the `//` after a scheme. `https://` is no address either way, but cut to
/// `https:` it is one nobody typed.
#[cfg(any(
    feature = "anthropic",
    feature = "gemini",
    feature = "openai",
    feature = "system1"
))]
pub(crate) fn address(url: impl Into<String>) -> String {
    let mut url = url.into();
    let kept = url.trim_end_matches('/').len();
    if !url[..kept].ends_with(':') {
        url.truncate(kept);
    }
    url
}

/// A request carrying a key, or none when the key is empty.
///
/// note: an empty key is how a caller says it has no key. ollama, llama.cpp and vLLM check nothing
/// unless started with their own key. Sent anyway, an empty key is `Authorization: Bearer ` with
/// nothing after it; a server that checks nothing ignores it, and a proxy in front may refuse.
#[cfg(any(
    feature = "anthropic",
    feature = "gemini",
    feature = "openai",
    feature = "system1"
))]
pub(crate) trait Keyed {
    /// The key as a bearer token, which is how the OpenAI dialect and System One take one.
    #[cfg(any(feature = "openai", feature = "system1"))]
    fn bearer(self, key: &str) -> Self;
    /// The key in `x-api-key`, which is how Anthropic's API takes one.
    #[cfg(feature = "anthropic")]
    fn anthropic_key(self, key: &str) -> Self;
    /// The key in `x-goog-api-key`, which is how Google's native API takes one.
    #[cfg(any(feature = "gemini", feature = "openai"))]
    fn google_key(self, key: &str) -> Self;
}

#[cfg(any(
    feature = "anthropic",
    feature = "gemini",
    feature = "openai",
    feature = "system1"
))]
impl Keyed for reqwest::RequestBuilder {
    #[cfg(any(feature = "openai", feature = "system1"))]
    fn bearer(self, key: &str) -> Self {
        match key.is_empty() {
            true => self,
            false => self.bearer_auth(key),
        }
    }

    #[cfg(feature = "anthropic")]
    fn anthropic_key(self, key: &str) -> Self {
        match key.is_empty() {
            true => self,
            false => self.header("x-api-key", key),
        }
    }

    #[cfg(any(feature = "gemini", feature = "openai"))]
    fn google_key(self, key: &str) -> Self {
        match key.is_empty() {
            true => self,
            false => self.header("x-goog-api-key", key),
        }
    }
}

/// A base URL as [`ModelInfo::endpoint`](nachalnik::ModelInfo) records it, which goes into every
/// record of a session.
///
/// note: credentials are removed. A `user:password@` before the host, or a key in the query string,
/// is how some endpoints take one. A record is kept, shared and pasted into bug reports, where an
/// address belongs and a key does not. The scheme, host and path say where a session was talking.
#[cfg(any(feature = "anthropic", feature = "gemini", feature = "openai"))]
pub(crate) fn recorded(url: &str) -> String {
    let url = url.split(['?', '#']).next().unwrap_or_default();
    let (scheme, rest) = match url.split_once("://") {
        Some((scheme, rest)) => (Some(scheme), rest),
        None => (None, url),
    };
    let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);

    match scheme {
        Some(scheme) => format!("{scheme}://{host}{path}"),
        None => format!("{host}{path}"),
    }
}

/// Installs the `rustls` cryptographic provider, and does nothing if already installed.
///
/// note: reqwest is built with `rustls-no-provider`, so there is no default provider, and a client
/// built without one fails at the first `https://` with "no process-level CryptoProvider
/// available". Every constructor here calls this, so a test or example that never reaches `main`
/// does not find out. It is public for a caller building its own [`reqwest::Client`], and for a
/// program that installs a different provider before any of this runs.
///
/// note: `ring`, though `rustls` deprecates it for having no post-quantum key exchange. The workspace
/// manifest says why it was chosen. A program that wants the exchange installs `aws-lc-rs`'s provider
/// first, and this leaves it in place.
#[allow(deprecated)]
pub fn install_crypto() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An address goes into the record without the credentials some endpoints take in it.
    #[cfg(any(feature = "anthropic", feature = "gemini", feature = "openai"))]
    #[test]
    fn an_address_is_written_down_without_its_credentials() {
        for (given, written) in [
            (
                "https://openrouter.ai/api/v1",
                "https://openrouter.ai/api/v1",
            ),
            ("http://localhost:11434/v1", "http://localhost:11434/v1"),
            (
                "https://user:secret@proxy.example/v1",
                "https://proxy.example/v1",
            ),
            (
                "https://host.example/v1?key=secret#frag",
                "https://host.example/v1",
            ),
            ("https://a@b@host.example", "https://host.example"),
            ("localhost:8000/v1", "localhost:8000/v1"),
        ] {
            assert_eq!(recorded(given), written, "{given}");
        }
    }

    /// A model the address does not list is said with up to three of the names it does, and an
    /// ellipsis only where there are more.
    #[cfg(any(feature = "anthropic", feature = "gemini", feature = "openai"))]
    #[test]
    fn a_model_not_listed_is_said_with_some_of_the_listing() {
        let listed = |names: &[&str]| names.iter().map(|it| (*it).to_owned()).collect::<Vec<_>>();

        assert_eq!(
            unlisted("m", &listed(&["a", "b", "c"])).as_deref(),
            Some("m is not one of the 3 models this address lists (a, b, c)")
        );
        assert_eq!(
            unlisted("m", &listed(&["a", "b", "c", "d"])).as_deref(),
            Some("m is not one of the 4 models this address lists (a, b, c, …)")
        );
    }

    /// A listed name is the model under either decoration a listing puts on it.
    ///
    /// note: each decoration is the whole difference for one kind of endpoint. Google lists every
    /// model under `models/`, and ollama tags a bare name with `:latest`. A match that needed both
    /// would tell every such session its model is not served.
    #[test]
    fn a_listed_name_is_the_model_under_either_decoration() {
        for listed in ["resident", "models/resident", "resident:latest"] {
            assert!(same_model(listed, "resident"), "{listed}");
        }
        for listed in ["models/other", "other:latest"] {
            assert!(!same_model(listed, "resident"), "{listed}");
        }
    }

    /// Whose address it is, from a whole URL or a bare authority.
    ///
    /// note: it decides app attribution, and whether `kamchatka` may spend a session's key on
    /// advice. The second is why both URL forms are tested. `Attribution::sign` passes a bare host,
    /// and `kamchatka` passes the whole address.
    ///
    /// note: `openrouter.ai.example.com` decides the shape of the function. A `contains` or suffix
    /// test on the raw address would match it, and callers would name a program and spend a key
    /// against a host that merely put somebody else's name in front of its own.
    #[test]
    fn an_address_is_openrouters_by_its_authority_and_nothing_else() {
        for theirs in [
            "openrouter.ai",
            "openrouter.ai:443",
            "api.openrouter.ai",
            "https://openrouter.ai/api/v1",
            "https://openrouter.ai/api/alpha",
            "https://openrouter.ai",
            "https://user:secret@openrouter.ai/api/v1",
            "https://OpenRouter.AI/api/v1",
            "API.OPENROUTER.AI",
        ] {
            assert!(is_openrouter(theirs), "{theirs}");
        }

        for not in [
            "localhost:11434",
            "http://localhost:11434/v1",
            "https://generativelanguage.googleapis.com/v1beta",
            "https://api.typesafe.ai/v1",
            "openrouter.ai.example.com",
            "https://openrouter.ai.example.com/api/v1",
            "notopenrouter.ai",
            "https://openrouter.ai:x@example.com/api/v1",
            "https://openrouter.ai@example.com/api/v1",
            "",
        ] {
            assert!(!is_openrouter(not), "{not}");
        }
    }

    /// Vendors phrase the same complaint differently; the arithmetic is the same.
    ///
    /// note: each is a sentence an endpoint sent. The first carries a status code, which is a
    /// number in the message and not a token count. The second carries three numbers, of which the
    /// second-largest is neither the request nor the limit. What is read from the prose is the
    /// request alone.
    #[test]
    fn a_refusal_for_length_is_read_whoever_phrased_it() {
        let shapes = [
            (
                "400 Bad Request: Provider returned error - {\"error\":{\"message\":\"The \
                 request is 286315 tokens long and exceeds this model's context length of \
                 262144 tokens.\",\"code\":\"context_length_exceeded\"}}",
                262_144,
                286_315,
            ),
            (
                "400 Bad Request: This endpoint's maximum context length is 65536 tokens. \
                 However, you requested about 92674 tokens (92174 of text input, 500 in the \
                 output). Please reduce the length of either one.",
                65_536,
                92_674,
            ),
            (
                "This model's maximum context length is 8192 tokens. However, your messages \
                 resulted in 10000 tokens. Please reduce the length of the messages.",
                8_192,
                10_000,
            ),
            (
                "prompt is too long: 250000 tokens > 200000 maximum",
                200_000,
                250_000,
            ),
            (
                "The input token count (1050000) exceeds the maximum number of tokens allowed \
                 (1048576).",
                1_048_576,
                1_050_000,
            ),
            // llama.cpp's, which names the window the server was started with
            (
                "400 Bad Request: request (327707 tokens) exceeds the available context size \
                 (262144 tokens), try increasing it",
                262_144,
                327_707,
            ),
            // the aggregator refusing in its own units, and the reading this is for: the counter
            // had put the same request at 71231, which is the correction arriving
            (
                "400 Bad Request: This endpoint's maximum context length is 65536 tokens. \
                 However, you requested about 71311 tokens (70014 of text input, 1297 of tool \
                 input). Please reduce the length of either one, or use the context-compression \
                 plugin to compress your prompt automatically.",
                65_536,
                71_311,
            ),
        ];

        for (said, limit, tokens) in shapes {
            let read = too_long(said, Some(limit)).unwrap_or_else(|| panic!("not read: {said}"));
            assert_eq!(
                read.overrun,
                Overrun {
                    tokens,
                    limit: Some(limit)
                },
                "read wrongly: {said}"
            );
            assert_eq!(read.to_string(), said, "the sentence survives the reading");

            // and the same sentence from an endpoint that never said what the model takes: the
            // request is still there to be read, and there is nothing to check it against
            assert_eq!(
                too_long(said, None).map(|read| read.overrun.tokens),
                Some(tokens),
                "not read without a limit: {said}"
            );
        }
    }

    /// What is not a refusal for length, and what is one but says too little to act on.
    #[test]
    fn a_refusal_that_cannot_be_read_is_left_as_a_sentence() {
        let nothing = [
            // not about length at all, and the second one has two numbers in it
            ("429 Too Many Requests: rate limit exceeded", Some(8_192)),
            (
                "401 Unauthorized: key 12345678 is not valid for model 4096",
                Some(8_192),
            ),
            // about length, naming only what the model takes. With a limit, it fails the check.
            // Without one, a lone number could be either value, and reading it wrong is worse than
            // not reading it
            ("This model's maximum context length is 8192 tokens.", None),
            (
                "This model's maximum context length is 8192 tokens.",
                Some(8_192),
            ),
            // about length, and the only number in it that could be a count is an identifier
            (
                "context length exceeded on request 987654321 (limit 8192)",
                Some(8_192),
            ),
            // about length, and counted by somebody else: the same model id at the same address
            // as the fixture above, refused by the model behind the aggregator rather than by the
            // aggregator, in the model's own tokenizer. Every number here is true and none of
            // them is in the units this session is held to
            (
                "400 Bad Request: Provider returned error - {\"error\":{\"message\":\"This \
                 model's maximum context length is 131072 tokens. However, you requested 8192 \
                 output tokens and your prompt contains at least 122881 input tokens, for a \
                 total of at least 131073 tokens.\"}}",
                Some(65_536),
            ),
        ];

        for (said, limit) in nothing {
            assert_eq!(too_long(said, limit), None, "read anyway: {said}");
        }
    }
}
