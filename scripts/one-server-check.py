#!/usr/bin/env python3
"""28h-bugfixes D2: the headless Claude check of the one jawata server, the gate of every release (engine, studio, chat).

His words: "Make one server the only path. ... Make a real-client check by the headless claude client the gate before any release."

What it shows, each from evidence the client cannot fake (the engines' own logs, the client's own tool list):
  1. jawata's tool list is loaded ONCE: the client's tools hold one `search_symbols`, under the one server `jawata`, and no tool of a
     per-workspace server `jawata-<workspace>`.
  2. A call about each workspace is answered by that workspace: three throwaway engines, one sample project each; a call naming each
     project's key reaches that engine (its own log counts the call).
  3. A call naming no file or project is answered by the session's folder: the client runs inside workspace B's project.
  4. The session survives a studio restart in its middle: engine B is stopped, started again on another port with another key, the
     routes file is rewritten as the studio does, and the SAME session's next call reaches the new engine B.
  5. The size of what the client loads, before (three per-workspace servers) and after (one), from the client's own usage numbers.

BOUNDED: the client loads only the settings of an empty folder (--setting-sources project) and only the servers given here
(--strict-mcp-config), so none of the person's hooks, plugins or servers run; it may call only `search_symbols`; it runs on a cheap model
with a spending cap. The engines are throwaway, on free ports, in a temporary folder this script removes.

Exit: 0 every check passed, 1 a check failed, 2 the check could not run (never a pass).
"""
import argparse
import json
import os
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request

SAMPLES = {  # workspace -> (sample project, a class only it holds)
    "A": ("simple-maven", "Levying"),
    "B": ("simple-gradle", "Calculator"),
    "C": ("simple-maven-b", "HelloB"),
}


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


class Engine:
    def __init__(self, root, name, dist, store, project):
        self.root, self.name, self.dist, self.store, self.project = root, name, dist, store, project
        self.ws = os.path.join(root, name)
        self.proc = None
        self.port = None
        self.token = None
        self.session = None
        self.log_files = []

    def start(self):
        self.port = free_port()
        self.token = f"one-server-{self.name}-{os.getpid()}-{int(time.time())}"
        self.session = None
        log = os.path.join(self.ws, f"engine-{len(self.log_files)}.log")
        self.log_files.append(log)
        vector = []
        if subprocess.run(["java", "--add-modules", "jdk.incubator.vector", "-version"], capture_output=True).returncode == 0:
            vector = ["--add-modules", "jdk.incubator.vector"]
        self.proc = subprocess.Popen(
            ["java", *vector, f"-Djawata.experience.shared.dir={self.store}", "-Djawata.embed.disabled=true",
             "-jar", os.path.join(self.dist, "jawata.jar"), "-data", os.path.join(self.ws, "ws"),
             "-port", str(self.port), "-token", self.token],
            stdout=open(log, "w"), stderr=subprocess.STDOUT, start_new_session=True,
            # One project per engine: the engine's own single-project start, the variable it reads when no workspace.json is found.
            env={**os.environ, "JAVA_PROJECT_PATH": self.project})
        deadline = time.time() + 180
        while time.time() < deadline:
            if self.proc.poll() is not None:
                raise RuntimeError(f"engine {self.name} died on start: {tail(log)}")
            try:
                if self.project_key():
                    return
            except Exception:
                self.session = None
            time.sleep(2)
        raise RuntimeError(f"engine {self.name} did not load its project in 180 s; its last project list: "
                           f"{getattr(self, 'last_answer', 'none')[:600]}; its log: {tail(log, 6)}")

    def url(self):
        return f"http://127.0.0.1:{self.port}/mcp"

    def post(self, message):
        request = urllib.request.Request(self.url(), data=json.dumps(message).encode(), method="POST", headers={
            "Authorization": f"Bearer {self.token}", "Content-Type": "application/json", "Accept": "application/json, text/event-stream",
            **({"Mcp-Session-Id": self.session} if self.session else {})})
        with urllib.request.urlopen(request, timeout=60) as response:
            if not self.session and response.headers.get("Mcp-Session-Id"):
                self.session = response.headers.get("Mcp-Session-Id")
            body = response.read().decode()
        for line in body.splitlines():  # an SSE answer carries the JSON on a data: line
            if line.startswith("data:"):
                return json.loads(line[5:])
        return json.loads(body) if body.strip() else {}

    def call(self, tool, arguments):
        if not self.session:
            self.post({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
                "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "one-server-check", "version": "1"}}})
            self.post({"jsonrpc": "2.0", "method": "notifications/initialized"})
        answer = self.post({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": tool, "arguments": arguments}})
        return json.dumps(answer)

    def project_key(self):
        """The key of the engine's one project, wherever its answer names one; none while it loads."""
        import re
        self.last_answer = self.call("project", {"action": "list"})
        found = re.search(r'\\?"projectKey\\?"\s*:\s*\\?"([^"\\]+)', self.last_answer)
        return found.group(1) if found else None

    def stop(self):
        if self.proc and self.proc.poll() is None:
            os.killpg(self.proc.pid, signal.SIGTERM)
            try:
                self.proc.wait(timeout=30)
            except subprocess.TimeoutExpired:
                os.killpg(self.proc.pid, signal.SIGKILL)

    def calls_of(self, tool):
        count = 0
        for log in self.log_files:
            with open(log, errors="replace") as handle:
                count += sum(1 for line in handle if f"Tool {tool} completed" in line)
        return count


def tail(path, lines=15):
    try:
        with open(path, errors="replace") as handle:
            return "".join(handle.readlines()[-lines:])
    except OSError as error:
        return str(error)


def write_routes(path, engines, dropped=None):
    """The routes file the forwarder reads, as the studio writes it; `dropped` names a workspace left out (the planted break)."""
    workspaces = [{"name": e.name, "url": e.url(), "token": e.token} for e in engines if e.name != dropped]
    tmp = path + ".next"
    with open(tmp, "w") as handle:
        json.dump({"workspaces": workspaces}, handle)
    os.chmod(tmp, 0o600)
    os.replace(tmp, path)


def claude_args(claude, config, model, budget, extra):
    return [claude, "-p", "--setting-sources", "project", "--strict-mcp-config", "--mcp-config", config,
            "--model", model, "--max-budget-usd", str(budget), "--no-session-persistence", *extra]


def size_of(claude, config, cwd, model, budget):
    """The client's own count of what one trivial turn read in: the tokens of the system prompt and every tool it was given."""
    run = subprocess.run(claude_args(claude, config, model, budget, ["--output-format", "json", "Reply with exactly: OK"]),
                         cwd=cwd, capture_output=True, text=True, timeout=300)
    data = json.loads(run.stdout)
    usage = data.get("usage", {})
    return sum(usage.get(key, 0) for key in ("input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens")), data.get("total_cost_usd")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--dist", required=True, help="the engine distribution folder holding jawata.jar")
    parser.add_argument("--forwarder", required=True, help="the jawata-forwarder program")
    parser.add_argument("--samples", required=True, help="jawata-mcp's sample-projects folder")
    parser.add_argument("--claude", default=shutil.which("claude"))
    parser.add_argument("--model", default="haiku")
    parser.add_argument("--budget", type=float, default=0.60)
    parser.add_argument("--evidence", help="a file the evidence is written to as well")
    parser.add_argument("--plant-break", choices=["drop-workspace"],
                        help="prove the check can fail: the forwarder is given routes without workspace C, so it cannot reach it")
    options = parser.parse_args()
    dropped = "C" if options.plant_break == "drop-workspace" else None
    if not options.claude or not os.path.isfile(os.path.join(options.dist, "jawata.jar")) or not os.access(options.forwarder, os.X_OK):
        print("COULD NOT RUN: claude, the engine distribution or the forwarder program is missing")
        return 2

    root = tempfile.mkdtemp(prefix="jawata-one-server-check-")
    store = os.path.join(root, "store")
    engines = []
    lines = []
    say = lambda text: (lines.append(text), print(text, flush=True))
    client = None
    try:
        for name, (sample, _) in SAMPLES.items():
            ws = os.path.join(root, name)
            project = os.path.join(ws, sample)
            shutil.copytree(os.path.join(options.samples, sample), project)
            with open(os.path.join(ws, "workspace.json"), "w") as handle:
                json.dump({"version": 1, "name": name, "projects": [project]}, handle)
            engines.append(Engine(root, name, options.dist, store, project))
        for engine in engines:
            engine.start()
        keys = {engine.name: engine.project_key() for engine in engines}
        say(f"engines: " + ", ".join(f"{e.name} on {e.port} holding {keys[e.name]}" for e in engines))
        routes = os.path.join(root, "routes.json")
        write_routes(routes, engines, dropped)
        if dropped:
            say(f"PLANTED BREAK: the routes the forwarder reads leave out workspace {dropped}")

        one = os.path.join(root, "one.json")
        three = os.path.join(root, "three.json")
        with open(one, "w") as handle:
            json.dump({"mcpServers": {"jawata": {"type": "stdio", "command": options.forwarder, "args": ["--routes", routes]}}}, handle)
        with open(three, "w") as handle:
            json.dump({"mcpServers": {f"jawata-{e.name}": {"type": "http", "url": e.url(), "headers": {"Authorization": f"Bearer {e.token}"}}
                                      for e in engines}}, handle)
        folder_b = os.path.join(root, "B", SAMPLES["B"][0])

        # 5. The size, before and after.
        before, cost_before = size_of(options.claude, three, folder_b, options.model, options.budget)
        after, cost_after = size_of(options.claude, one, folder_b, options.model, options.budget)
        say(f"size: three per-workspace servers {before} tokens read by one turn, the one server {after} (cost {cost_before} and {cost_after} USD)")

        # 1 to 4. One session through the one server.
        client = subprocess.Popen(claude_args(options.claude, one, options.model, options.budget,
                                              ["--input-format", "stream-json", "--output-format", "stream-json", "--verbose",
                                               "--allowedTools", "mcp__jawata__search_symbols"]),
                                  cwd=folder_b, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)

        def send(text):
            client.stdin.write(json.dumps({"type": "user", "message": {"role": "user", "content": [{"type": "text", "text": text}]}}) + "\n")
            client.stdin.flush()
            events = []
            deadline = time.time() + 240
            while time.time() < deadline:
                line = client.stdout.readline()
                if not line:
                    break
                event = json.loads(line)
                events.append(event)
                if event.get("type") == "result":
                    break
            return events

        first = send(
            "Call the MCP tool search_symbols four times, one after another, with exactly these arguments and nothing else: "
            f"(1) query={SAMPLES['A'][1]}, projectKey={keys['A']}; (2) query={SAMPLES['B'][1]}, projectKey={keys['B']}; "
            f"(3) query={SAMPLES['C'][1]}, projectKey={keys['C']}; (4) query={SAMPLES['B'][1]} with no other argument. "
            "Then reply with one line per call, CALL1: to CALL4:, each followed by the filePath of its first result, or NONE.")
        tools = next((e.get("tools", []) for e in first if e.get("type") == "system"), [])
        search = [t for t in tools if t.endswith("__search_symbols")]
        per_workspace = [t for t in tools if t.startswith("mcp__jawata-")]
        say(f"1. tool list: {len(search)} search_symbols ({', '.join(search)}); tools of a per-workspace server: {len(per_workspace)}")
        answer1 = next((e.get("result", "") for e in first if e.get("type") == "result"), "")
        say("   client: " + " | ".join(l for l in answer1.splitlines() if l.startswith("CALL")))
        counts = {e.name: e.calls_of("search_symbols") for e in engines}
        say(f"2,3. calls each engine's own log counts: {counts} (wanted A 1, B 2 with the folder's call, C 1)")

        # 4. The studio restarts: engine B goes, comes back on another port with another key, the routes file is rewritten.
        b = engines[1]
        b.stop()
        b.start()
        write_routes(routes, engines, dropped)
        say(f"4. engine B restarted on {b.port}; the routes file rewritten")
        second = send(f"Call search_symbols once more with query={SAMPLES['B'][1]} and projectKey={keys['B']}, "
                      "then reply CALL5: followed by the filePath of its first result, or NONE, or the error you got.")
        answer2 = next((e.get("result", "") for e in second if e.get("type") == "result"), "")
        say("   client: " + " | ".join(l for l in answer2.splitlines() if l.startswith("CALL")))
        restarted = b.calls_of("search_symbols") - counts["B"]
        say(f"   the restarted engine B's log counts {restarted} new call(s)")

        checks = {
            "1 tool list loaded once": len(search) == 1 and search[0] == "mcp__jawata__search_symbols" and not per_workspace,
            "2 each workspace answered by its engine": counts["A"] == 1 and counts["C"] == 1 and counts["B"] >= 1,
            "3 a call naming nothing answered by the session's folder": counts["B"] == 2,
            "4 the session survives a studio restart": restarted == 1 and "CALL5:" in answer2 and "NONE" not in answer2.split("CALL5:")[1][:200],
            "5 the size measured before and after": before > 0 and after > 0,
        }
        for name, passed in checks.items():
            say(f"{'PASS' if passed else 'FAIL'}  {name}")
        return 0 if all(checks.values()) else 1
    except Exception as error:  # noqa: BLE001 - every failure to run is said, never a pass
        say(f"COULD NOT RUN: {error}")
        return 2
    finally:
        if client and client.poll() is None:
            client.kill()
        for engine in engines:
            engine.stop()
        if options.evidence:
            with open(options.evidence, "w") as handle:
                handle.write("\n".join(lines) + "\n")
        shutil.rmtree(root, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
