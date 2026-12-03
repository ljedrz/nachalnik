//! Where this program's requests go, which key pays for them, and what it says about itself.
//!
//! note: the providers are [`nachalnik_providers`], a crate of their own, and they read no
//! environment: where to send a request and what to measure it against are the caller's to decide.
//! This module is that caller. It reads the variables documented in `--help` and in the README,
//! and turns them into a provider. A dialect each, because the address they default to is the one
//! thing the two do not share.
//!
//! note: named for what it settles rather than what it hands back. A module called `provider` next
//! to [`nachalnik_providers`] would read as the place one is implemented rather than the place one
//! is addressed.

use std::{env, sync::Arc};

use nachalnik::BoxError;
use nachalnik_providers::{
    Anthropic, Attribution, Dialect, Gemini, OpenAiCompatible,
    anthropic::DEFAULT_BASE_URL as ANTHROPIC_BASE_URL, gemini::DEFAULT_BASE_URL, is_openrouter,
};

/// The project these requests are made on behalf of; the endpoint keeps a ranking of apps.
///
/// note: this crate's own directory rather than the repository root, because the identifier should
/// name the thing making the requests. `nachalnik` is the runtime and makes none: it owns no client
/// and no provider. A page called `kamchatka` that resolved to the library would leave a visitor to
/// find the program inside it. This also keeps the identifier free for anything else in this
/// workspace that ever calls out.
///
/// note: `HEAD` rather than a branch name. This is a primary key: OpenRouter builds the app's page
/// against it, so changing it later does not rename the app, it starts a new one and orphans what
/// the old one had. `tree/master/...` would force that change the day the default branch is
/// renamed.
///
/// note: what goes out is the name of the program and what kind of program it is, not the key, not
/// the model, and not a word of what was asked. It goes only to OpenRouter, and only when
/// `KAMCHATKA_ATTRIBUTION` is set: naming somebody's tooling to a third party is theirs to choose,
/// not a default.
const APP_URL: &str = "https://github.com/ljedrz/nachalnik/tree/HEAD/kamchatka";
const APP_TITLE: &str = "kamchatka";

/// Which of OpenRouter's categories the app page is filed under; this puts it in the marketplace
/// rather than only in the rankings.
///
/// note: two, because two per request is the documented limit, and these are the two that are true:
/// `cli-agent` is "terminal-based coding assistants" in their own words, and `programming-app` is
/// the wider one it also is. The rest of the coding group does not apply: this is not an editor
/// plugin, it does not run in anybody's cloud, and it builds no apps.
///
/// note: nothing checks the spelling, here or in the provider, because OpenRouter drops a category
/// it does not recognise without an error. A typo is caught by opening the page the attribution
/// built and seeing what it says.
const APP_CATEGORIES: [&str; 2] = ["cli-agent", "programming-app"];

/// What this program says about itself to an endpoint that keeps a ranking of apps: nothing unless
/// `KAMCHATKA_ATTRIBUTION` is set.
///
/// note: one value for every client that sends it, the conversation's provider and the advisor, and
/// one switch for all of them. Somebody who turned attribution off for their conversation has not
/// agreed to be named by a second client on the same account, and two switches would be a way to be
/// half off without noticing.
///
/// note: [`Attribution::default`] names nothing and sends nothing, so a client handed it is one
/// that was never attributed. Where it goes, `nachalnik_providers` decides by the same address test
/// for both.
pub fn attribution() -> Attribution {
    match env::var_os("KAMCHATKA_ATTRIBUTION") {
        Some(_) => Attribution::new(APP_URL, APP_TITLE).filed_under(APP_CATEGORIES),
        None => Attribution::default(),
    }
}

/// The context limit somebody set by hand, if they set one.
///
/// note: a value that is not a number, or not a positive one, is [`None`] here rather than a
/// refusal. `checked_limit` is what a program reads at startup; this is for a caller that wants the
/// figure and has no startup to refuse one in.
pub fn configured_limit() -> Option<usize> {
    checked_limit().ok().flatten()
}

/// The context limit somebody set by hand, or what is wrong with what they set.
///
/// note: refused rather than dropped, and at startup. A value that does not parse used to read as
/// no limit at all, so a mistyped figure, or one written where a shell variable's name was wanted,
/// left a session measuring against whatever the endpoint advertises, with nothing on the screen
/// saying the setting was not in force. A `0` was worse: it is a limit, and a request is refused
/// against it on the first turn, with the budget reading
/// `the limit: 0, which the next request would fill 0.0% of`.
///
/// note: the sentence names the variable and shows what it held, because the environment is the one
/// place a figure can be wrong with no file to open and nothing on the screen to point at. `0` is
/// refused rather than read as "no limit", which is what the other `0`s in this program mean: a
/// setting that says `0` here and "no limit" everywhere else would be a trap, and this is the only
/// place the value is spent rather than merely held.
pub(crate) fn checked_limit() -> Result<Option<usize>, BoxError> {
    // note: the two errors are told apart. A non-text value is a value somebody set; read as none,
    // it was a limit not in force with nothing saying so, so this refuses to read it as none
    let limit = match env::var("KAMCHATKA_CONTEXT_LIMIT") {
        Ok(limit) => limit,
        Err(env::VarError::NotPresent) => return Ok(None),
        Err(env::VarError::NotUnicode(held)) => {
            return Err(format!(
                "KAMCHATKA_CONTEXT_LIMIT is {held:?}, which is not text: a whole number above 0, \
                 as in `128000`"
            )
            .into());
        }
    };

    match limit.parse::<usize>() {
        // `usize` is what it is parsed as and `0` is in range, so the two are told apart here
        // rather than by asking the parse
        Ok(0) => Err(
            "KAMCHATKA_CONTEXT_LIMIT is `0`, which is not a number of tokens: it is how many the \
             model holds, and the first request would already be over it. Leave it unset to \
             measure against what the endpoint says"
                .into(),
        ),
        Ok(limit) => Ok(Some(limit)),
        Err(_) => Err(format!(
            "KAMCHATKA_CONTEXT_LIMIT is `{limit}`, which is not a number of tokens: a whole number \
             above 0, as in `128000`"
        )
        .into()),
    }
}

/// The API key, under whichever of the documented names it is set.
///
/// note: an error where none is, although a session no longer needs one everywhere - see
/// `key_for`, which is what decides. The signature is the one 0.18.0 published, kept for a patch
/// release; the error is the sentence a session refused for want of a key used to be given.
///
/// note: nothing here sends what this returns any more. It reads the three names in order whatever
/// the address, which is how an OpenRouter key reached OpenAI; `key_for` is the rule now.
pub fn api_key() -> Result<String, BoxError> {
    env::var("KAMCHATKA_API_KEY")
        .or_else(|_| env::var("OPENROUTER_API_KEY"))
        .or_else(|_| env::var("OPENAI_API_KEY"))
        .map_err(|_| "set KAMCHATKA_API_KEY (or OPENROUTER_API_KEY / OPENAI_API_KEY)".into())
}

/// The key requests to `url` go with: the one set, or none at all - which the providers send as
/// no header - unless `url` is a service that checks one.
///
/// note: a key is not a prerequisite, because a model served on the machine in front of you wants
/// none: ollama, llama.cpp and vLLM check nothing unless they were started with a key of their own,
/// and a session pointed at one used to be refused at startup until somebody exported a key it
/// would never read. Refused still for OpenRouter, Google, OpenAI and Anthropic, which refuse every
/// request without one ([`checks_a_key`]) - there the line at startup is worth more than a 401 on
/// the first turn. Anywhere else the endpoint is the one that knows, and its 401 says so.
///
/// note: whose key it is decides where it may go. `KAMCHATKA_API_KEY` is the one somebody set for
/// this program, so it goes wherever they pointed it; `OPENROUTER_API_KEY`, `OPENAI_API_KEY` and
/// `ANTHROPIC_API_KEY` are named for who issued them, and go there and nowhere else, in any
/// dialect. Read as fallbacks for any address, a session pointed at `api.openai.com` with both
/// exported sent OpenAI the OpenRouter key - and one at Google's, Anthropic's or a local server's
/// sent either to whoever was there.
fn key_for(url: &str) -> Result<String, BoxError> {
    keyed(url, |name| env::var(name).ok())
}

/// [`key_for`], with the variables read through `read`: the rule, apart from the environment, so
/// that it can be checked with no key in it, since it decides whether a credential leaves for
/// somebody who did not issue it.
///
/// note: a variable set to nothing is read as not set, since no key is empty: `KAMCHATKA_API_KEY=`
/// in a `.env` file once came before an `OPENROUTER_API_KEY` that was there, sent no key, and was
/// told so as a 401 rather than as the line saying which variable to set.
fn keyed(url: &str, read: impl Fn(&str) -> Option<String>) -> Result<String, BoxError> {
    let read = |name: &str| read(name).filter(|key| !key.is_empty());
    let named = match () {
        _ if is_openrouter(url) => Some("OPENROUTER_API_KEY"),
        _ if is_openai(url) => Some("OPENAI_API_KEY"),
        _ if is_anthropic(url) => Some("ANTHROPIC_API_KEY"),
        _ => None,
    };
    let key = read("KAMCHATKA_API_KEY").or_else(|| named.and_then(read));

    match key {
        Some(key) => Ok(key),
        None if checks_a_key(url) => Err(format!(
            "set {}: {} refuses a request without one",
            match named {
                Some(name) => format!("{name} (or KAMCHATKA_API_KEY)"),
                None => "KAMCHATKA_API_KEY".to_owned(),
            },
            shown(url)
        )
        .into()),
        None => Ok(String::new()),
    }
}

/// Where OpenAI's own API is, which is the one address `OPENAI_API_KEY` is sent to.
const OPENAI_BASE_URL: &str = "https://api.openai.com/v1";

/// Whether `url` is OpenAI's own API.
fn is_openai(url: &str) -> bool {
    host(url) == host(OPENAI_BASE_URL)
}

/// Whether `url` is one of the services that refuse requests without a key.
///
/// note: the check reads the host alone, as [`is_openrouter`] does, so Google's `/v1beta/openai`
/// counts as well as its native `/v1beta`, whatever the port and whoever is named before an `@`.
fn checks_a_key(url: &str) -> bool {
    is_openrouter(url)
        || is_openai(url)
        || host(url) == host(DEFAULT_BASE_URL)
        || host(url) == host(ANTHROPIC_BASE_URL)
}

/// Whether `url` is Anthropic's own API, which is the one address `ANTHROPIC_API_KEY` is sent to.
fn is_anthropic(url: &str) -> bool {
    host(url) == host(ANTHROPIC_BASE_URL)
}

/// The host of an address, lowercased, without the port, the path or whoever is named before an
/// `@`.
fn host(url: &str) -> String {
    let authority = shown(url);
    let authority = authority
        .split_once("://")
        .map_or(authority.as_str(), |(_, rest)| rest);
    let authority = authority.split('/').next().unwrap_or_default();
    authority
        .split(':')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// Every variable this program reads a key from. A command it runs for the model inherits none of
/// them.
///
/// note: all of them, not just the one that won. A command the model writes acts for the model, so
/// what `printenv` prints goes into the context, the request and the record, and with the network
/// granted, anywhere. Confinement holds a command to its directory and says nothing about what it
/// was handed when it started, so a key in its environment is the one secret it could always reach.
///
/// note: the shell only. An MCP server is a program the person chose, running unconfined with
/// everything they can read. A server that calls an API of its own may read one of these names for
/// its own key; taking them from it would be a nuisance, not a boundary.
pub const KEYS: [&str; 5] = [
    "KAMCHATKA_API_KEY",
    "OPENROUTER_API_KEY",
    "OPENAI_API_KEY",
    "ANTHROPIC_API_KEY",
    "KAMCHATKA_SYSTEM1_API_KEY",
];

/// Every variable this program reads an address from. A command it runs for the model does not
/// inherit one when the address carries a `user:password@`.
///
/// note: that part of an address is a key written into it, which [`shown`] already keeps off every
/// screen, and it would reach the context through `printenv` as a key in [`KEYS`] would. An address
/// without one is no secret, and a command is handed it as before.
pub const ADDRESSES: [&str; 2] = ["KAMCHATKA_BASE_URL", "KAMCHATKA_SYSTEM1_BASE_URL"];

/// Whether `url` carries a `user:password@` before its host.
pub fn has_credentials(url: &str) -> bool {
    shown(url) != url
}

/// Whether requests can be sent to `url` at all: an `http://` or `https://` scheme, a host, and
/// nothing after the path.
///
/// note: read by hand rather than parsed, like `Endpoint::host`, because it catches the ways a
/// person gets an address wrong: a word that is not one, and a scheme left off, which makes
/// `localhost:11434` a URL whose scheme is `localhost`. Left to the provider, either fails on the
/// next request as a transport error, after the switch has already been announced. Anything subtler
/// still reaches the provider, and its error says why.
///
/// note: also a query string or a fragment, which no request can be built on. Every path is
/// appended to the base as it stands, so a base of `…/v1?token=…` once produced a request for
/// `…/v1?token=…/chat/completions`, which never worked, and whose failure wrote the token into the
/// record, because the transport's error names the URL it could not reach.
pub fn is_an_address(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };

    // the host, which is neither a `user:password@` before it nor a `:port` after it:
    // `http://:8080` and `http://user:pw@/v1` name no host. The second was drawn whole on the
    // status line, since a host that is not there is shown as the address it was not found in
    let authority = rest.split('/').next().unwrap_or_default();
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);

    // and nothing that stands for bytes that were not text: see `address_in`
    matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https")
        && !rest.contains(['?', '#', char::REPLACEMENT_CHARACTER])
        && !host.is_empty()
        && !host.starts_with(':')
}

/// An address as this program says it back: without a `user:password@` before the host.
///
/// note: the request still sends the credentials; only the display omits them. An address goes to a
/// screen, into a log somebody pastes, and to every client of a served session, and the record
/// already writes it without credentials - so the status line, `/model`, `/endpoint` and `/seams`
/// say it as the record does.
pub fn shown(url: &str) -> String {
    let (scheme, rest) = url
        .split_once("://")
        .map_or(("", url), |(scheme, rest)| (scheme, rest));
    let (authority, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);

    match scheme {
        "" => format!("{host}{path}"),
        scheme => format!("{scheme}://{host}{path}"),
    }
}

/// The base URL `variable` held, if it is one. It is refused at startup rather than on the first
/// request.
///
/// note: the error names the variable and says what it held, because the failure it saves is a
/// `builder error` on the first turn that names neither.
fn addressed(variable: &str, url: String) -> Result<String, BoxError> {
    match is_an_address(&url) {
        true => Ok(url),
        false => Err(format!(
            "{variable} is `{url}`, which is not an address: it wants http:// or https:// and a \
             host, and no `?` or `#`, since every path is added after it"
        )
        .into()),
    }
}

/// The endpoint to talk to, which `KAMCHATKA_BASE_URL` names.
///
/// note: no default. Any address chosen here would be a service picked for everybody, so a session
/// that names none is refused, with an example of the most common local server. `--api gemini` and
/// `--api anthropic` still default to Google's and Anthropic's own APIs, because each of those
/// dialects belongs to one service.
pub fn base_url() -> Result<String, BoxError> {
    address_in("KAMCHATKA_BASE_URL").ok_or_else(|| {
        "set KAMCHATKA_BASE_URL to the address of the server to talk to, e.g. \
         http://127.0.0.1:8080/v1 for a local llama-server"
            .into()
    })
}

/// What an address variable holds, where it is set.
///
/// note: `env::var` treats non-text as unset; this reads it with the non-text replaced. Treated as
/// unset, a base URL someone set becomes the default and the request goes to a third party with the
/// key and conversation. Read this way, it is a value [`is_an_address`] refuses, naming the
/// variable, before anything is sent.
fn address_in(variable: &str) -> Option<String> {
    env::var_os(variable).map(|value| value.to_string_lossy().into_owned())
}

/// The wire format a session speaks, which decides the default address.
///
/// note: `#[non_exhaustive]`, as every public enum in this workspace carries it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Wire {
    /// OpenAI chat-completions, which llama.cpp, ollama, vLLM and most hosted services speak.
    OpenAi,
    /// Google's own `generateContent`, with `--api gemini`.
    Gemini,
    /// Anthropic's Messages API, with `--api anthropic`.
    Anthropic,
    /// OpenAI's Responses API, with `--api responses`: the same address and key as chat
    /// completions.
    Responses,
}

/// Where this session's requests go, in the dialect it was asked to speak.
///
/// note: the dialect cannot be read from the environment, so this takes the flag.
/// `KAMCHATKA_BASE_URL` is read by every dialect, but only Google's and Anthropic's have a default;
/// without the flag, an `--api gemini` session that never set the variable would be refused for
/// want of an address it does not need.
///
/// note: the advisor asks, and the question is whose key [`api_key`] handed it. A key is an
/// OpenRouter key because it is sent to OpenRouter, not because of the variable it was read from.
/// `KAMCHATKA_API_KEY` is whatever the endpoint issued.
pub fn session_endpoint(wire: Wire) -> Result<String, BoxError> {
    Ok(match wire {
        Wire::OpenAi | Wire::Responses => base_url()?,
        Wire::Gemini => gemini::base_url(),
        Wire::Anthropic => anthropic::base_url(),
    })
}

/// Builds a provider from the environment, asking the endpoint what the model's limit is.
///
/// note: the model is optional; none is how a session without `-m` begins. Everything
/// model-independent - the address, key, attribution, the listing `/models` reads - is settled
/// here, so picking a model later is a command rather than a restart. The probe is skipped: there
/// is no model to ask a limit about, and `set_model` runs it when there is one.
pub async fn connect(model: Option<&str>) -> Result<Arc<OpenAiCompatible>, BoxError> {
    connect_with(model, false).await
}

/// [`connect`], sending each assistant turn's thinking back when `send_reasoning` says so; see
/// [`OpenAiCompatible::send_reasoning`].
pub async fn connect_with(
    model: Option<&str>,
    send_reasoning: bool,
) -> Result<Arc<OpenAiCompatible>, BoxError> {
    connected(model, false, send_reasoning).await
}

/// The same provider, asking OpenAI's Responses API: everything about where the requests go is
/// the same, and only what they say differs.
pub mod responses {
    use super::*;

    /// Builds the provider [`super::connect`] builds, in Responses mode.
    pub async fn connect(model: Option<&str>) -> Result<Arc<OpenAiCompatible>, BoxError> {
        connected(model, true, false).await
    }
}

/// [`connect`], in whichever of the two modes.
async fn connected(
    model: Option<&str>,
    responses: bool,
    send_reasoning: bool,
) -> Result<Arc<OpenAiCompatible>, BoxError> {
    let provider = built(model, responses, send_reasoning)?;
    if model.is_some() {
        provider.probe().await;
    }

    Ok(provider)
}

/// [`connected`] without asking the endpoint anything; see [`unprobed`].
fn built(
    model: Option<&str>,
    responses: bool,
    send_reasoning: bool,
) -> Result<Arc<OpenAiCompatible>, BoxError> {
    let url = base_url()?;
    let provider = OpenAiCompatible::new(
        model.unwrap_or_default(),
        addressed("KAMCHATKA_BASE_URL", url.clone())?,
        key_for(&url)?,
    )
    .with_context_limit(checked_limit()?)
    .responses(responses)
    .send_reasoning(send_reasoning)
    .attributed_to(attribution());

    Ok(Arc::new(provider))
}

/// The provider `wire` names, built from the environment as its `connect` builds it, without
/// asking the endpoint about the model.
///
/// note: for a session that asks once its screen is up, as `/model` does; see
/// [`App::look_up_the_model`](crate::app::App::look_up_the_model). Asking here held the screen
/// back for a listing and, where the listing named no context length, a question to the address
/// about whether it is an ollama - seconds in a debug build, on every `-r`, which names a model.
pub(crate) fn unprobed(
    wire: Wire,
    model: Option<&str>,
    send_reasoning: bool,
) -> Result<Arc<dyn Dialect>, BoxError> {
    Ok(match wire {
        Wire::OpenAi => built(model, false, send_reasoning)?,
        Wire::Responses => built(model, true, false)?,
        Wire::Gemini => gemini::built(model)?,
        Wire::Anthropic => anthropic::built(model)?,
    })
}

/// The advisor: a System One model, asked about tool calls rather than about turns - see
/// `tools::advice` for what the program asks it.
///
/// note: the engine is `KAMCHATKA_SYSTEM1_BASE_URL` and the model `KAMCHATKA_SYSTEM1_MODEL`, and
/// neither has a default, so that no engine or vendor is chosen for anybody. An engine is one of
/// one's own, such as llama-server serving Clef-Flash, or a service that serves these models, such
/// as OpenRouter; [`nachalnik_providers::system1`]'s documentation lists them.
///
/// note: its own key under its own name first, and otherwise an OpenRouter key this session already
/// has - its own where the session talks to OpenRouter, or `OPENROUTER_API_KEY` - and only where
/// the advice goes to OpenRouter. That condition is what makes the fallback safe, because a key is
/// an OpenRouter key by virtue of being sent to OpenRouter, not by virtue of the variable it was
/// read from. A session pointed at ollama, at Google with `--api gemini`, or at any gateway of
/// somebody's own holds a key that service issued, and borrowing it here would hand a third party a
/// credential that has no business with them.
///
/// note: what the advisor tells is the question `tools::advice` is about. `--rate-shell-commands`
/// sends a command's arguments to whatever `KAMCHATKA_SYSTEM1_BASE_URL` names, which stays on the
/// machine only when that is an engine of one's own.
/// Nothing in here is read unless `--rate-shell-commands` was asked for: the flag decides whether
/// they leave at all, and a key sitting in the environment is not a decision to send them.
#[cfg(feature = "advise")]
pub mod advise {
    use std::fmt;

    use nachalnik_providers::{
        is_openrouter,
        system1::{self, Client, SystemOne},
    };

    use super::*;

    /// Which key pays for the advice.
    ///
    /// note: the variants are named for whose key it is, because that carries a rule about where it
    /// may go. A dedicated key goes wherever `KAMCHATKA_SYSTEM1_BASE_URL` points it, because the
    /// person who set both decided that. A borrowed key is an OpenRouter key and goes to OpenRouter
    /// and nowhere else.
    ///
    /// note: `#[non_exhaustive]`, as every public enum in this workspace is.
    #[non_exhaustive]
    pub enum Account {
        /// `KAMCHATKA_SYSTEM1_API_KEY`, held for the advisor itself.
        Dedicated(String),
        /// An OpenRouter key this session already has: its own, where the conversation goes to
        /// OpenRouter too, or `OPENROUTER_API_KEY`. A session that was not given a second key can
        /// still have an advisor.
        Borrowed(String),
        /// None at all, for an advisor pointed somewhere other than OpenRouter and given no key of
        /// its own. An engine on this machine checks none, and no OpenRouter key is borrowed for
        /// anywhere else.
        Keyless,
    }

    /// Which account, and never the key.
    ///
    /// note: written out rather than derived, because the field is a credential. A derived `Debug`
    /// prints every field, so the first panic message, `assert_eq!` or log line that formatted one
    /// would put somebody's key where they did not put it, from the type that decides where a key
    /// may go.
    impl fmt::Debug for Account {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            let held = match self {
                Self::Dedicated(_) => "Dedicated",
                Self::Borrowed(_) => "Borrowed",
                Self::Keyless => return f.write_str("Account::Keyless"),
            };

            write!(f, "Account::{held}(<key>)")
        }
    }

    impl Account {
        /// The key itself.
        pub fn api_key(&self) -> &str {
            match self {
                Self::Dedicated(key) | Self::Borrowed(key) => key,
                // which the client sends as no header at all
                Self::Keyless => "",
            }
        }
    }

    /// Where the advisor's questions go, which `KAMCHATKA_SYSTEM1_BASE_URL` names.
    ///
    /// note: no default, for the reason the conversation's address has none: any engine chosen
    /// here would be one picked for everybody, and this one is sent the command lines. A session
    /// with `--rate-shell-commands` and no engine is refused at startup, saying what to set.
    pub fn base_url() -> Result<String, BoxError> {
        address_in("KAMCHATKA_SYSTEM1_BASE_URL").ok_or_else(|| {
            "--rate-shell-commands needs an engine: set KAMCHATKA_SYSTEM1_BASE_URL to its \
             address, e.g. http://127.0.0.1:8080/v1 for a local llama-server serving a System One \
             model"
                .into()
        })
    }

    /// The model is `KAMCHATKA_SYSTEM1_MODEL`, and nothing if it is not set.
    ///
    /// note: no default, because a default would pick one vendor's model for everyone. A session
    /// with `--rate-shell-commands` and no model is refused at startup, saying where to look.
    ///
    /// note: a model set to nothing is not set, as a key set to nothing is not: taken as a name, it
    /// passed the check that the model is served, which says nothing of a model with no name, and
    /// every question was then refused.
    pub fn model() -> Result<String, BoxError> {
        let set = env::var("KAMCHATKA_SYSTEM1_MODEL")
            .ok()
            .filter(|model| !model.is_empty());
        set.ok_or_else(|| {
            "--rate-shell-commands needs a model: set KAMCHATKA_SYSTEM1_MODEL to one of the System \
             One models the engine lists at its `/models`"
                .into()
        })
    }

    /// Which key pays, given where this session's requests go.
    ///
    /// note: `session_endpoint` is where the conversation goes, not where the advisor's questions
    /// go; that decides whose key [`api_key`] is handed over. It is a parameter, not read here, so
    /// a caller cannot get it by accident: the answer decides whether a credential is sent to a
    /// third party.
    pub fn account(session_endpoint: &str) -> Result<Account, BoxError> {
        chosen(
            env::var("KAMCHATKA_SYSTEM1_API_KEY").ok(),
            key_for(session_endpoint).ok(),
            env::var("OPENROUTER_API_KEY").ok(),
            session_endpoint,
            &base_url()?,
        )
    }

    /// Which key may pay, and whether any may.
    ///
    /// note: split out from [`account`] so the rule can be checked without the environment; the
    /// rest reads the environment and decides nothing. The rule can leak a credential, so it wants
    /// a test with no key.
    ///
    /// note: a borrowed key is borrowed only where both ends are OpenRouter's. `own` is
    /// whatever the conversation's endpoint issued, so it is OpenRouter's only where the
    /// conversation goes there; an advisor at a local engine would otherwise be handed an
    /// OpenRouter credential it has no business with. `OPENROUTER_API_KEY` is OpenRouter's by its
    /// name.
    fn chosen(
        dedicated: Option<String>,
        own: Option<String>,
        openrouter: Option<String>,
        session_endpoint: &str,
        advisor_endpoint: &str,
    ) -> Result<Account, BoxError> {
        // note: a key set to nothing is not set, as `keyed` reads the session's: the first one
        // found wins, so `KAMCHATKA_SYSTEM1_API_KEY=` left in a `.env` was a dedicated key that
        // sent nothing, ahead of the key that could have paid and the refusal below
        let set = |key: Option<String>| key.filter(|key| !key.is_empty());
        let (dedicated, own, openrouter) = (set(dedicated), set(own), set(openrouter));
        if let Some(key) = dedicated {
            return Ok(Account::Dedicated(key));
        }

        // note: Workers AI is the one address besides OpenRouter's known to check a key; it is a
        // Cloudflare account and known not to take a borrowed key, so no key there means a 401 on
        // the first command, not a session without an advisor. Checked here, before anything runs
        if system1::is_workers_ai(advisor_endpoint) {
            return Err(format!(
                "--rate-shell-commands needs a Cloudflare API token for {}: set \
                 KAMCHATKA_SYSTEM1_API_KEY to one that may use Workers AI",
                shown(advisor_endpoint)
            )
            .into());
        }

        // note: no key rather than a refusal, for the reason a session needs none - see `key_for`.
        // An engine that checks one answers the first question with a 401
        if !is_openrouter(advisor_endpoint) {
            return Ok(Account::Keyless);
        }

        own.filter(|_| is_openrouter(session_endpoint))
            .or(openrouter)
            .map(Account::Borrowed)
            .ok_or_else(|| {
                format!(
                    "--rate-shell-commands needs an OpenRouter key: set OPENROUTER_API_KEY, or \
                     KAMCHATKA_SYSTEM1_API_KEY. This session talks to {}, so its own key is not \
                     OpenRouter's to borrow",
                    shown(session_endpoint)
                )
                .into()
            })
    }

    /// Builds the advisor from the environment, checking that the model it names is served.
    ///
    /// note: the listing is asked for here, not on the first refusal, for the reason
    /// `Gemini::probe` is called at startup: an unserved model name returns a 400, and the moment
    /// to find that out is before a session runs, not when a permission question first depends on
    /// it.
    pub async fn connect(session_endpoint: &str) -> Result<Arc<dyn SystemOne>, BoxError> {
        let model = model()?;
        let account = account(session_endpoint)?;
        // note: checked as the session's address is, not left to the probe below: an address no
        // request can be built on has no listing, and the probe says nothing about an address with
        // no listing
        let url = addressed("KAMCHATKA_SYSTEM1_BASE_URL", base_url()?)?;
        let engine =
            Arc::new(Client::new(model, url, account.api_key()).attributed_to(attribution()));
        engine.probe().await;

        Ok(engine)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Whether a credential is sent to a service that did not issue it.
        ///
        /// note: a key is an OpenRouter key because it is sent to OpenRouter, not because of the
        /// variable it was read from. `KAMCHATKA_API_KEY` is whatever the endpoint it points at
        /// issued. Every address below is one this program documents somebody pointing it at.
        #[test]
        fn a_key_is_only_borrowed_where_it_is_openrouters() {
            let openrouter = "https://openrouter.ai/api/v1";
            let dedicated = || Some("sk-held-for-advice".to_owned());
            let own = || Some("sk-the-session-key".to_owned());
            let named = || Some("sk-or-by-name".to_owned());

            // a dedicated key pays wherever the session and the advisor are pointed
            for (session, advisor) in [
                (openrouter, openrouter),
                ("http://localhost:11434/v1", openrouter),
                (openrouter, "http://127.0.0.1:8000/v1"),
            ] {
                let account = chosen(dedicated(), own(), named(), session, advisor)
                    .expect("a dedicated key pays");
                assert!(
                    matches!(&account, Account::Dedicated(_)),
                    "{session} {advisor}"
                );
                assert_eq!(account.api_key(), "sk-held-for-advice");
            }

            // without one, the session's own key pays where it is OpenRouter's, ahead of the one
            // by name
            let borrowed = chosen(None, own(), named(), openrouter, openrouter)
                .expect("an OpenRouter session may spend its own key at OpenRouter");
            assert!(matches!(&borrowed, Account::Borrowed(_)));
            assert_eq!(borrowed.api_key(), "sk-the-session-key");

            // and where it is not: each holds a key somebody else issued, the last one because a
            // host is not a suffix match. `OPENROUTER_API_KEY` pays, or nothing does
            for elsewhere in [
                "http://localhost:11434/v1",
                "https://generativelanguage.googleapis.com/v1beta",
                "https://api.openai.com/v1",
                "https://openrouter.ai.example.com/api/v1",
            ] {
                let named_pays = chosen(None, own(), named(), elsewhere, openrouter)
                    .expect("an OpenRouter key by name pays at OpenRouter");
                assert_eq!(named_pays.api_key(), "sk-or-by-name", "{elsewhere}");

                let refused = chosen(None, own(), None, elsewhere, openrouter)
                    .expect_err("a key that is not OpenRouter's is not spent there");
                let said = refused.to_string();
                assert!(said.contains("OPENROUTER_API_KEY"), "{said}");
                // and it names the address it refused over, since the alternative is somebody
                // reading "needs a key" while holding one
                assert!(said.contains(elsewhere), "{said}");
            }

            // an advisor pointed somewhere other than OpenRouter gets no OpenRouter key: not the
            // session's, not the named one
            for advisor in [
                "http://127.0.0.1:8000/v1",
                "https://openrouter.ai.example.com/api/v1",
            ] {
                let keyless = chosen(None, own(), named(), openrouter, advisor)
                    .expect("an engine of one's own may check no key");
                assert!(matches!(&keyless, Account::Keyless), "{advisor}");
                assert_eq!(
                    keyless.api_key(),
                    "",
                    "a borrowed key is not sent past OpenRouter"
                );
            }

            // a session with no key is refused where the advice goes to OpenRouter, which checks
            // one, whatever the session is pointed at
            assert!(chosen(None, None, None, openrouter, openrouter).is_err());
            assert!(chosen(None, None, None, "http://localhost:11434/v1", openrouter).is_err());

            // and where it goes to Workers AI, which takes a Cloudflare token and no OpenRouter
            // key, it is refused unless one was held for it - borrowing nothing on the way
            let workers = "https://api.cloudflare.com/client/v4/accounts/abc/ai/run";
            let refused = chosen(None, own(), named(), openrouter, workers)
                .expect_err("Workers AI checks a key, and none here is Cloudflare's");
            let said = refused.to_string();
            assert!(said.contains("KAMCHATKA_SYSTEM1_API_KEY"), "{said}");
            assert!(said.contains(workers), "{said}");
            let held = chosen(dedicated(), own(), named(), openrouter, workers)
                .expect("a token held for the advisor pays there");
            assert!(matches!(&held, Account::Dedicated(_)));

            // and neither refusal says a password an address carries, as no line here does
            let workers = "https://user:hunter2@api.cloudflare.com/client/v4/accounts/abc/ai/run";
            let said = chosen(None, own(), named(), openrouter, workers)
                .expect_err("Workers AI checks a key")
                .to_string();
            assert!(!said.contains("hunter2"), "{said}");
            let elsewhere = "http://user:hunter2@localhost:11434/v1";
            let said = chosen(None, None, None, elsewhere, openrouter)
                .expect_err("OpenRouter checks a key")
                .to_string();
            assert!(!said.contains("hunter2"), "{said}");
        }

        /// A key set to nothing is a key not set, the advisor's as much as the session's.
        ///
        /// note: `KAMCHATKA_SYSTEM1_API_KEY=` left in a `.env` was a dedicated key, and the first
        /// one wins: an advisor sent no key and was told so as a 401 on every command, with the
        /// borrowed key it could have had and the Workers AI refusal both passed over.
        #[test]
        fn a_key_set_to_nothing_is_not_a_key() {
            let openrouter = "https://openrouter.ai/api/v1";
            let blank = || Some(String::new());

            let borrowed = chosen(
                blank(),
                blank(),
                Some("sk-or-by-name".to_owned()),
                openrouter,
                openrouter,
            )
            .expect("the key by name pays");
            assert!(matches!(&borrowed, Account::Borrowed(_)), "{borrowed:?}");
            assert_eq!(borrowed.api_key(), "sk-or-by-name");

            assert!(chosen(blank(), blank(), blank(), openrouter, openrouter).is_err());
            let workers = "https://api.cloudflare.com/client/v4/accounts/abc/ai/run";
            assert!(chosen(blank(), None, None, openrouter, workers).is_err());
        }

        /// Which account is which, said out loud; the key never is.
        ///
        /// note: an account is decided in an `assert_eq!`, a panic message or a log line, and the
        /// field is a credential, so a `Debug` that named it would put somebody's key wherever such
        /// a line ends up. A reader needs to know which of the two accounts was chosen.
        #[test]
        fn an_account_says_which_it_is_and_never_says_its_key() {
            let held = [
                (
                    Account::Dedicated("apikey_typesafe".to_owned()),
                    "Dedicated",
                ),
                (
                    Account::Borrowed("sk-the-session-key".to_owned()),
                    "Borrowed",
                ),
            ];

            for (account, which) in held {
                let said = format!("{account:?}");
                assert_eq!(said, format!("Account::{which}(<key>)"), "{said}");
                // and the whole of it, in the shapes a key is written in
                for key in ["apikey_typesafe", "sk-the-session-key"] {
                    assert!(!said.contains(key), "the key is in `{said}`");
                }
            }
        }
    }
}

/// The same four variables, pointed at Google's own API.
pub mod gemini {
    use super::*;

    /// The endpoint to talk to; Google's own unless told otherwise.
    pub fn base_url() -> String {
        address_in("KAMCHATKA_BASE_URL").unwrap_or_else(|| DEFAULT_BASE_URL.to_owned())
    }

    /// Builds a provider from the environment, asking the endpoint for the model's limit.
    ///
    /// note: no attribution. OpenRouter keeps a ranking of the apps calling it; there is nothing to
    /// tell Google that it has asked for.
    ///
    /// note: the model is optional for the reason above. Without one, the probe asks for
    /// `{base}/models/{model}` by name, so it would ask the endpoint about a model called nothing.
    pub async fn connect(model: Option<&str>) -> Result<Arc<Gemini>, BoxError> {
        let provider = built(model)?;
        if model.is_some() {
            provider.probe().await;
        }

        Ok(provider)
    }

    /// [`connect`] without asking the endpoint anything; see [`super::unprobed`].
    pub(crate) fn built(model: Option<&str>) -> Result<Arc<Gemini>, BoxError> {
        Ok(Arc::new(
            Gemini::new(
                model.unwrap_or_default(),
                addressed("KAMCHATKA_BASE_URL", base_url())?,
                key_for(&base_url())?,
            )
            .with_context_limit(checked_limit()?),
        ))
    }
}

/// The same four variables, pointed at Anthropic's own API - and `ANTHROPIC_API_KEY`, where they
/// are.
pub mod anthropic {
    use super::*;

    /// The endpoint to talk to; Anthropic's own unless told otherwise.
    ///
    /// note: OpenRouter also serves this dialect at `https://openrouter.ai/api/v1`; a model there
    /// is asked in its own dialect, not through the OpenAI one.
    pub fn base_url() -> String {
        address_in("KAMCHATKA_BASE_URL").unwrap_or_else(|| ANTHROPIC_BASE_URL.to_owned())
    }

    /// The key: `ANTHROPIC_API_KEY` where the requests go to Anthropic, and otherwise the one
    /// every other dialect reads.
    ///
    /// note: read only for Anthropic's own address, because a key belongs to whoever issued it,
    /// and one somebody exported for Anthropic has no business being sent to OpenRouter. Read
    /// before `KAMCHATKA_API_KEY` in this dialect alone, as it always has been; [`key_for`] reads it
    /// after, as it reads the other issuers' keys.
    fn key(url: &str) -> Result<String, BoxError> {
        match env::var("ANTHROPIC_API_KEY")
            .ok()
            .filter(|key| is_anthropic(url) && !key.is_empty())
        {
            Some(key) => Ok(key),
            None => key_for(url),
        }
    }

    /// Builds a provider from the environment, asking the endpoint what the model takes.
    ///
    /// note: the model optional, for the reason the Gemini one gives. Attributed, unlike that one,
    /// since OpenRouter serves this API too and ranks the apps calling it here as it does for chat
    /// completions; the provider sends the headers only to OpenRouter.
    pub async fn connect(model: Option<&str>) -> Result<Arc<Anthropic>, BoxError> {
        let provider = built(model)?;
        if model.is_some() {
            provider.probe().await;
        }

        Ok(provider)
    }

    /// [`connect`] without asking the endpoint anything; see [`super::unprobed`].
    pub(crate) fn built(model: Option<&str>) -> Result<Arc<Anthropic>, BoxError> {
        let url = base_url();
        Ok(Arc::new(
            Anthropic::new(
                model.unwrap_or_default(),
                addressed("KAMCHATKA_BASE_URL", url.clone())?,
                key(&url)?,
            )
            .with_context_limit(checked_limit()?)
            .attributed_to(attribution()),
        ))
    }
}

#[cfg(test)]
mod tests {

    /// A key named for who issued it goes to them and nowhere else; the one set for this program
    /// goes wherever it was pointed.
    ///
    /// note: every address here is one this program documents somebody pointing it at, and every
    /// key is exported at once - which is the case that leaked: an OpenRouter key went to OpenAI,
    /// and either went to Google, Anthropic or a local server whenever `KAMCHATKA_API_KEY` was not
    /// set.
    #[test]
    fn a_key_goes_only_to_whoever_issued_it() {
        let every = |name: &str| match name {
            "OPENROUTER_API_KEY" => Some("sk-or".to_owned()),
            "OPENAI_API_KEY" => Some("sk-openai".to_owned()),
            _ => None,
        };
        let every = |name: &str| match name {
            "ANTHROPIC_API_KEY" => Some("sk-ant".to_owned()),
            name => every(name),
        };
        for (url, sent) in [
            ("https://openrouter.ai/api/v1", Some("sk-or")),
            ("https://api.openai.com/v1", Some("sk-openai")),
            // whatever the dialect: Anthropic's own address serves the OpenAI one too
            ("https://api.anthropic.com/v1", Some("sk-ant")),
            // the ones that refuse a request without a key, refused at startup rather than sent
            // somebody else's
            ("https://generativelanguage.googleapis.com/v1beta", None),
            // and the ones that take none, sent none
            ("http://localhost:11434/v1", Some("")),
            ("https://gateway.example.com/v1", Some("")),
        ] {
            let got = keyed(url, every);
            assert_eq!(got.as_deref().ok(), sent, "{url}");
        }

        // the program's own key is the person's choice for wherever they pointed it
        let own = |name: &str| (name == "KAMCHATKA_API_KEY").then(|| "sk-own".to_owned());
        for url in [
            "https://openrouter.ai/api/v1",
            "https://api.openai.com/v1",
            "https://api.anthropic.com/v1",
            "http://localhost:11434/v1",
        ] {
            assert_eq!(keyed(url, own).ok().as_deref(), Some("sk-own"), "{url}");
        }

        // an empty string is not set: it does not take precedence over a real key, nor count as a
        // key where one is needed
        let emptied = |name: &str| match name {
            "KAMCHATKA_API_KEY" => Some(String::new()),
            "OPENROUTER_API_KEY" => Some("sk-or".to_owned()),
            _ => None,
        };
        let got = keyed("https://openrouter.ai/api/v1", emptied);
        assert_eq!(got.ok().as_deref(), Some("sk-or"));
        let empty = |_: &str| Some(String::new());
        assert!(keyed("https://openrouter.ai/api/v1", empty).is_err());

        // and a refusal names the variable that address reads
        let none = |_: &str| None;
        let said = keyed("https://api.openai.com/v1", none)
            .unwrap_err()
            .to_string();
        assert!(
            said.starts_with("set OPENAI_API_KEY (or KAMCHATKA_API_KEY)"),
            "{said}"
        );
        let said = keyed("https://openrouter.ai/api/v1", none)
            .unwrap_err()
            .to_string();
        assert!(
            said.starts_with("set OPENROUTER_API_KEY (or KAMCHATKA_API_KEY)"),
            "{said}"
        );
        let said = keyed("https://api.anthropic.com/v1", none)
            .unwrap_err()
            .to_string();
        assert!(
            said.starts_with("set ANTHROPIC_API_KEY (or KAMCHATKA_API_KEY)"),
            "{said}"
        );
        let said = keyed("https://generativelanguage.googleapis.com/v1beta", none)
            .unwrap_err()
            .to_string();
        assert!(said.starts_with("set KAMCHATKA_API_KEY:"), "{said}");
    }
    use super::*;

    /// A key is asked for only where the service is known to refuse every request without one.
    ///
    /// note: the two defaults, under the spellings somebody copies them in, and the addresses a
    /// model served on the machine is reached at - which are the reason a key is not a
    /// prerequisite any more.
    #[test]
    fn only_the_services_that_check_a_key_need_one() {
        for checks in [
            "https://openrouter.ai/api/v1",
            "https://eu.openrouter.ai/api/v1",
            DEFAULT_BASE_URL,
            "https://generativelanguage.googleapis.com/v1beta/openai",
            "https://GenerativeLanguage.googleapis.com:443/v1beta",
            ANTHROPIC_BASE_URL,
            "https://api.anthropic.com:443/v1",
        ] {
            assert!(checks_a_key(checks), "{checks}");
        }

        for checks_none in [
            "http://localhost:11434/v1",
            "http://127.0.0.1:8080/v1",
            "http://gpu-box.lan:8000/v1",
            "https://generativelanguage.googleapis.com.example.com/v1beta",
            "https://openrouter.ai.example.com/api/v1",
        ] {
            assert!(!checks_a_key(checks_none), "{checks_none}");
        }
    }

    /// Only Anthropic's own address is Anthropic's: `ANTHROPIC_API_KEY` is read for it, and nowhere
    /// else, whatever the port or user before the `@`.
    #[test]
    fn only_anthropics_own_address_is_anthropics() {
        for anthropic in [
            ANTHROPIC_BASE_URL,
            "https://api.anthropic.com:443/v1",
            "https://user:pw@api.anthropic.com/v1",
        ] {
            assert!(is_anthropic(anthropic), "{anthropic}");
        }

        for not in [
            "https://openrouter.ai/api/v1",
            "https://api.openai.com/v1",
            "https://generativelanguage.googleapis.com/v1beta",
            "http://localhost:11434/v1",
            "https://api.anthropic.com.example.com/v1",
        ] {
            assert!(!is_anthropic(not), "{not}");
        }
    }
}
