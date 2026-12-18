"""An MCP server for `--mcp` to spawn, in plain Python and with nothing installed.

It is here rather than borrowed from `nachalnik-mcp/tests/foreign_server.py` because the two are
for different things and this crate's suite should stand on its own. That one is about the
protocol: three tools, annotations, an error result, and a second implementation for the bridge to
be measured against. This one is about the *child process* - `kamchatka::mcp::attach` is handed a
command line and splits it on whitespace, so what it needs is a path it can run, and one tool is
enough to prove a call crossed the boundary and came back.

Newline-delimited JSON-RPC over stdin and stdout, which is what the transport speaks.
"""

import json
import os
import sys
import time

TOOLS = [
    {
        "name": "hang",
        "description": "never answers",
        "inputSchema": {"type": "object", "properties": {}},
    },
    {
        "name": "add",
        "description": "adds two numbers",
        "inputSchema": {
            "type": "object",
            "properties": {"a": {"type": "number"}, "b": {"type": "number"}},
            "required": ["a", "b"],
        },
    },
]

# `--pictures` offers a tool that answers with a picture as well, for the test that one reaches the
# model; apart, so that the other tests' listings stay what they are
SCREENSHOT = {
    "name": "screenshot",
    "description": "a picture, and more text about it than an output limit lets through",
    "inputSchema": {"type": "object", "properties": {}},
}
if "--pictures" in sys.argv[1:]:
    TOOLS = TOOLS + [SCREENSHOT]


listed = [False]


def result_for(method, params):
    if method == "initialize":
        return {
            # echoing the client's version back keeps this file from going stale every time the
            # specification is revised
            "protocolVersion": params.get("protocolVersion", "2025-06-18"),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "arithmetic", "version": "0.1.0"},
        }
    if method == "tools/list":
        # `--twice` lists `add` a second time, for the refusal of a server that offers one name twice
        if "--twice" in sys.argv[1:]:
            return {"tools": TOOLS + TOOLS[-1:]}
        # `--only NAME` lists that tool alone, for two servers under one name that offer different
        # tools
        if "--only" in sys.argv[1:]:
            only = sys.argv[sys.argv.index("--only") + 1]
            return {"tools": [tool for tool in TOOLS if tool["name"] == only]}
        # `--die-after-first` answers the listing once and then stops, so that a `/restart`
        # reaches a server that was there at the start of the run and is not answering now
        if "--die-after-first" in sys.argv[1:] and listed[0]:
            sys.exit(0)
        listed[0] = True
        return {"tools": TOOLS}
    if method == "tools/call":
        args = params.get("arguments") or {}
        # a tool that will not stop, for the test that a first `ctrl+c` stops a call anyway.
        # Nothing else in that workspace refuses to stop: a provider watches the interrupt while it
        # waits, and a `shell` command is killed outright
        if params.get("name") == "hang":
            time.sleep(600)
        if params.get("name") == "add":
            total = args.get("a", 0) + args.get("b", 0)
            return {"content": [{"type": "text", "text": str(total)}]}
        # a picture beside 40,000 bytes of text, both over the 32,000 a tool's text is cut at:
        # what is cut is the text, and the picture is what the model asked for
        if params.get("name") == "screenshot":
            return {
                "content": [
                    {
                        "type": "image",
                        "mimeType": "image/png",
                        "data": "iVBORw0KGgo" + "A" * 100_000,
                    },
                    {"type": "text", "text": "x" * 40_000},
                ]
            }
        return {
            "content": [{"type": "text", "text": "no such tool"}],
            "isError": True,
        }

    return None


def main():
    # `--needs NAME` stops before the handshake unless NAME is in the environment, for the test that
    # a server is handed the program's keys, which the shell is not
    if "--needs" in sys.argv[1:] and sys.argv[sys.argv.index("--needs") + 1] not in os.environ:
        sys.exit(3)
    # `--slow SECONDS` waits that long before answering anything, for the test that several servers
    # are started at once rather than each after the last
    if "--slow" in sys.argv[1:]:
        time.sleep(float(sys.argv[sys.argv.index("--slow") + 1]))
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            message = json.loads(line)
        except json.JSONDecodeError:
            continue

        # notifications carry no id and are never answered
        if "id" not in message:
            continue

        result = result_for(message.get("method"), message.get("params") or {})
        if result is None:
            answer = {
                "jsonrpc": "2.0",
                "id": message["id"],
                "error": {"code": -32601, "message": "method not found"},
            }
        else:
            answer = {"jsonrpc": "2.0", "id": message["id"], "result": result}

        sys.stdout.write(json.dumps(answer) + "\n")
        sys.stdout.flush()


if __name__ == "__main__":
    main()
