---
title: "Choose a provider"
description: "Connect an eligible ChatGPT account or configure an OpenAI-compatible endpoint."
order: 2
status: published
---

**Unreleased** · In **Settings → Integrations**, the **Active** label identifies the current chat provider. Opening a service page or fetching its model list leaves the selection unchanged.

## ChatGPT

Open **Settings → Integrations → ChatGPT**. Choose **Continue with ChatGPT**, complete sign-in in your browser and return to Prism. If prompted, choose **Enable plan usage**. Check the active account and model before sending a message.

## OpenAI-compatible API

1. Under **OpenAI compatible**, select the protocol your endpoint supports, either **Responses** or **Chat Completions**.
2. Enter your provider’s **Base URL** and API key. Check the hostname before providing a key. Use the API base supplied by your provider.
3. Choose **Fetch models**. Select an available model and choose **Save and use API**.
4. Start with a short text request. Check model support before adding images or requesting tool calls.

The API provider bills API usage separately. Use **Forget key** to remove the saved key or **Sign out** for the connected ChatGPT account. If you change the base URL, fetch the model list again.
