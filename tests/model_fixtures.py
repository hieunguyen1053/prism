"""Small deterministic SSE fixtures. No network or OpenAI credentials needed."""
import json


def sse(events):
    return "".join(("event: " + e["type"] + "\n" if "type" in e else "")
                   + "data: " + json.dumps(e) + "\n\n" for e in events).encode()


def responses(text="Đã xong.", call=None, namespace=False, failed=None, complete=True):
    events = []

    def event(kind, **data):
        events.append(dict(type=kind, sequence_number=len(events), **data))

    created = dict(id="resp_a", object="response", created_at=1712345678,
                   model="test", status="in_progress", output=[], parallel_tool_calls=False,
                   tool_choice="auto", tools=[])
    event("response.created", response=created)
    event("response.in_progress", response=created)
    if failed:
        failure = dict(created, status="failed", error={"code": failed, "message": "Unavailable"})
        event("response.failed", response=failure)
        return sse(events)
    if call:
        name, args = call
        args = json.dumps(args)
        item = dict(type="function_call", id="fc_1", call_id="call_1",
                    name=name, arguments="", status="in_progress")
        if namespace:
            item["namespace"] = "prism"
        event("response.output_item.added", output_index=0, item=item)
        event("response.function_call_arguments.delta", item_id=item["id"], output_index=0,
              delta=args)
        event("response.function_call_arguments.done", item_id=item["id"], output_index=0,
              name=name, arguments=args)
        item = dict(item, status="completed", arguments=args)
    else:
        item = dict(type="message", role="assistant", id="msg_1",
                    status="in_progress", content=[])
        part = dict(type="output_text", text="", annotations=[], logprobs=[])
        info = dict(output_index=0, item_id="msg_1", content_index=0)
        event("response.output_item.added", output_index=0, item=item)
        event("response.content_part.added", part=part, **info)
        for delta in (text[:3], text[3:]):
            event("response.output_text.delta", delta=delta, logprobs=[], **info)
        event("response.output_text.done", text=text, logprobs=[], **info)
        part = dict(part, text=text)
        event("response.content_part.done", part=part, **info)
        item = dict(item, status="completed", content=[part])
    event("response.output_item.done", output_index=0, item=item)
    usage = dict(input_tokens=20, output_tokens=8, total_tokens=28,
                 input_tokens_details={"cached_tokens": 0},
                 output_tokens_details={"reasoning_tokens": 0})
    if complete:
        event("response.completed",
              response=dict(created, status="completed", output=[item], usage=usage))
    return sse(events)


def chat_completions(text="Đã xong.", call=None):
    prefix = dict(id="chatcmpl_test", created=1712345678,
                  object="chat.completion.chunk", model="test")
    events = []

    def chunk(delta, finish_reason=None):
        events.append(dict(prefix, choices=[dict(index=0, delta=delta, finish_reason=finish_reason)]))

    chunk({"role": "assistant", "content": ""})
    if call:
        name, args = call
        chunk({"tool_calls": [{"index": 0, "id": "call_1", "type": "function",
                              "function": {"name": name, "arguments": json.dumps(args)}}]})
        chunk({}, "tool_calls")
    else:
        chunk({"content": text[:3]})
        chunk({"content": text[3:]})
        chunk({}, "stop")
    events.append(dict(prefix, choices=[], usage=dict(prompt_tokens=20, completion_tokens=8,
                                                        total_tokens=28)))
    return sse(events) + b"data: [DONE]\n\n"
