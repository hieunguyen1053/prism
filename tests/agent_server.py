"""Loopback-only integration server used by Rust worker and native UI tests."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import base64
import json
import time
from pathlib import Path
from urllib.parse import parse_qs, urlsplit
import sys
sys.path.insert(0, str(Path(__file__).parent))
from model_fixtures import responses, chat_completions, sse

FLOW = [
    ("Glob", {"pattern": "**/*.tex"}),
    ("Read", {"file_path": "main.tex", "offset": 0, "limit": 40}),
    ("Grep", {"pattern": "Title", "glob": "**/*.tex", "ignore_case": False}),
    ("request_user_input", {"questions": [
        {"header": "Title", "id": "title", "question": "Update the title of the paper?",
         "options": [
             {"label": "Yes (Recommended)", "description": "Change the title to Prism."},
             {"label": "No", "description": "Keep the existing title."}
         ]}
    ]}),
    ("Write", {"file_path": "note.txt", "content": "Hello project\n"}),
    ("Edit", {"file_path": "note.txt", "old_string": "project", "new_string": "Prism",
              "replace_all": True}),
    ("Edit", {"file_path": "main.tex", "old_string": r"\title{Title}",
              "new_string": r"\title{Prism}", "replace_all": False}),
    ("Bash", {"command": "head -n 1 note.txt"}),
]
DOCUMENTS = [
    ("Read", {"file_path": "reference.docx"}),
    ("Read", {"file_path": "main.pdf", "pages": 0}),
]
REPAIR = [
    ("Read", {"file_path": "main.tex"}),
    ("Edit", {"file_path": "main.tex", "old_string": "Starting content", "new_string": r"\badprismcommand"}),
    ("Edit", {"file_path": "main.tex", "old_string": r"\badprismcommand", "new_string": "Fixed by Prism"}),
    ("Read", {"file_path": "main.pdf", "pages": "1"}),
]
STEPS = ["Review the paper structure", "Confirm the writing preferences", "Summarize the editorial brief"]
QUESTIONS = [
    {"header": "Level of detail", "id": "style",
     "question": "How much detail should the introduction include?",
     "options": [{"label": "Concise (Recommended)", "description": "Keep the motivation and the main result."},
                 {"label": "Detailed", "description": "Include the background and an example."}]},
    {"header": "Title", "id": "title", "question": "What should the new title be?", "options": []},
    {"header": "Audience", "id": "audience", "question": "Who is the paper for?",
     "options": [{"label": "Researchers", "description": "Assume familiarity with the field."},
                 {"label": "Students", "description": "Explain the core concepts."}]},
]
INTERACTION = [
    ("update_plan", {"explanation": None, "plan": [
        {"step": step, "status": status}
        for step, status in zip(STEPS, ["completed", "in_progress", "pending"])]}),
    ("request_user_input", {"questions": QUESTIONS}),
    ("update_plan", {"explanation": None, "plan": [{"step": step, "status": "completed"} for step in STEPS]}),
]
REJECT = [
    ("Read", {"file_path": "missing.tex"}),
    ("Write", {"file_path": "draft-notes.tex", "content":
        "\\section{Notes}\n" + "A paragraph with mathematical notation $x_i$ and citations. " * 4 +
        "\n" + "".join(f"Note {n} about the experiment.\n" for n in range(1, 90))}),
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
        elif self.path.startswith("/zotero/"):
            self.zotero()
        else:
            self.send_error(404)

    def zotero(self):
        assert self.headers["zotero-api-key"] == "zotero-fixture-only"
        assert self.headers["zotero-api-version"] == "3"
        url = urlsplit(self.path)
        args = parse_qs(url.query)
        if url.path == "/zotero/users/42/groups":
            self.respond(b'[{"id":7,"data":{"name":"Research Lab"}}]')
            return
        assert args["include"] == ["data,bibtex"]
        if url.path.startswith("/zotero/groups/7/items/"):
            key, cite, title = "GROUP007", "hopper1952", "The Education of a Computer"
        else:
            assert url.path.startswith("/zotero/users/42/items/")
            key, cite, title = "USER0042", "hopper1959", "Automatic Programming"
        paper = {
            "key": key,
            "data": {"itemType": "journalArticle", "title": title, "date": cite[-4:],
                     "abstractNote": "Fixture abstract for " + cite, "extra": "private-field",
                     "creators": [{"creatorType": "author", "firstName": "Grace", "lastName": "Hopper"}]},
            "bibtex": f"@article{{{cite}, title={{{title}}}, author={{Hopper, Grace}}, year={cite[-4:]}}}",
        }
        if url.path.endswith("/top"):
            term = args.get("q", [""])[0].lower()
            if args.get("sort") == ["dateAdded"]:
                downloads = getattr(self.server, "library_downloads", 0) + 1
                self.server.library_downloads = downloads
                if downloads == 2:
                    paper["bibtex"] = paper["bibtex"].replace(title, title + " (revised)")
                if downloads == 3:
                    self.send_error(503)
                    return
            if term == "offline":
                self.send_error(503)
                return
            body = [paper] if term in (title + " Hopper " + cite[-4:]).lower() else []
        else:
            assert url.path.endswith("/" + key)
            body = paper
        self.respond(json.dumps(body).encode())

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
        if model.startswith("web-"):
            self.web_search(data, is_responses)
            return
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
        if count > 0 and model != "reject":
            assert not str(results[-1]).startswith("Error:"), str(results[-1])[:100]
            if model == "fixture" and count == 4:
                assert json.loads(results[-1]) == {"answers": {"title": {"answers": ["Yes"]}}}
            if model == "fixture" and count == 8:
                assert "Hello Prism" in str(results[-1])
        if model in ("journal", "journal-failure"):
            guide = data["instructions"] if is_responses else items[0]["content"]
            assert "single, minimal Edit" in guide and "guidelines" in guide
            assert {t.get("function", t)["name"] for t in data["tools"]} == {"Read", "Edit", "request_user_input"}
            parts = next(m["content"] for m in items if m.get("role") == "user")
            path = "pilot.tex" if '"manuscript":"pilot.tex"' in parts[-1]["text"] else "main.tex"
            assert "Pilot Journal" in str(parts) and "fig:one" in str(parts)
            assert "private appendix" not in str(parts)
            if count == 0:
                call = ("Read", {"file_path": path})
            elif count == 1:
                assert "documentclass" in results[-1]
                call = ("Edit", {"file_path": path, "old_string": r"\documentclass{article}",
                                 "new_string": r"\documentclass[11pt,twocolumn]{article}"})
            else:
                call = None
                assert "Prism automatic LaTeX check" in results[-1]
                assert ('"success":true' if model == "journal" else '"success":false') in results[-1]
            answer = "Applied 11pt and two columns. Compilation " + ("succeeded." if model == "journal" else "failed. See the log.")
            output = responses if is_responses else chat_completions
            body = output(text=answer + " Keep or revert the proposal in Review.", call=call)
            for key in [b"call_1", b"fc_1", b"resp_a", b"msg_1"]:
                body = body.replace(key, key + str(count).encode())
            self.respond(body, "text/event-stream")
            return
        if model == "reviewer":
            guide = data["instructions"] if is_responses else items[0]["content"]
            assert "advisory peer review" in guide and "unsupported" in guide
            assert all(t.get("function", t)["name"] in ("Read", "request_user_input") for t in data["tools"])
            parts = items[-1]["content"]
            manuscript = "\n".join(p.get("text", "") for p in parts[:-1])
            assert "eight volunteers" in manuscript and "all students" in manuscript
            assert "private appendix" not in manuscript
            assert '"heading":"Conclusion","line":5' in parts[-1]["text"]
            assert "Limitations" not in manuscript
            output = responses if is_responses else chat_completions
            self.respond(output(text="High priority · Conclusion, line 6. The claim about all students is unsupported. "
                "Only two volunteers reported improvement. Restrict the conclusion to self-reports and remove causal language.\n\n"
                "Missing in scope · Limitations. Discuss the single site, small sample and absence of a comparison group."),
                "text/event-stream")
            return
        if model == "verification":
            guide = data["instructions"] if is_responses else items[0]["content"]
            for verdict in ["Supported", "Partially supported", "Contradicted", "Unverifiable"]:
                assert verdict in guide
            parts = items[-1]["content"]
            claim = parts[-1]["text"]
            evidence = "\n".join(p.get("text", "") for p in parts[:-1])
            assert "12 points" in evidence and "Page 1 of 1" in evidence
            assert "trial" in claim and "alfa.pdf" in evidence
            if "fell by" in claim:
                verdict = "Contradicted. The observed direction was an increase."
            elif "every campus" in claim:
                verdict = "Partially supported. The study included only one campus."
            elif "decade" in claim:
                verdict = "Unverifiable. A one week assessment cannot establish a decade of follow up."
            else:
                verdict = "Supported. The reported increase was 12 points."
            output = responses if is_responses else chat_completions
            self.respond(output(text=verdict + " [trial, alfa.pdf, p. 1]"), "text/event-stream")
            return
        if model == "literature":
            raw = json.dumps(items)
            assert "Private title" not in raw and "unselected.txt" not in raw
            assert "Do not replay earlier material" not in raw
            parts = items[-1]["content"]
            rendered = "\n".join(p.get("text","") for p in parts)
            assert "Does feedback improve recall?" in rendered, rendered[-500:]
            assert "12 points" in rendered and "Recall did not change" in rendered, rendered[:1500]
            assert "Page 1 of 1" in rendered and "Page 2 of 2" in rendered
            assert '"key":"trial"' in rendered and '"key":"beta"' in rendered
            assert "damaged.pdf" in rendered and "unreadable" in rendered
            assert sum(p["type"] in ("input_image", "image_url") for p in parts) == 3
            assert all(t.get("function", t)["name"] in ("Read", "request_user_input") for t in data["tools"])
            guide = data["instructions"] if is_responses else items[0]["content"]
            assert "disagreements" in guide and "limitations" in guide
            output = responses if is_responses else chat_completions
            self.respond(output(text="The randomized trial reported a gain of 12 points after a week [trial, p. 1]. "
                "The cohort found no change after six months [beta, p. 2]. The follow-up periods differ. "
                "A single campus and self selection limit generalization. Unreadable source — damaged.pdf."),
                "text/event-stream")
            return
        if model in ("academic", "academic-clean"):
            parts = next(m["content"] for m in items if m.get("role") == "user")
            instruction = parts[-1]["text"]
            assert "academic grammar" in instruction and "meaning" in instruction
            assert all(tool.get("function", tool)["name"] not in ("Bash", "Write") for tool in data["tools"])
            original = r"The RNA results is preliminary for 12 samples \cite{doe}. They may offers insight into $x^2$."
            if model == "academic-clean":
                assert "The passage is clear." in parts[0]["text"]
                self.respond(responses(text="The passage is clear. No change needed."), "text/event-stream")
                return
            assert original in parts[0]["text"]
            revised = original.replace(" is ", " are ").replace("offers", "offer")
            if count == 0:
                call = ("Read", {"file_path":"academic.tex"})
            elif count == 1:
                assert original in results[-1]
                call = ("Edit", {"file_path":"academic.tex", "old_string":original, "new_string":revised})
            else:
                assert "Updated academic.tex" in results[-1]
                call = None
            body = responses(text="Style · Fix subject agreement and the verb after may. Meaning · No claim changed.", call=call)
            for key in [b"call_1", b"fc_1", b"resp_a", b"msg_1"]:
                body = body.replace(key, key + str(count).encode())
            self.respond(body, "text/event-stream")
            return
        if model in ("table-image", "equation-image"):
            assert count == 0
            parts = items[-1]["content"]
            image, = [p for p in parts if p["type"] in ("input_image", "image_url")]
            url = image["image_url"]
            if not is_responses:
                url = url["url"]
            assert base64.b64decode(url.split(",")[1]).startswith(b"\x89PNG")
            prompt = parts[-1]["text"]
            if model == "table-image":
                assert "LaTeX table" in prompt
                code = r"\begin{tabular}{ll} Group & N \\ A & 42 \end{tabular}"
            else:
                assert "alignment" in prompt and "uncertain symbols" in prompt
                code = r"\begin{aligned} f &= a + b \\ g &= c - d \end{aligned}" + "\n% uncertain d"
            for tool in data.get("tools", []):
                assert tool.get("function", tool)["name"] == "request_user_input"
            output = responses if is_responses else chat_completions
            self.respond(output(text=code), "text/event-stream")
            return
        if model == "plan":
            assert is_responses and data["tools"][0]["type"] == "namespace"
            assert data["tools"][0]["name"] == "prism"
            assert data["tools"][1] == {"type": "web_search", "external_web_access": True}
            search = dict(type="web_search_call", id="ws_plan", status="completed",
                          action=dict(type="search", query="public query"))
            if not count:
                read = dict(type="function_call", namespace="prism", name="Read",
                            call_id="plan_read", arguments=json.dumps({"file_path": "main.tex"}))
                self.respond(sse([dict(type="response.completed", response=dict(
                    status="completed", output=[search, read]))]), "text/event-stream")
                return
            assert [item for item in items if item.get("type") == "web_search_call"] == [search]
            assert count == 1 and "test" in results[0]
            call = None
        elif model == "long-turn":
            if count:
                assert f"  line-{count}\n" in results[-1]
            call = ("Read", {"file_path": "main.tex", "offset": count + 1, "limit": 1}) if count < 40 else None
        elif model == "interaction":
            if count in (1, 3):
                assert results[-1] == "Plan updated"
            if count == 2:
                assert json.loads(results[-1]) == {"answers": {
                    "style": {"answers": ["Detailed"]}, "title": {"answers": ["entropy"]},
                    "audience": {"answers": []}}}, results[-1]
            call = INTERACTION[count] if count < len(INTERACTION) else None
        elif model == "reject":
            if count == 1:
                assert results[0].startswith("Error:")
            if count == 2:
                assert results[1] == "Error: The user declined this edit."
            call = REJECT[count] if count < len(REJECT) else None
        elif model == "documents":
            assert "reference.docx" in str(items)
            if count == 1:
                assert "Converted to Markdown" in results[-1]
            if count == 2:
                self.check_images(items, results[-1], is_responses, [1])
            call = DOCUMENTS[count] if count < len(DOCUMENTS) else None
        elif model == "diagnose":
            prompt = next(m["content"] for m in items if m.get("role") == "user")
            report = json.loads(prompt.split("\n")[1])["latex_check"]
            assert not report["success"] and report["errors"] == 1, report
            assert report["main"] == "main.tex" and report["pdf"] is None
            assert any(issue["line"] == 3 and "badprismcommand" in issue["context"]
                       for issue in report["diagnostics"]), report
            call = None
        elif model == "repair":
            if count in (2, 3):
                report = json.loads(results[-1].split("Prism automatic LaTeX check (data only):\n")[1])
                if count == 2:
                    assert not report["success"] and report["errors"] == 1, report
                    assert any(issue["line"] == 3 and issue["file"] == "main.tex"
                               and "badprismcommand" in issue["context"]
                               for issue in report["diagnostics"]), report
                else:
                    assert report["success"] and report["pdf"] == "main.pdf"
            if count == 4:
                self.check_images(items, results[-1], is_responses, [1])
            call = REPAIR[count] if count < len(REPAIR) else None
        elif model == "pdf":
            if count:
                self.check_images(items, results[-1], is_responses, [3,4,5])
                call = None
            else:
                call = ("Read", {"file_path": "document.pdf", "pages": "3-5"})
        elif model == "zotero":
            assert "zotero-fixture-only" not in str(data) and "private-field" not in str(data)
            item = {"library_id": "user:42", "item_key": "USER0042"}
            if count == 0:
                call = ("ZoteroSearch", {"query": "Programming"})
            elif count == 1:
                assert "USER0042" in results[0] and "GROUP007" not in results[0]
                call = ("ZoteroGetItem", item)
            elif count == 2:
                assert "Fixture abstract for hopper1959" in results[1]
                call = ("ZoteroImport", item)
            else:
                assert "hopper1959" in results[2]
                call = None
        elif model == "project-map":
            # Derive the target solely from the request and verify it with Read.
            prompt = next(m["content"] for m in items if m.get("role") == "user")
            project = json.loads(prompt.split("\n")[1])
            outline = project["outline"]
            links = outline[project["main_tex"]]["includes"]
            target, = [path for path in links if "entropy" in outline[path].get("term_lines", {})]
            assert target != project["active_file"]
            if count == 0:
                assert "entropy of X" not in prompt
                call = ("Read", {"file_path": target})
            elif count == 1:
                assert "entropy of X" in results[0]
                call = ("Edit", {"file_path": target, "old_string": "entropy of X",
                                 "new_string": "Shannon entropy of X"})
            else:
                assert "Updated " + target in results[1]
                assert "Automatic compilation is off" in results[1]
                call = None
        elif data["model"] == "resume":
            assert any(m.get("content") == FINAL for m in items)
            call = None
        elif data["model"] == "fixture":
            call = FLOW[count] if count < len(FLOW) else None
        else:
            call = None
        output = responses if is_responses else chat_completions
        text = {"interaction": "I’ll use a detailed introduction and the title **entropy**.",
                "diagnose": "There is an undefined command on line 3 of **main.tex**.",
                "repair": "Fixed the undefined command on line 3 of **main.tex**. The PDF now builds successfully.",
                "reject": "I left the project unchanged."}.get(model, FINAL)
        body = output(text=text, call=call, **({"namespace": True} if model == "plan" else {}))
        for key in [b"call_1", b"fc_1", b"resp_a", b"msg_1"]:
            body = body.replace(key, key + str(count).encode())
        self.respond(body, "text/event-stream")

    def web_search(self, data, is_responses):
        query = "Prism open literature"
        source = "https://example.org/study"
        model = data["model"]
        if model == "web-off":
            assert all(t["type"] != "web_search" and t.get("function", {}).get("name") != "web_search"
                       for t in data["tools"])
            assert "web_search_options" not in data
            assert "web_search" not in str(data)
            self.respond((responses if is_responses else chat_completions)(text="Local only."), "text/event-stream")
            return
        if "web_search_options" in data:
            # A search request carries no project context, credentials from
            # other accounts, other tools, or prior messages.
            assert not is_responses and data["web_search_options"] == {}
            assert data["messages"] == [{"role": "user", "content": query}]
            assert "tools" not in data and data["stream"] is False
            if model == "web-unsupported":
                self.send_response(400)
                self.end_headers()
                self.wfile.write(b'{"error":{"message":"local-test-secret web_search_options"}}')
                return
            message = dict(role="assistant", content="A cited result.")
            if model != "web-ignored":
                message["annotations"] = [dict(type="url_citation", url_citation=dict(
                    title="Sample", url=source, start_index=0, end_index=15))]
            self.respond(json.dumps({"choices": [{"message": message, "finish_reason": "stop"}]}).encode())
            return
        assert data["stream"] is True
        if not is_responses:
            tool, = [t for t in data["tools"] if t["function"]["name"] == "web_search"]
            assert tool["type"] == "function" and tool["function"]["strict"]
            assert tool["function"]["parameters"]["required"] == ["query"]
            replies = [m for m in data["messages"] if m["role"] == "tool"]
            if not replies:
                body = chat_completions(call=("web_search", {"query": query}))
            else:
                result, = replies
                assert result["tool_call_id"] == "call_1"
                if model in ("web-unsupported", "web-ignored"):
                    assert result["content"].startswith("Error: web_search")
                    assert "local-test-secret" not in str(data)
                    body = chat_completions(text="Search unavailable.")
                else:
                    assert source in result["content"] and "A cited result." in result["content"]
                    body = chat_completions(text=f"Found it. [Sample]({source})")
            self.respond(body, "text/event-stream")
            return
        assert data["store"] is False
        assert [t for t in data["tools"] if t["type"] == "web_search"] == [{"type": "web_search"}]
        assert not any(t.get("name") == "web_search" for t in data["tools"])
        if model == "web-unsupported":
            self.send_response(422)
            self.end_headers()
            index = len(data["tools"]) - 1
            self.wfile.write(json.dumps({"error": {"param": f"tools[{index}].type",
                                                   "message": "unsupported local-test-secret"}}).encode())
            return
        web = dict(type="web_search_call", id="ws_1", status="completed",
                   action=dict(type="search", queries=[query, "second query"]), encrypted_content="opaque")
        results = [i for i in data["input"] if i.get("type") == "function_call_output"]
        if not results:
            read = dict(type="function_call", status="completed", name="Read", call_id="read_1",
                        arguments=json.dumps({"file_path": "main.tex", "offset": 0, "limit": 1}))
            start = dict(type="web_search_call", id="ws_1", status="in_progress")
            events = [
                dict(type="response.output_item.added", output_index=0, item=start),
                dict(type="response.web_search_call.searching", output_index=0, item_id="ws_1"),
                dict(type="response.web_search_call.completed", output_index=0, item_id="ws_1"),
                dict(type="response.output_item.done", output_index=0, item=web),
                dict(type="response.completed", response=dict(status="completed", output=[web, read])),
            ]
        else:
            assert [i for i in data["input"] if i.get("type") == "web_search_call"] == [web]
            reply, = results
            assert reply["call_id"] == "read_1"
            assert "1  " in reply["output"] and (model == "web-ui" or "Private manuscript" in reply["output"])
            text = "Kết quả. Tiếp tục."
            part = dict(type="output_text", text=text, annotations=[
                dict(type="url_citation", url=source, title="Sample", start_index=0, end_index=8)])
            message = dict(type="message", role="assistant", content=[part])
            events = [
                dict(type="response.output_text.delta", delta=text),
                dict(type="response.completed", response=dict(status="completed", output=[message])),
            ]
        self.respond(sse(events), "text/event-stream")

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
