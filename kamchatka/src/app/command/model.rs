//! The commands about the model a session talks to and how: `/endpoint`, `/model`, `/models`,
//! `/params` and `/limit`.

use std::sync::Arc;

use nachalnik::{Calibration, Kernel, Params};
use nachalnik_providers::Dialect;
use serde_json::Value;

use crate::{
    app::{App, Speaker, text::thousands},
    tools::Limits,
};

/// Tells the kernel about a switch that has settled: handed the provider where it held none and the
/// switch `named` a model, told its provider changed otherwise. The end of `/model`, `/endpoint`
/// and the look at the model a session starts with.
///
/// note: after the switch rather than before it, so nothing reads a model whose name is still
/// empty. A session started without `-m` holds no provider until a model is named, and told that
/// its provider changed, a kernel holding none has nothing to have changed - the switch was
/// announced and the session went on with no model. Where the kernel has one already, it is this
/// same object, switched in place, so it is told rather than handed it again: setting it would ask
/// what it was after the switch and record the change as from the new model to itself.
pub(super) fn hand_over(kernel: &Kernel, provider: Arc<dyn Dialect>, named: bool) {
    match kernel.model_info() {
        None if named => {
            kernel.set_provider(provider);
        }
        _ => {
            kernel.provider_changed();
        }
    }
}

/// The model an endpoint serves, where it lists exactly one.
///
/// note: one and only one, because then there is nothing to choose: a local server with one model
/// loaded is the case, and that model is the one the person meant. An endpoint listing several - a
/// hosted service, an ollama with more than one pulled, a llama-server routing between models -
/// leaves the choice to the person, and one that lists none, or will not say, leaves it too.
async fn only_model(provider: &dyn Dialect) -> Option<String> {
    match provider.models().await.as_slice() {
        [only] if !only.is_empty() => Some(only.clone()),
        _ => None,
    }
}

/// Parameters that shape how an answer is delivered rather than what the model does. Every endpoint
/// of the dialect reads them; no model lists them.
///
/// note: they are not ignored, so they are not listed as ignored. `stream: false` turns the answer
/// into one body even on a model whose list has no word for it.
const TRANSPORT: [&str; 2] = ["stream", "stream_options"];

/// The fields of a request that any dialect builds from the session - the context, the tools and
/// the model - which each leaves off the wire when a parameter names one.
///
/// note: refused here as well, and in the union of them, because a dialect skipping one says
/// nothing where a person can see it: set and then silently not sent, it would read on the
/// `/params` line as a parameter in force. `contents` means nothing to the other dialects, so
/// refusing it there costs nothing.
const BUILT: [&str; 7] = [
    "model",
    "messages",
    "tools",
    "contents",
    "systemInstruction",
    "system",
    "input",
];

impl App {
    /// `/endpoint`: where requests go, said with nothing given, or moved to an address and
    /// optionally a model there.
    pub(super) fn endpoint(&mut self, rest: &str) {
        if rest.is_empty() {
            let endpoint = crate::endpoint::shown(&self.provider.endpoint());
            self.say(Speaker::Note, format!("requests go to {endpoint}"));
            return;
        }
        // `URL MODEL`: a model belongs to the address that serves it. Switching one and keeping the
        // other is how a session ends up asking the ollama on this machine for `gemini-3.6-flash`.
        // Given no model, the old name is kept, and the new endpoint is asked whether it has one by
        // that name
        let (url, model) = match rest.split_once(char::is_whitespace) {
            Some((url, model)) => (url.to_owned(), Some(model.trim().to_owned())),
            None => (rest.to_owned(), None),
        };
        // refused before anything is announced or changed, so the session keeps its address rather
        // than switching to one no request can reach
        if !crate::endpoint::is_an_address(&url) {
            self.say(
                Speaker::Error,
                format!(
                    "`{url}` is not an address: it wants http:// or https:// and a host, \
                     and no `?` or `#`, as in `/endpoint http://localhost:11434/v1`; \
                     requests still go to {}",
                    crate::endpoint::shown(&self.provider.endpoint())
                ),
            );
            return;
        }
        let provider = self.provider.clone();
        // the address requests will go to: this without the trailing `/` that a copied address
        // often carries. Said as typed, it named an address the provider trims
        let shown = crate::endpoint::shown(url.trim_end_matches('/'));
        self.say(
            Speaker::Note,
            match (&model, self.kernel.model_info()) {
                (Some(model), _) => format!("{model} at {shown}, from now on"),
                (None, Some(info)) => format!(
                    "requests now go to {shown}, still asking for {}; the key is the one \
                     this started with",
                    info.model
                ),
                // a session that has not picked a model: there is no name to carry over. Saying
                // it is "still asking for" nothing reads as a model called nothing, not as the gap
                // it is. Whether the new address picks one for it is said once its list is in
                (None, None) => format!("requests now go to {shown}"),
            },
        );
        // for the reason `/model` drops them. The same name at a different address is a different
        // model, and this command says so
        self.forget_the_last_model();
        // the new endpoint has a context limit of its own, and a list of what it serves;
        // both are round trips, the screen should not stop for them, and the next line does
        // and then the kernel is told, as `/model` tells it
        //
        // note: which compares what the provider reports about itself, the address among
        // it - so a `/endpoint` that keeps the model's name is a `model.changed` in the
        // record like one that does not, and a session resumed from it can say where it
        // had been talking
        let kernel = self.kernel.clone();
        let named = model.as_deref().is_some_and(|model| !model.is_empty());
        if !named && self.kernel.model_info().is_none() {
            self.adopt_the_only_model(Some(url));
            return;
        }
        self.switch(async move {
            provider.set_endpoint(url, model).await;
            hand_over(&kernel, provider, named);
        });
    }

    /// Asks the endpoint about the model this session starts with - its context limit, what it
    /// takes, whether it is served there - while the screen is already up, and holds the first
    /// line until the answer is in, as a `/model` switch does; see [`App::in_flight`].
    ///
    /// note: a switch to the model the session already has, because that is the question a switch
    /// asks, and the kernel is told the same way. It was asked before the session was wired, and
    /// the screen waited for it: on every `-r`, which names the model the record last talked to,
    /// that was a listing and, where the listing named no context length, a question to the
    /// address about whether it is an ollama.
    ///
    /// note: where no model is named, the endpoint is asked what it serves instead, and a session
    /// at one that serves a single model takes it and says so; see `only_model`. Otherwise the
    /// session holds no provider until `/model` picks one, and that switch asks.
    pub fn look_up_the_model(&mut self) {
        let model = self.provider.model();
        if model.is_empty() {
            self.adopt_the_only_model(None);
            return;
        }
        let (provider, kernel) = (self.provider.clone(), self.kernel.clone());
        self.switch(async move {
            provider.set_model(model).await;
            hand_over(&kernel, provider, true);
        });
    }

    /// Says that the session has no model yet, and how to pick one.
    ///
    /// note: one sentence for the places it is said: when a session starts with no model, when the
    /// look at what its endpoint serves found none to take, and when `/model` is asked about one.
    pub fn say_there_is_no_model(&mut self) {
        self.say(Speaker::Note, self.no_model_yet());
    }

    /// What a session with no model says about getting one.
    pub(super) fn no_model_yet(&self) -> String {
        let host = self.provider.host();
        format!("no model yet: `/model ID` picks one, and `/models` lists what {host} serves")
    }

    /// Whether the session is still asking its endpoint for a model to take.
    ///
    /// note: for the line a session starts with, which would say there is no model a moment
    /// before the session takes one. While this is true, the look says which it was when it ends.
    pub fn finding_the_model(&self) -> bool {
        self.kernel.model_info().is_none() && self.settling.is_some()
    }

    /// Takes the model the endpoint serves, where it serves one, for a session that has none -
    /// after moving to `url` first, for an `/endpoint` that named no model.
    ///
    /// note: a switch like any other, so the first line waits for it as it waits for a named
    /// model's look; a message sent before the list was in would be refused for want of a model
    /// the endpoint was about to give it. The kernel is handed the provider only where a model was
    /// taken.
    ///
    /// note: a move that found no model is not in the record. The kernel records a move as a
    /// change of model, and one that holds no provider has no model to have changed, so a session
    /// resumed from that record cannot say where it was pointed until a model is named there.
    ///
    /// note: said rather than done quietly, because the model is what the session spends on, and
    /// one nobody named should not be one nobody was told about. Where no model was taken after a
    /// move, what to do next is said instead, as `/endpoint` said it before it asked.
    fn adopt_the_only_model(&mut self, url: Option<String>) {
        let (provider, kernel) = (self.provider.clone(), self.kernel.clone());
        let moved = url.is_some();
        let (settling, _) = self.send_out(
            None,
            "the switch",
            async move {
                if let Some(url) = url {
                    provider.set_endpoint(url, None).await;
                }
                let only = only_model(&*provider).await;
                if let Some(model) = &only {
                    provider.set_model(model.clone()).await;
                    hand_over(&kernel, provider, true);
                }
                only
            },
            move |app, only| match only {
                Some(model) => app.say(
                    Speaker::Note,
                    format!("the endpoint serves one model, {model}, so this session uses it"),
                ),
                None if moved => app.say(
                    Speaker::Note,
                    "there is still no model, and `/models` lists what this one serves",
                ),
                // the line the session starts with, held until now so it does not say there is no
                // model while the endpoint was still being asked for one
                None => app.say_there_is_no_model(),
            },
        );
        self.settling = Some(settling);
    }

    /// `/params` sets one parameter to a JSON value or takes it away with `null`, then shows what
    /// is set and what the model makes of it.
    ///
    /// note: a key with a `.` is a path into a parameter: `generationConfig.temperature` is
    /// `temperature` inside `generationConfig`. Google's dialect keeps its sampling knobs there,
    /// and setting the whole of `generationConfig` to change one would take the rest away. No
    /// parameter of the other dialects has a `.` in its name.
    pub(super) fn params(&mut self, rest: &str) {
        // a key alone is half a command, and taken as `/params` it listed the parameters
        // as if it had done something - which reads as the key having been set, or taken
        // away, depending on what was meant
        let named = rest.trim();
        if !named.is_empty() && !named.contains(char::is_whitespace) {
            self.say(
                Speaker::Error,
                format!(
                    "`/params {named}` needs a JSON value after it; `/params {named} \
                     null` takes it away, and `/params` on its own lists them"
                ),
            );
            return;
        }
        if let Some((key, value)) = rest.split_once(char::is_whitespace) {
            let key = key.trim();
            if key.split('.').any(str::is_empty) {
                self.say(
                    Speaker::Error,
                    format!(
                        "`{key}` is not a parameter: a `.` goes between two names, as in \
                         `generationConfig.temperature`"
                    ),
                );
                return;
            }
            let value = match serde_json::from_str(value.trim()) {
                Ok(value) => value,
                Err(e) => {
                    self.say(Speaker::Error, format!("{key} needs a JSON value: {e}"));
                    return;
                }
            };
            let mut params = self.kernel.params();
            match value {
                // note: `null` takes a parameter away rather than sending one. An absent field
                // leaves the choice to the endpoint; without this, nothing once set could be taken
                // back short of `/restart`. This arm sits ahead of the refusal below so a null
                // arriving in a snapshot can be taken away too
                serde_json::Value::Null => taken(&mut params, key),
                _ if key
                    .split('.')
                    .next()
                    .is_some_and(|top| BUILT.contains(&top)) =>
                {
                    self.say(
                        Speaker::Error,
                        format!(
                            "{key} is built from the session rather than set, so a \
                             parameter of that name is not sent"
                        ),
                    );
                    return;
                }
                value => put(&mut params, key, value),
            }
            self.kernel.set_params(params);
        }
        let params = self.kernel.params();
        let json = serde_json::to_string(&params).unwrap_or_default();
        self.say(Speaker::Note, format!("parameters: {json}"));

        // note: this runs before the listing is consulted, because it is not a claim about what the
        // model takes but about what this program can read back. A parameter that makes the stream
        // send the whole answer again has its effect in the transcript, the context and the log. An
        // endpoint publishing no list at all (ollama, a bare proxy) returns early below and would
        // never be told
        for (name, does) in nachalnik_providers::openai::NOT_A_STREAM {
            if params.get(name).is_some_and(|set| set != false) {
                self.say(Speaker::Error, format!("{name} {does}"));
            }
        }

        // an empty list means the endpoint published none, not that the model takes none. ollama
        // and a bare OpenAI-compatible proxy both say nothing here, and inventing a restriction
        // from their silence would be worse than saying nothing back
        let Some(info) = self
            .kernel
            .model_info()
            .filter(|it| !it.parameters.is_empty())
        else {
            return;
        };
        let takes = |key: &str| info.parameters.iter().any(|name| name == key);
        // what is set, by the names the listing would give it
        let set = by_name(&params, &info.parameters);

        // A parameter the model does not take is not refused: it is sent and ignored, and the run
        // it was supposed to change is the same run it would have been - a `seed` that buys no
        // reproducibility, silently
        let ignored: Vec<&str> = set
            .iter()
            .map(|(key, _)| key.as_str())
            .filter(|key| !takes(key) && !TRANSPORT.contains(key))
            .collect();
        if !ignored.is_empty() {
            // note: two messages because the list supports two different claims. Where the list is
            // everything the model takes, a missing parameter is sent and ignored, and the error
            // says so. Where it lists only sampling parameters, absence settles nothing:
            // `reasoning_effort` is not among `mercury-2.5`'s and is read anyway, so calling it
            // ignored would invent a restriction from an incomplete list. It says what it knows, so
            // the error is downgraded to a note: not knowing is not a fault
            let (speaker, said) = match self.provider.lists_every_parameter() {
                true => (
                    Speaker::Error,
                    format!(
                        "{} does not list {}: sent, and ignored",
                        info.model,
                        ignored.join(", ")
                    ),
                ),
                false => (
                    Speaker::Note,
                    format!(
                        "{} publishes its sampling parameters only, so nothing here says \
                         what becomes of {}: sent, and unchecked",
                        info.model,
                        ignored.join(", ")
                    ),
                ),
            };
            self.say(speaker, said);
        }

        // a bound is worth saying of one that is set, too, since that is where it can be crossed.
        // What becomes of a value over it is the endpoint's to say, not this
        for (name, set) in &set {
            let over = self.provider.published(name).maximum.filter(|most| {
                matches!((set.as_f64(), most.as_f64()), (Some(set), Some(most)) if set > most)
            });
            if let Some(most) = over {
                self.say(
                    Speaker::Note,
                    format!(
                        "{name} is {set}, and {} publishes at most {most}",
                        info.model
                    ),
                );
            }
        }

        let spare: Vec<&str> = info
            .parameters
            .iter()
            .map(String::as_str)
            // `tools` is on some endpoints' lists, and offering one this command refuses
            // would be a line contradicting the next
            .filter(|name| at(&params, name).is_none() && !BUILT.contains(name))
            .collect();
        if !spare.is_empty() {
            let all = match self.provider.lists_every_parameter() {
                true => "also takes",
                false => "also takes, of the ones it publishes",
            };
            // note: one to a line, with what the endpoint published about each beside it. A type or
            // range it did not publish is not made up: a default is a value, so its type shows in
            // it, and that is all there is to go on
            let wide = spare.iter().map(|name| name.len()).max().unwrap_or(0) + 2;
            let rows = spare
                .iter()
                .map(|name| {
                    let published = self.provider.published(name);
                    let facts = [
                        published.default.map(|it| format!("default {it}")),
                        published.maximum.map(|it| format!("at most {it}")),
                    ]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(", ");
                    format!("  {name:<wide$}{facts}").trim_end().to_owned()
                })
                .collect::<Vec<_>>()
                .join("\n");
            self.say(Speaker::Note, format!("{} {all}:\n{rows}", info.model));
        }
    }

    /// Drops the two figures that were one model's tokenizer counting one model's request.
    ///
    /// note: the anchor is what the provider charged for the last request; carrying it across
    /// reports what the last model would have charged for a request to a different one.
    /// `App::anchored` falls back after a model change; this line makes that true.
    ///
    /// note: and the correction, for the same reason. `Calibrating` is the ratio between what this
    /// counter guessed and what a provider billed, cumulative over every observation. A scale
    /// learnt from one tokenizer corrects the next model's figures, and a fresh observation from
    /// the new model is averaged into the old model's totals rather than replacing them, settling
    /// on a scale that is neither model's. It is reset through `Kernel::recalibrate` because that
    /// recounts the items too, keeping the `sending` column and budget on one scale.
    ///
    /// note: and what was said once about the endpoint - that it hides its reasoning, that it
    /// reports no usage - because it was said about the endpoint that is gone, and the next one may
    /// be the same.
    pub(super) fn forget_the_last_model(&mut self) {
        self.anchor = None;
        self.kernel.recalibrate(Calibration::default());
        (self.thought_unseen, self.unreported) = (false, false);
    }

    /// Shows the output limits, or changes one.
    ///
    /// note: a limit can be right for the other things a tool does and wrong for one call - a copy
    /// of the session asked three questions answers at the end of its deliberation, which is the
    /// part a limit cuts off. Without this, a person watching a result come back shortened could
    /// only live with it or lose the session.
    ///
    /// note: it changes the next call, not the one already shortened, and the message says which.
    /// Nothing is lost either way: the whole of a shortened result is excluded beside the copy the
    /// model was shown, and one keystroke on the context tab sends it instead.
    ///
    /// note: a row is a **subject** - `fs:read`, `context:read` - which is the same string the
    /// permissions tab is keyed on, so a person who has read one table can read the other and
    /// `--auto-allow fs:read` and `/limit fs:read` name the same thing. A tool id is not enough
    /// once one tool does things of different sizes.
    ///
    /// note: the table is the `Limits` map rather than the registry, and it holds a row for every
    /// subject this program's tools declare, whether or not this session offers them, because a
    /// limit set before a tool arrives is in force when it does. A row nobody has is marked, for
    /// the reason `introspect::if_offered` exists on the other side of the screen: a name in an
    /// answer reads as a thing that is there.
    ///
    /// note: "offered" means what the registered tools *declare*, rather than a tool id read off
    /// the front of a row. `shell` declares `exec:run`, so splitting that row on its colon and
    /// looking for a tool called `exec` would mark the one row that is certainly offered.
    pub(super) fn limit(&mut self, rest: &str) {
        let offered: Vec<String> = self
            .kernel
            .tool_specs()
            .iter()
            .flat_map(|spec| spec.capabilities.iter().map(|it| it.to_string()))
            .collect();
        let table = |limits: &Limits| {
            let rows = limits.all();
            // as wide as the widest number, so eight tools read `[1]` and a dozen do not jog the
            // column the figures are in
            let wide = rows.len().to_string().len() + 2;
            // and the names as wide as the widest, for the same reason: `context:revise_reasoning`
            // is longer than a fixed column was
            let named = rows.iter().map(|(tool, _)| tool.len()).max().unwrap_or(0) + 1;
            rows.into_iter()
                .enumerate()
                .map(|(nth, (tool, bytes))| {
                    format!(
                        "{:<wide$} {tool:<named$}{:>9} bytes{}",
                        format!("[{}]", nth + 1),
                        thousands(bytes),
                        match offered.contains(&tool) {
                            true => "",
                            false => "   · not offered",
                        }
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        };

        let mut words = rest.split_whitespace();
        let (Some(named), Some(bytes)) = (words.next(), words.next()) else {
            if !rest.trim().is_empty() {
                self.say(
                    Speaker::Error,
                    // `<subject>`, which is what the rows and the table call them. A limit is not a
                    // tool's, because one tool does five things
                    "`/limit <subject> <bytes>`, or `/limit` on its own to see them",
                );
                return;
            }
            let body = format!(
                "{}\n\nhow much of a call's output the model is shown, keyed by the same subject \
                 its permission is. `/limit <subject> <bytes>` changes one, by name or by the \
                 number beside it, from the next call onwards; the whole of anything already \
                 shortened is excluded beside it, {} from being sent instead.{}",
                table(&self.limits),
                // `/reset_state` is the same act as the key: both make the excluded copy active
                match self.keys {
                    true => "one `space` on the context tab away",
                    false => "one `/reset_state` with its number away",
                },
                match self
                    .limits
                    .all()
                    .iter()
                    .any(|(subject, _)| !offered.contains(subject))
                {
                    // said once, under the table, rather than repeated on every marked row. It is
                    // true whichever rows are marked, since which tools a session is missing is not
                    // something this sentence assumes
                    true =>
                        " A row marked `not offered` is a limit held for something no tool here \
                         declares; it is in force the moment one does, and `/tools toggle` is \
                         what offers back a tool that was turned off.",
                    false => "",
                }
            );
            self.preview("the output limits", body);
            return;
        };

        // the number the listing prints, or the name the model calls. A row out of range falls
        // through as a name and is answered with the listing, which is where the range is
        let rows = self.limits.all();
        let tool = match named.parse::<usize>() {
            Ok(nth) if (1..=rows.len()).contains(&nth) => rows[nth - 1].0.clone(),
            _ => named.to_owned(),
        };
        let tool = tool.as_str();

        let Ok(bytes) = bytes.parse::<usize>() else {
            self.say(
                Speaker::Error,
                format!("`{bytes}` is not a number of bytes"),
            );
            return;
        };
        // a limit of nothing is a tool whose every answer is a marker, which is not a limit
        // anybody means; dropping the tool is what "say nothing" is spelled
        if bytes == 0 {
            self.say(
                Speaker::Error,
                "0 would send the model nothing but a truncation marker; `/tools toggle ID` is \
                 how a tool stops being offered",
            );
            return;
        }

        match self.limits.set(tool, bytes) {
            Some(was) => self.say(
                Speaker::Note,
                format!(
                    "`{tool}` was cut at {} bytes and is now cut at {}, from its next call \
                     onwards{}",
                    thousands(was),
                    thousands(bytes),
                    // a limit that took, on something nothing here declares: a real thing to set up
                    // ahead of a toggle, and confusing to be told nothing about, since "from its
                    // next call onwards" implies there will be one
                    match offered.iter().any(|it| it == tool) {
                        true => String::new(),
                        false => format!(
                            ". nothing in this session declares `{tool}`, so it has no next call \
                             until something does"
                        ),
                    }
                ),
            ),
            None => self.say(
                Speaker::Error,
                format!("nothing here limits `{tool}`; `/limit` on its own lists what is limited"),
            ),
        }
    }

    /// Shows what `/models` came back with: on a page at the desk, and said to anybody else.
    ///
    /// note: said rather than opened where whoever asked has no keys of this program's - down a
    /// pipe, or from a client. A page used to reach them as the answer to their line, and the list
    /// now comes back after the answer has gone; the program's voice is what reaches them later.
    pub(super) fn show_models(&mut self, listed: Vec<String>, filter: &str, keys: bool) {
        // note: "did not answer with" rather than "lists no": an empty answer is an address that
        // publishes no listing *or* one that could not be reached, and the provider does not say
        // which
        if listed.is_empty() {
            self.say(
                Speaker::Error,
                format!(
                    "{} did not answer with a list of models: it may publish none, or not be \
                     reachable",
                    self.provider.host()
                ),
            );
            return;
        }

        let shown: Vec<&String> = listed
            .iter()
            .filter(|name| filter.is_empty() || name.to_lowercase().contains(filter))
            .collect();
        if shown.is_empty() {
            self.say(
                Speaker::Note,
                format!("none of the {} listed match `{filter}`", listed.len()),
            );
            return;
        }

        // the one in use is marked where it stands rather than pulled to the top, so the list
        // keeps the order the endpoint gave it
        let current = self.kernel.model_info().map(|info| info.model);
        let body = shown
            .iter()
            .map(|name| {
                let mark = match &current {
                    Some(model) if nachalnik_providers::same_model(name, model) => "▸",
                    _ => " ",
                };
                format!("{mark} {name}")
            })
            .collect::<Vec<_>>()
            .join("\n");

        // no address in the title: it is one `/endpoint` away, and the room it costs is the room
        // the line below needs to say what to do with any of this
        let title = match filter.is_empty() {
            true => format!(" {} models", shown.len()),
            false => format!(" {} of {} matching `{filter}`", shown.len(), listed.len()),
        };
        match keys {
            true => self.preview(format!("{title} · /model ID switches "), body),
            false => self.say(
                Speaker::Note,
                format!("---{title} · /model ID switches ---\n{body}"),
            ),
        }
    }
}

/// Sets the parameter named by a key. The key is a path into it, split on `.`.
///
/// note: anything in the way is replaced; a path through a number makes it an object, because the
/// requested value is what must be kept.
fn put(params: &mut Params, key: &str, value: Value) {
    let mut path = key.split('.');
    let Some(top) = path.next() else {
        return;
    };
    let mut at = params.entry(top).or_insert(Value::Null);
    for name in path {
        if !at.is_object() {
            *at = Value::Object(Params::new());
        }
        let Value::Object(inside) = at else {
            return;
        };
        at = inside.entry(name).or_insert(Value::Null);
    }
    *at = value;
}

/// Removes the parameter named by a key, and anything left empty on the way out.
///
/// note: an emptied `generationConfig` would still be sent as `{}`, so `/params` reads it as a
/// parameter still in force.
fn taken(params: &mut Params, key: &str) {
    match key.split_once('.') {
        None => {
            params.remove(key);
        }
        Some((top, rest)) => {
            let Some(Value::Object(inside)) = params.get_mut(top) else {
                return;
            };
            taken(inside, rest);
            if inside.is_empty() {
                params.remove(top);
            }
        }
    }
}

/// The value a key names, the key a path into the parameters where it has a `.`.
fn at<'a>(params: &'a Params, key: &str) -> Option<&'a Value> {
    match key.split_once('.') {
        None => params.get(key),
        Some((top, rest)) => match params.get(top) {
            Some(Value::Object(inside)) => at(inside, rest),
            _ => None,
        },
    }
}

/// What is set, named the way `listed` names it: a parameter is read field by field where the
/// listing names fields inside it, and whole where it does not.
///
/// note: so `generationConfig` set to `{"temperature": 3}` is checked as
/// `generationConfig.temperature` against the most the listing publishes for it, and
/// `thinkingConfig`, a field beside it that the listing never names, is unchecked rather than the
/// whole of `generationConfig`.
fn by_name(params: &Params, listed: &[String]) -> Vec<(String, Value)> {
    fn walk(prefix: String, value: &Value, listed: &[String], out: &mut Vec<(String, Value)>) {
        let inside = format!("{prefix}.");
        match value {
            Value::Object(fields) if listed.iter().any(|name| name.starts_with(&inside)) => {
                for (name, value) in fields {
                    walk(format!("{inside}{name}"), value, listed, out);
                }
            }
            _ => out.push((prefix, value.clone())),
        }
    }

    let mut out = Vec::new();
    for (name, value) in params {
        walk(name.clone(), value, listed, &mut out);
    }
    out
}
