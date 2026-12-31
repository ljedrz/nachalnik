//! `fs`: one tool for the filesystem, with five operations.
//!
//! note: one tool per object rather than per verb. Reading, listing, searching, writing and
//! changing part of a file are five operations on one thing, and a model choosing between five
//! tools must know which is the filesystem before it can choose.
//!
//! note: two permission subjects for the five, named for what a call does to the files rather than
//! for how it asks: `fs:read` for `read`, `glob` and `grep`, and `fs:write` for `write` and `edit`;
//! see [`subject`]. They are the two words the shell's confinement grants a path under, so a rule
//! means the same to both tools. One subject per operation let `--auto-deny fs:write` leave `edit`
//! changing files, and `--auto-deny fs:read` leave `grep` printing them.
//!
//! note: it dispatches to the five implementations rather than reimplementing them. Each already
//! knows how to ask [`Reach`](crate::sandbox::Reach) for a path, how to walk a directory and what
//! to say when it will not fit, and rewriting that here could change behaviour without meaning to.
//! What lives here is the schema, the dispatch and the two things only this level can answer:
//! which subject a call needs, and how much of its answer the model is shown.

use std::{borrow::Cow, sync::Arc};

use nachalnik::{
    BoxError, Capability, OutputSink, Tool, ToolCall, ToolOutput, ToolSpec, async_trait,
};
use serde_json::Value;

use crate::{
    sandbox::Reach,
    tools::{
        Limits,
        files::{Changing, Edit, PATH_ARG, Read, Write},
        ops::{Arg, Layout, Op, action_of, actions, inner, schema, shape, unplaced, unread},
        search::{GLOB_ARG, Glob, Grep, Looking, MATCHES, PATHS, WIDTH},
    },
};

/// What a call to `action` needs: writing for the operations that change a file, reading for the
/// rest.
pub(crate) fn subject(action: &str) -> Capability {
    match action {
        "write" | "edit" => Capability::fs("write"),
        _ => Capability::fs("read"),
    }
}

/// The five operations, what each is for, and what each reads.
///
/// note: one table rather than three: the `action` enum, the list [`unread`] holds a call to, and a
/// flat schema listing every argument any operation takes. Four things must agree about this
/// vocabulary: the enum a model chooses from, the subject each call declares, the row `/limit` keys
/// on, and what the model is allowed to pass. All four come off this.
///
/// note: an argument's description does not say which operation it belongs to. In a flat schema
/// that would be advice, not a rule; inside a branch there is nobody else to be confused with, so
/// each one says what it is and stops.
fn ops() -> Vec<Op> {
    vec![
        Op::new(
            "read",
            "reads a text file, or some of its lines. If the output would pass this tool's output \
             limit, which `setup` with `tools` shows, it stops early and says which line number to \
             pass as `from` to continue; a `from` past the end, or a file that is not UTF-8 text, \
             is refused with the reason",
            vec![
                Arg::text("path", "the file to read").needed(),
                Arg::whole(
                    "from",
                    "the first line to read, counting from 1; 1 if left out",
                ),
                Arg::whole(
                    "lines",
                    "how many lines to read from there; to the end if left out",
                ),
            ],
        ),
        Op::new(
            "glob",
            "finds paths without opening anything. Name the extension you are after - `*.rs` \
             rather than `*` - since a listing of everything stops at the limit, often before the \
             file you wanted",
            vec![
                Arg::text("pattern", GLOB_ARG).needed(),
                Arg::text("path", WHERE_GLOB),
            ],
        ),
        Op::new(
            "grep",
            "searches the contents of files for lines that match `pattern`",
            vec![
                Arg::text(
                    "pattern",
                    "a regular expression in Rust's regex syntax - `\\bKernel\\b`, `impl .* for`. \
                     It has no look-around; escape anything you mean literally: `Vec<u8>\\(`",
                )
                .needed(),
                Arg::text("path", WHERE_GREP),
                Arg::text(
                    "glob",
                    "search only the files whose path matches this glob pattern, written and \
                     matched the way the `glob` operation's `pattern` is",
                ),
                Arg::truth(
                    "ignore_case",
                    "`true` to ignore upper and lower case; false by default",
                ),
                Arg::whole(
                    "context",
                    "lines to show either side of each match, up to 10; none by default. They \
                     come as `path-line-text` where a match is `path:line:text`, and do not count \
                     towards the limit on matches",
                ),
                Arg::truth(
                    "files_only",
                    "`true` to list only the files that match and how many matches each has - \
                     `path: 12`, most first - instead of the lines; false by default. Use it for a \
                     common word, or when you do not know where something is: it costs far fewer \
                     tokens, and tells you which file to search next",
                ),
            ],
        ),
        Op::new(
            "write",
            "writes a whole file, replacing whatever was there",
            vec![
                Arg::text("path", "the file to write; missing directories are created").needed(),
                Arg::text("content", "the whole new file, written exactly as given").needed(),
            ],
        ),
        Op::new(
            "edit",
            "replaces one exact piece of text in a file with another",
            vec![
                Arg::text("path", "the file to change").needed(),
                Arg::text(
                    "old",
                    "the exact text to replace, whitespace included; include enough of the \
                     surrounding lines to make it the only match",
                )
                .needed(),
                Arg::text("new", "what to put there instead").needed(),
            ],
        ),
    ]
}

/// What `glob` and `grep` say about the path they are pointed at, which is the same thing twice.
/// Where `glob` looks.
const WHERE_GLOB: &str = "one file, listed only if it matches `pattern`, or a directory whose \
                          files at any depth are listed if they match; the working directory if \
                          left out";

/// Where `grep` looks.
const WHERE_GREP: &str = "a file to search, or a directory to search everything under; the \
                          working directory if left out. When the `glob` argument is given, a \
                          file that does not match it is skipped, even one named here";

/// The size a path has to be under, in bytes: Linux's `PATH_MAX`.
const LONGEST: usize = 4096;

/// Everything a session may do to a file, as one tool.
pub(super) struct Fs {
    read: Read,
    glob: Glob,
    grep: Grep,
    write: Write,
    edit: Edit,
    limits: Limits,
    ops: Vec<Op>,
    /// note: built once rather than per `spec`, which is called afresh for every request; a branch
    /// per operation is worth not repeating on every request.
    schema: Arc<Value>,
}

impl Fs {
    pub(super) fn new(reach: Arc<Reach>, looking: Looking, limits: Limits, layout: Layout) -> Self {
        let (ops, changing) = (ops(), Arc::new(Changing::default()));
        Self {
            read: Read(reach.clone(), limits.clone(), looking.policy.clone()),
            write: Write(reach.clone(), looking.policy.clone(), changing.clone()),
            edit: Edit(reach, looking.policy.clone(), changing),
            glob: Glob(looking.clone()),
            grep: Grep(looking),
            limits,
            schema: Arc::new(schema(&ops, layout)),
            ops,
        }
    }

    /// The operation a call names, if it names one this tool has.
    fn op(&self, call: &ToolCall) -> Option<String> {
        action_of(call, &self.ops)
    }

    /// The arguments and the operation a call names, or why it cannot be run.
    fn checked<'a>(&self, call: &'a ToolCall) -> Result<(Cow<'a, Value>, String), String> {
        // the arguments wherever the model put them, which is the one thing that has to happen
        // before anything here reads one
        let args = inner(&call.args).map_err(|misread| misread.said(Layout::of(&self.schema)))?;

        // note: the operation is checked here as well as in `needs`, because a refusal a model can
        // act on names what was wrong. Dispatching on a default runs something nobody asked for
        let Some(action) = self.op(call) else {
            let ops = actions(&self.ops);
            let does = ops.join(", ");
            let more = unplaced(&call.args, &args, &ops);
            return Err(match &args["action"] {
                // a call carrying its arguments and no `action` read as "`nothing` is not
                // something `fs` does", which names a word nobody sent
                Value::Null => format!(
                    "no `action`, and nothing was done; `fs` does {does}, named in `action`.{more}"
                ),
                Value::String(named) => {
                    format!(
                        "`{}` is not something `fs` does; it does {does}.{more}",
                        crate::tools::clipped(named)
                    )
                }
                other => format!(
                    "`action` is one word, and this one is {}; nothing was done. `fs` does {does}.",
                    crate::tools::what(other)
                ),
            });
        };

        if let Some(refusal) = unread(&action, &args, &self.ops) {
            return Err(refusal);
        }
        // note: before anything reads the path, because what refuses one names it, some of them
        // more than once. A model that put a file's contents in `path` got them all back
        if let Some(path) = args["path"].as_str().filter(|path| path.len() >= LONGEST) {
            return Err(format!(
                "`path` is longer than any path can be, and nothing was done. What arrived was \
                 `{}`. A file's contents do not go in `path`.",
                crate::tools::clipped(path)
            ));
        }

        Ok((args, action))
    }
}

#[async_trait]
impl Tool for Fs {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "fs",
            format!(
                "the filesystem. The `action` is one of `read`, `glob`, `grep`, `write` or `edit`. \
                 The working directory is {}. Every `path` is {PATH_ARG}. `glob` and `grep` walk a \
                 directory themselves rather than running `find` or `grep`. They skip what \
                 `.gitignore` names and the `.git` directory without mentioning either, and they \
                 include hidden files, whose names start with a dot. Anything else they skip - a \
                 binary or unreadable file, a pipe, a symbolic link to a place `fs` may not read - \
                 is counted on a `skipped:` line. One call returns at most {MATCHES} matching \
                 lines from `grep`, or {PATHS} files with `files_only`, and at most {PATHS} paths \
                 from `glob`. When a call reaches one of these limits, the first line of the \
                 answer says so, and there may be more. `grep` answers one match per line as \
                 `path:line:text`, and a line wider than {WIDTH} characters is cut and ends in \
                 `…`. `glob` lists only the files that matched, grouped by directory: a \
                 directory's path and a `:`, then the names in it one to a line, so a file's path \
                 is its directory joined to its name. `edit` changes nothing when `old` occurs \
                 nowhere in the file or more than once, and says which, with the count.{}",
                self.read.0.workdir.display(),
                shape(
                    Layout::of(&self.schema),
                    r#"{"action": "grep", "pattern": "fn main", "path": "src"}"#
                )
            ),
        )
        .with_schema(self.schema.clone())
        .with_capabilities([Capability::fs("read"), Capability::fs("write")])
    }

    /// note: `action` and nothing else, so a rule about `fs:read` is about reading whichever way a
    /// call asked for it. A call naming no operation it has is refused by `malformed` before the
    /// policy is asked; one that reaches here anyway declares both subjects, the strictest reading
    /// of a call nobody can place.
    fn needs(&self, call: &ToolCall) -> Vec<Capability> {
        match self.op(call) {
            Some(action) => vec![subject(&action)],
            None => self.spec().capabilities,
        }
    }

    fn limit(&self, call: &ToolCall) -> Option<usize> {
        self.limits.for_call(&self.needs(call))
    }

    fn unparsed(&self, written: &str) -> Option<String> {
        crate::tools::ops::advice(written, Layout::of(&self.schema))
    }

    /// note: what `invoke` refuses before it touches the filesystem. A call naming no operation
    /// would otherwise be put to somebody as one needing both `fs:read` and `fs:write`, and
    /// refused by name only after they had said yes to it.
    fn malformed(&self, call: &ToolCall) -> Option<String> {
        self.checked(call).err()
    }

    async fn invoke(&self, call: &ToolCall, output: OutputSink) -> Result<ToolOutput, BoxError> {
        let (args, action) = match self.checked(call) {
            Ok(checked) => checked,
            Err(refusal) => return Ok(ToolOutput::error(refusal)),
        };
        let args = &*args;

        match action.as_str() {
            "read" => self.read.invoke(args, output).await,
            "glob" => self.glob.invoke(args, output).await,
            "grep" => self.grep.invoke(args, output).await,
            "write" => self.write.invoke(args, output).await,
            "edit" => self.edit.invoke(args, output).await,
            // an operation in the table with no arm here, which `checked` lets through: said, not
            // run as some other operation
            other => Ok(ToolOutput::error(format!(
                "`{other}` is not something `fs` does; it does {}.",
                actions(&self.ops).join(", ")
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An `fs` reaching the temporary directory, under a policy nobody has answered yet.
    fn tool() -> Fs {
        let reach = || {
            Arc::new(Reach {
                workdir: std::env::temp_dir(),
                writable: Vec::new(),
                readable: Vec::new(),
                shell_readable: crate::sandbox::SYSTEM.iter().map(Into::into).collect(),
                confined: true,
            })
        };
        Fs::new(
            reach(),
            Looking {
                reach: reach(),
                policy: Arc::new(crate::tools::Careful::new()),
                limits: Limits::default(),
            },
            Limits::default(),
            Default::default(),
        )
    }

    /// Every operation needs one of the subjects the tool declares, and every subject is needed by
    /// some operation; reading needs `fs:read` and changing a file needs `fs:write`.
    ///
    /// note: what can drift: a subject no operation reaches, which a rule can name and nothing
    /// ever asks about, or an operation needing a subject the policy was never told about - a call
    /// that cannot be refused by name.
    #[test]
    fn every_operation_needs_a_subject_the_tool_declares() {
        let tool = tool();

        let spec = tool.spec();
        let needed: Vec<(&str, String)> = crate::tools::ops::offered(&spec.schema)
            .into_iter()
            .map(|action| {
                let call = ToolCall::new(
                    "c1",
                    "fs",
                    serde_json::json!({ "call": { "action": action } }),
                );
                let needs: Vec<String> =
                    tool.needs(&call).iter().map(ToString::to_string).collect();
                (action, needs.join(" "))
            })
            .collect();
        assert_eq!(
            needed,
            [
                ("read", "fs:read".to_owned()),
                ("glob", "fs:read".to_owned()),
                ("grep", "fs:read".to_owned()),
                ("write", "fs:write".to_owned()),
                ("edit", "fs:write".to_owned()),
            ]
        );
        let declared: Vec<String> = spec.capabilities.iter().map(ToString::to_string).collect();
        assert_eq!(declared, ["fs:read", "fs:write"]);
    }

    /// An argument belongs to the operations that read it, and to no others.
    ///
    /// note: this concerns what the model is offered, not the code. Under a flat schema `old` would
    /// be a well-formed argument to `fs: read`, with only its description saying otherwise; the
    /// branch says it, so this asserts on the branch.
    #[test]
    fn an_argument_is_offered_by_the_operations_that_read_it() {
        let wanted = [
            ("read", vec!["action", "from", "lines", "path"]),
            ("glob", vec!["action", "path", "pattern"]),
            (
                "grep",
                vec![
                    "action",
                    "context",
                    "files_only",
                    "glob",
                    "ignore_case",
                    "path",
                    "pattern",
                ],
            ),
            ("write", vec!["action", "content", "path"]),
            ("edit", vec!["action", "new", "old", "path"]),
        ];

        for (op, mut expected) in wanted {
            let branch = schema(&ops(), Default::default())["properties"]["call"]["anyOf"]
                .as_array()
                .expect("a branch per operation")
                .iter()
                .find(|it| it["properties"]["action"]["enum"][0] == op)
                .cloned()
                .unwrap_or_else(|| panic!("no branch for `{op}`"));

            let mut offered: Vec<&str> = branch["properties"]
                .as_object()
                .expect("a branch is an object")
                .keys()
                .map(String::as_str)
                .collect();
            offered.sort_unstable();
            expected.sort_unstable();

            assert_eq!(offered, expected, "`{op}` offers the wrong arguments");
        }
    }

    /// `fs` adds its layout's advice for a parse fault to the answer, and nothing where the layout
    /// gives none.
    ///
    /// note: the kernel puts this text straight into the answer, so both halves are what a model
    /// reads. A raw line break inside a string is a fault `ops` has advice for; an invalid escape
    /// is one measured as not helped by advice, and must get none.
    #[test]
    fn unparsed_arguments_get_the_advice_the_layout_gives_and_no_more() {
        let tool = tool();

        let newline = "{\"call\": {\"action\": \"grep\", \"pattern\": \"a\nb\"}}";
        assert_eq!(
            tool.unparsed(newline).as_deref(),
            Some("Write it with a line break inside a string written as `\\n`."),
        );

        let escape = "{\"call\": {\"pattern\": \"f\\(x\"}}";
        assert_eq!(
            tool.unparsed(escape),
            None,
            "advice about backslashes sent models astray"
        );
    }

    /// A call with no `action` reports that it has none.
    ///
    /// note: a model sent `{"glob": "**/Cargo.toml"}` and was told that "`nothing` is not
    /// something `fs` does".
    #[tokio::test]
    async fn a_call_with_no_action_is_told_it_has_none() {
        let tool = tool();
        let said = |args: Value| {
            let call = ToolCall::new("c1", "fs", args);
            let tool = &tool;
            async move {
                let out = tool
                    .invoke(&call, OutputSink::disconnected())
                    .await
                    .expect("a tool result");
                assert!(out.is_error);
                out.content.to_text().into_owned()
            }
        };

        let none = said(serde_json::json!({ "call": { "glob": "**/Cargo.toml" } })).await;
        assert!(none.contains("no `action`"), "{none}");
        assert!(!none.contains("`nothing`"), "{none}");

        let unknown = said(serde_json::json!({ "call": { "action": "frobnicate" } })).await;
        assert!(
            unknown.contains("`frobnicate` is not something `fs` does"),
            "{unknown}"
        );
    }
}
