---
title: "Choose a provider"
description: "Connect an eligible ChatGPT account or configure an OpenAI-compatible endpoint."
order: 2
status: published
---

In **Settings → Integrations**, the **Active** label identifies the current chat provider. Opening a service page or fetching its model list leaves the selection unchanged.

## ChatGPT

Open **Settings → Integrations → ChatGPT**. Choose **Continue with ChatGPT**, complete sign-in in your browser and return to Prism. If prompted, choose **Enable plan usage**. Check the active account and model before sending a message.

## OpenAI-compatible API

1. Under **OpenAI compatible**, select the protocol your endpoint supports, either **Responses** or **Chat Completions**.
2. Enter your provider’s **Base URL** and API key. Check the hostname before providing a key. Use the API base supplied by your provider.
3. Choose **Fetch models**. Select an available model and choose **Save and use API**.
4. Start with a short text request. Check model support before adding images or requesting tool calls.

The API provider bills API usage separately. Use **Forget key** to remove the saved key or **Sign out** for the connected ChatGPT account. If you change the base URL, fetch the model list again.

## Search the web

**Unreleased · Prism 1.0.2**

**Settings → Integrations → Web search** is on by default. In a regular chat, ask “Search the web for the latest LaTeX release and link to the official announcement.” Expand the search activity to see the query and check the linked sources in the answer.

- **ChatGPT** uses OpenAI’s native `web_search` tool. Availability depends on your account, workspace and selected model.
- **OpenAI compatible → Responses** offers the provider the same hosted tool. A provider that rejects it can reject the whole request, even before a search runs.
- **OpenAI compatible → Chat Completions** sends a separate request with `web_search_options` to the same endpoint and model when the assistant calls `web_search`. This request contains the search query and can incur additional charges. Prism reports a tool error if the provider rejects the option or returns no usable source citations.

If search fails, choose a supported model or turn off **Web search** and send the request again. Prism does not switch to another search service. For private manuscripts, review [what your provider receives](/docs/reference/privacy#assistant-requests) first.
