#!/usr/bin/env python3
"""End-to-end verification for zigwrite-rs using a local mock Anthropic API server."""
import argparse
import http.server
import json
import os
import pathlib
import platform
import shutil
import subprocess
import sys
import tempfile
import threading


class MockAnthropicState:
    def __init__(self) -> None:
        self.requests: list[dict] = []
        self.fail_next_429 = False


def start_mock_server(state: MockAnthropicState):
    class Handler(http.server.BaseHTTPRequestHandler):
        def log_message(self, format, *args):
            return

        def do_POST(self):
            length = int(self.headers.get("content-length", "0"))
            raw = self.rfile.read(length).decode("utf-8")
            payload = json.loads(raw)
            rec = {
                "path": self.path,
                "api_key": self.headers.get("x-api-key"),
                "version": self.headers.get("anthropic-version"),
                "model": payload.get("model"),
                "system": payload.get("system"),
                "user": payload["messages"][0]["content"],
            }
            state.requests.append(rec)

            if state.fail_next_429:
                state.fail_next_429 = False
                self.send_response(429)
                self.send_header("content-type", "application/json")
                self.end_headers()
                self.wfile.write(b'{"error":{"type":"rate_limit_error"}}')
                return

            reply = f"REWRITTEN[{payload.get('model')}]: {rec['user'].upper()}"
            body = json.dumps({
                "id": "msg_mock_1",
                "type": "message",
                "role": "assistant",
                "content": [{"type": "text", "text": reply}],
            }).encode("utf-8")
            self.send_response(200)
            self.send_header("content-type", "application/json")
            self.send_header("content-length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    port = server.server_address[1]
    t = threading.Thread(target=server.serve_forever, daemon=True)
    t.start()
    return server, port


def run_cmd(cmd: list[str], env: dict[str, str], stdin_text: str | None = None) -> subprocess.CompletedProcess:
    proc = subprocess.run(cmd, input=stdin_text, capture_output=True, text=True, env=env)
    if proc.returncode != 0:
        raise RuntimeError(
            f"Command failed ({proc.returncode}): {' '.join(cmd)}\n"
            f"STDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr}"
        )
    return proc


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--bin", required=True)
    parser.add_argument("--evidence-dir", default="verify-evidence")
    args = parser.parse_args()

    bin_path = pathlib.Path(args.bin)
    if not bin_path.exists():
        raise SystemExit(f"Missing binary: {bin_path}")

    evidence = pathlib.Path(args.evidence_dir)
    evidence.mkdir(parents=True, exist_ok=True)
    tmp_cfg = tempfile.mkdtemp(prefix="zigwrite-verify-")
    mock_state = MockAnthropicState()
    server, port = start_mock_server(mock_state)

    try:
        env = os.environ.copy()
        env["ZIGWRITE_CONFIG_DIR"] = tmp_cfg
        env["ANTHROPIC_BASE_URL"] = f"http://127.0.0.1:{port}"
        env["ANTHROPIC_API_KEY"] = "sk-ant-mock-test-key"

        outputs: dict[str, str] = {}
        for flag in ["--version", "--help", "--doctor", "--self-test"]:
            res = run_cmd([str(bin_path), flag], env=env)
            outputs[flag] = res.stdout.strip()
        assert "self-test ok" in outputs["--self-test"]

        # Verify default prompt files were initialized on disk
        prompts_dir = pathlib.Path(tmp_cfg) / "prompts"
        for name in ["improve.txt", "bulletify.txt", "humanize.txt"]:
            assert (prompts_dir / name).exists(), f"Missing default prompt {name}"

        # Custom prompt override test
        (prompts_dir / "improve.txt").write_text("CUSTOM_IMPROVE_SYSTEM_PROMPT", encoding="utf-8")

        # 1. Improve with custom prompt + default sonnet model
        r1 = run_cmd([str(bin_path), "--rewrite", "improve"], env=env, stdin_text="fix this text")
        assert "REWRITTEN[claude-sonnet-4-5-20250929]: FIX THIS TEXT" in r1.stdout
        assert mock_state.requests[-1]["system"] == "CUSTOM_IMPROVE_SYSTEM_PROMPT"
        assert mock_state.requests[-1]["api_key"] == "sk-ant-mock-test-key"
        assert mock_state.requests[-1]["version"] == "2023-06-01"

        # 2. Bulletify with haiku model
        r2 = run_cmd(
            [str(bin_path), "--rewrite", "bulletify", "--model", "haiku"],
            env=env,
            stdin_text="rough notes",
        )
        assert "REWRITTEN[claude-haiku-4-5-20251001]: ROUGH NOTES" in r2.stdout

        # 3. Humanize with opus model + simulated 429 retry recovery
        mock_state.fail_next_429 = True
        r3 = run_cmd(
            [str(bin_path), "--rewrite", "humanize", "--model", "opus"],
            env=env,
            stdin_text="delve into tapestry",
        )
        assert "REWRITTEN[claude-opus-4-6]: DELVE INTO TAPESTRY" in r3.stdout
        assert len(mock_state.requests) == 4  # 1 improve + 1 bulletify + 2 humanize (429 + retry)

        report = {
            "platform": platform.system(),
            "binary": str(bin_path),
            "binary_bytes": bin_path.stat().st_size,
            "outputs": outputs,
            "rewrite_improve": r1.stdout.strip(),
            "rewrite_bulletify": r2.stdout.strip(),
            "rewrite_humanize_after_429": r3.stdout.strip(),
            "mock_requests_captured": len(mock_state.requests),
        }
        report_path = evidence / "verify-report.json"
        report_path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        print(f"PASS verify-zigwrite ({platform.system()}): wrote {report_path}")
        return 0
    finally:
        server.shutdown()
        server.server_close()
        shutil.rmtree(tmp_cfg, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
