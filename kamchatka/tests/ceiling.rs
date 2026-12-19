//! The ceiling on what `shell` keeps of a command's output, measured as memory and as what is
//! kept of a stream that is not text.
//!
//! note: a file of its own because the figure is the process's peak, which every other test in a
//! binary would add to - and the two here take turns, through `ONE_AT_A_TIME`, for the same
//! reason.

mod common;

use std::sync::Arc;

use kamchatka::tools::{Careful, KEPT, Limits, Shell};
use nachalnik::{OutputSink, Tool, test::call};
use serde_json::json;

/// Held for the whole of each test, so that neither adds to the peak the other measures.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The most this process has held at once, in bytes.
fn peak() -> usize {
    let status = std::fs::read_to_string("/proc/self/status").expect("linux says");
    let line = status
        .lines()
        .find(|line| line.starts_with("VmHWM"))
        .expect("a peak");
    let kb: usize = line
        .split_whitespace()
        .nth(1)
        .and_then(|n| n.parse().ok())
        .expect("a number");

    kb * 1024
}

/// Output that never ends a line is held to the ceiling while it is being read, not only after.
///
/// note: the ceiling was checked when a read returned, and a read of a line with no end returned
/// only when the heartbeat stopped it - a tenth of a second at the speed of a pipe, which held
/// hundreds of megabytes against a ceiling of eight. The bound here is a few ceilings, well clear
/// of both the fix and the fault.
#[tokio::test(flavor = "multi_thread")]
async fn a_line_that_never_ends_is_not_held_past_the_ceiling() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let shell = Shell {
        workdir: common::scratch("ceiling"),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        policy: Arc::new(Careful::new()),
        confined: false,
        limits: Limits::default(),
        stragglers: Default::default(),
        layout: kamchatka::tools::Layout::Wrapped,
        env_exclude: kamchatka::tools::env_exclude(),
    };
    let args = json!({ "call": { "action": "run", "cmd": "head -c 2000000000 /dev/zero" } });

    let before = peak();
    let output = shell
        .invoke(&call("c1", "shell", args), OutputSink::disconnected())
        .await
        .expect("the tool answers either way");
    let held = peak().saturating_sub(before);

    assert!(
        held < 8 * KEPT,
        "reading two gigabytes with no newline in them held {} MB",
        held >> 20
    );
    // and it was read to its end: a ceiling is only worth something on a stream that was read
    let said = output.content.to_text();
    assert!(
        said.starts_with("exit: 0"),
        "{}",
        &said[..said.len().min(200)]
    );
    let unkept: usize = said
        .split_once(" more bytes of output were read and not kept")
        .and_then(|(before, _)| before.rsplit_once('[')?.1.parse().ok())
        .unwrap_or_else(|| panic!("{}", &said[..said.len().min(200)]));
    assert!(unkept >= 2_000_000_000 - KEPT, "{unkept}");
}

/// Output that is not text is held to the ceiling as it is kept, not as it arrived.
///
/// note: a byte that is not UTF-8 is kept as the three bytes of `�`, and both streams were held to
/// the ceiling by the bytes that arrived: a line of standard output just under it, or standard
/// error up to it, came back at nearly three times the ceiling.
#[tokio::test(flavor = "multi_thread")]
async fn output_that_is_not_text_is_held_to_the_ceiling_as_it_is_kept() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let shell = Shell {
        workdir: common::scratch("unkept"),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        policy: Arc::new(Careful::new()),
        confined: false,
        limits: Limits::default(),
        stragglers: Default::default(),
        layout: kamchatka::tools::Layout::Wrapped,
        env_exclude: kamchatka::tools::env_exclude(),
    };
    let bytes = format!("head -c {} /dev/zero | tr '\\0' '\\377'", KEPT - 1024);

    for cmd in [format!("{bytes}; echo"), format!("{bytes} >&2")] {
        let args = json!({ "call": { "action": "run", "cmd": cmd } });
        let output = shell
            .invoke(&call("c1", "shell", args), OutputSink::disconnected())
            .await
            .expect("the tool answers either way");
        let kept = output.content.to_text().len();

        assert!(
            kept <= KEPT + 4096,
            "`{cmd}` kept {} MB against a ceiling of {}",
            kept >> 20,
            KEPT >> 20
        );
    }
}

/// A call dropped while its command runs stops reading the command's standard error, even where a
/// process of the command's outlives it holding the pipe.
///
/// note: the reader was a task of its own, stopped only by a call that came to its end. A call
/// dropped part way, as an interrupted turn drops one, left it reading for as long as anything held
/// the pipe, with up to `KEPT` of what it read held in memory. Stopped, its end of the pipe closes,
/// and a process still writing to it is told so by `SIGPIPE`.
#[tokio::test(flavor = "multi_thread")]
async fn a_dropped_call_stops_reading_standard_error() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let dir = common::scratch("dropped-stderr");
    let shell = Shell {
        workdir: dir.clone(),
        writable: Vec::new(),
        readable: Vec::new(),
        shell_readable: kamchatka::sandbox::SYSTEM.iter().map(Into::into).collect(),
        devices: kamchatka::sandbox::DEVICES.iter().map(Into::into).collect(),
        policy: Arc::new(Careful::new()),
        confined: false,
        limits: Limits::default(),
        stragglers: Default::default(),
        layout: kamchatka::tools::Layout::Wrapped,
        env_exclude: kamchatka::tools::env_exclude(),
    };
    // a writer in a session of its own, which the call's end does not stop, writing to standard
    // error and nowhere else
    let cmd = "setsid sh -c 'echo $$ > writer.pid; exec >/dev/null; \
               while :; do echo x >&2; sleep 0.05; done' & sleep 20";
    let args = json!({ "call": { "action": "run", "cmd": cmd } });

    let dropped = tokio::time::timeout(
        std::time::Duration::from_secs(1),
        shell.invoke(&call("c1", "shell", args), OutputSink::disconnected()),
    )
    .await;
    assert!(
        dropped.is_err(),
        "the command was meant to still be running"
    );

    let pid = std::fs::read_to_string(dir.join("writer.pid")).expect("the writer said who it is");
    let alive = format!("/proc/{}", pid.trim());
    let mut gone = false;
    for _ in 0..40 {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        if !std::path::Path::new(&alive).exists() {
            gone = true;
            break;
        }
    }
    if !gone {
        let _ = std::process::Command::new("kill").arg(pid.trim()).status();
    }
    assert!(
        gone,
        "the writer was still being read after the call was dropped"
    );
}
