---
title: "Set up the assistant"
description: "Connect an optional provider and try a small read-only question about your project."
order: 1
status: published
---

## First conversation

1. Open **Settings → Integrations** and choose a [provider](/docs/assistant/providers). Select a model in the chat composer.
2. Start with **Read only**. Read the [privacy guide](/docs/reference/privacy) before sharing a manuscript.
3. In the [sample project](/docs/getting-started/first-project), type `@` to attach `main.tex`. Ask “Which equation does the last sentence refer to? Quote the label.”
4. Check the answer against `eq:snell`. For editing tasks, switch to **Ask for approval** and [review the diff](/docs/assistant/reviewing-edits).

Start a message with `/` to choose a [research or custom skill](/docs/assistant/research-tools#choose-a-command-or-skill). Check the draft and attached sources before sending.

## Follow progress

Expand an activity summary to inspect individual calls, open project files or copy output. Failed and declined actions appear separately.

For longer tasks, `update_plan` updates one checklist per turn. Select **Step** to see completed, current and pending work.

**Unreleased · Prism 1.0.2** — A reply can continue beyond 32 rounds of tool calls. Select **Stop** to interrupt it. Each round may use more of your provider’s allowance. Approval prompts, context limits and safeguards against repeated compilation failures still apply.

With `request_user_input`, the assistant can ask up to three questions together. Choose an option or type an answer, then use **Next**, **Submit** or **Skip**. A suggested answer takes effect only after you submit it. Collapse chat and select **Answer questions** to return to a draft.
