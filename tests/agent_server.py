"""Loopback-only integration server used by Rust worker and native UI tests."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import base64
import json
import time
from pathlib import Path
import sys
sys.path.insert(0, str(Path(__file__).parent))
from model_fixtures import responses, chat_completions

FLOW = [
    ("Glob", {"pattern": "**/*.tex"}),
    ("Read", {"file_path": "main.tex", "offset": 1, "limit": 40}),
    ("Grep", {"pattern": "Title", "glob": "**/*.tex", "ignore_case": False}),
    ("AskUserQuestion", {"question": "Update the title?", "options": ["Yes", "No"]}),
    ("Write", {"file_path": "note.txt", "content": "Hello project\n"}),
    ("Edit", {"file_path": "note.txt", "old_string": "project", "new_string": "Prism",
              "replace_all": True}),
    ("Edit", {"file_path": "main.tex", "old_string": r"\title{Title}",
              "new_string": r"\title{Prism}", "replace_all": False}),
    ("Bash", {"command": "head -n 1 note.txt"}),
]
PUBLISH = [
    ("Read", {"file_path": "reference.docx"}),
    ("Compile", {}),
    ("ReadCompileErrors", {}),
    ("ExportPDF", {"file_path": "exports/proof.pdf"}),
    ("Read", {"file_path": "exports/proof.pdf", "pages": "1"}),
]
REPAIR = [
    ("Read", {"file_path": "main.tex"}),
    ("Edit", {"file_path": "main.tex", "old_string": "Starting content", "new_string": r"\badprismcommand"}),
    ("ReadCompileErrors", {}),
    ("Edit", {"file_path": "main.tex", "old_string": r"\badprismcommand", "new_string": "Fixed by Prism"}),
    ("ExportPDF", {"file_path": "exports/proof.pdf"}),
    ("Read", {"file_path": "exports/proof.pdf", "pages": "1"}),
]
FINAL = "Updated **main.tex** and note.txt. Tiếng Việt ✓"


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def respond(self, raw, content_type="application/json"):
        self.send_response(200)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(raw)))
        self.end_headers()
        self.wfile.write(raw)

    def do_GET(self):
        if self.path == "/v1/models":
            self.respond(b'{"data":[{"id":"fixture"},{"id":"cancel"}]}')
        else:
            self.send_error(404)

    def do_POST(self):
        data = json.loads(self.rfile.read(int(self.headers["content-length"])))
        model = data["model"]
        if model in ("plan", "authenticated"):
            assert self.headers["authorization"] == "Bearer local-test-secret"
        else:
            assert "authorization" not in self.headers
        if model.startswith("status-"):
            self.send_response(int(model[7:]))
            self.send_header("Location", "/v1/must-not-follow")
            self.end_headers()
            self.wfile.write(b'{"error":{"message":"local-test-secret"}}')
            return
        is_responses = self.path == "/v1/responses"
        assert is_responses or self.path == "/v1/chat/completions"
        assert data.get("stream") is True
        if is_responses:
            assert data.get("store") is False and "previous_response_id" not in data
        if model == "incomplete":
            self.respond(responses(complete=False), "text/event-stream")
            return
        if model == "cancel":
            time.sleep(30)
            return
        items = data["input"] if is_responses else data["messages"]
        results = [m.get("output", m.get("content")) for m in items
                   if m.get("type") == "function_call_output" or m.get("role") == "tool"]
        count = len(results)
        if count > 0:
            assert not str(results[-1]).startswith("Error:"), str(results[-1])[:100]
            if model == "fixture" and count == 4:
                assert results[-1] == "Yes"
            if model == "fixture" and count == 8:
                assert "Hello Prism" in str(results[-1])
        if model == "plan":
            assert is_responses and data["tools"][0]["type"] == "namespace"
            assert data["tools"][0]["name"] == "prism"
            call = ("Read", {"file_path": "main.tex"}) if count == 0 else None
        elif model == "publish":
            assert "reference.docx" in str(items)
            if count == 1:
                assert "Converted to Markdown" in results[-1]
            if count in (2, 3):
                assert json.loads(results[-1])["success"] is True
            if count == 4:
                assert json.loads(results[-1])["file_path"] == "exports/proof.pdf"
            if count == 5:
                self.check_images(items, results[-1], is_responses, [1])
            call = PUBLISH[count] if count < len(PUBLISH) else None
        elif model == "repair":
            if count == 2:
                assert '"success":false' in results[-1], results[-1][:200]
            if count == 3:
                assert json.loads(results[-1])["errors"] > 0
            if count == 4:
                assert '"success":true' in results[-1]
            if count == 5:
                assert json.loads(results[-1])["file_path"] == "exports/proof.pdf"
            if count == 6:
                self.check_images(items, results[-1], is_responses, [1])
            call = REPAIR[count] if count < len(REPAIR) else None
        elif model == "pdf":
            if count:
                self.check_images(items, results[-1], is_responses, [3,4,5])
                call = None
            else:
                call = ("Read", {"file_path": "document.pdf", "pages": "3-5"})
        elif data["model"] == "resume":
            assert any(m.get("content") == FINAL for m in items)
            call = None
        elif data["model"] == "fixture":
            call = FLOW[count] if count < len(FLOW) else None
        else:
            call = None
        output = responses if is_responses else chat_completions
        body = output(text=FINAL, call=call, **({"namespace": True} if model == "plan" else {}))
        for key in [b"call_1", b"fc_1", b"resp_a", b"msg_1"]:
            body = body.replace(key, key + str(count).encode())
        self.respond(body, "text/event-stream")


    @staticmethod
    def check_images(items, result, responses_mode, pages):
        if responses_mode:
            parts = result
            assert items[-1]["type"] == "function_call_output"
        else:
            assert isinstance(result, str) and items[-2]["role"] == "tool"
            assert items[-1]["role"] == "user"
            parts = items[-1]["content"]
        found = []
        for i, part in enumerate(parts):
            if part["type"] == ("input_image" if responses_mode else "image_url"):
                label = parts[i-1]["text"]
                assert label.startswith("Page ")
                found.append(int(label.split()[1]))
                ref = part["image_url"]
                url = ref if responses_mode else ref["url"]
                assert url.startswith("data:image/")
                assert len(base64.b64decode(url.split(",")[1], validate=True)) > 128
        assert found == pages, found


if __name__ == "__main__":
    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as service:
        print(f"http://127.0.0.1:{service.server_port}/v1", flush=True)
        service.serve_forever()
