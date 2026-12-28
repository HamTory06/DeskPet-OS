// One Chat Completions request per AG-UI run. Nothing from the incoming
// HTTP headers, model name, SDK telemetry, or env can choose a destination.
import { request as http } from "node:http";
import { request as https } from "node:https";
import { check } from "./config.mjs";
import { localModel } from "./appliance.mjs";

export function fixedModel(cfg, signal, allowed) {
  const endpoint = cfg.base + "/chat/completions";
  let called = false;
  const execute = async (resource, init) => {
    check(!called);
    called = true;
    const req = new Request(resource, init);
    check(req.method === "POST" && req.url === endpoint);
    const body = JSON.parse(await req.text());
    check(body.model === cfg.model && Array.isArray(body.messages) && body.stream === true);
    const payload = { model: cfg.model, stream: true, messages: body.messages };
    if (body.tools?.length) {
      check(body.tools.length <= allowed.size && body.tools.every(t =>
        t.type === "function" && allowed.has(t.function.name)));
      payload.tools = body.tools;
    }
    payload[cfg.remote ? "max_completion_tokens" : "max_tokens"] = 2048;
    const data = Buffer.from(JSON.stringify(payload));
    check(data.length <= 768 * 1024);
    // Use the system TLS verifier and a direct one-shot socket. Do not follow
    // redirects, read a proxy, or forward any SDK credential or session header.
    const headers = { "content-type": "application/json", accept: "text/event-stream", "content-length": data.length };
    if (cfg.key) headers.authorization = "Bearer " + cfg.key;
    const cancel = AbortSignal.any([signal, req.signal]);
    const incoming = cfg.appliance ? await localModel(data, cancel) : await new Promise((resolve, reject) => {
      const call = (cfg.remote ? https : http)(endpoint, {
        method: "POST", headers, signal: cancel, agent: false,
      }, resolve);
      call.once("error", reject);
      call.end(data);
    });
    if (incoming.statusCode !== 200 || !/^text\/event-stream(?:\s*;|$)/i.test(incoming.headers["content-type"] ?? "")) {
      incoming.destroy();
      throw new Error("Model unavailable");
    }
    const chunks = [];
    let bytes = 0;
    for await (const part of incoming) {
      check((bytes += part.length) <= 2 * 1024 * 1024);
      chunks.push(part);
    }
    const bodyText = new TextDecoder("utf8", { fatal: true }).decode(Buffer.concat(chunks));
    // A dropped stream can contain a completely formed but unconfirmed
    // action. No proposal is released until the provider ended the step.
    let finish = false, done = false;
    const records = [];
    for (const line of bodyText.split(/\r?\n/)) {
      if (!line.startsWith("data:")) continue;
      const raw = line.slice(5).trim();
      check(!done);
      if (raw === "[DONE]") {
        done = true;
        continue;
      }
      const row = JSON.parse(raw);
      check(!row.error && Array.isArray(row.choices) && row.choices.length <= 1);
      const choice = row.choices[0];
      // Discard accounting and provider metadata before LangGraph sees a step.
      if (choice) records.push("data: " + JSON.stringify({
        id: "deskpet-completion", object: "chat.completion.chunk", model: cfg.model,
        choices: [choice],
      }) + "\n\n");
      if (choice) {
        check(!finish && (choice.index == null || choice.index === 0));
        if (choice.finish_reason != null) {
          check(["stop", "tool_calls"].includes(choice.finish_reason));
          finish = true;
        }
      }
    }
    check(finish && done);
    return new Response(records.join("") + "data: [DONE]\n\n", { status: 200, headers: { "content-type": "text/event-stream" } });
  };
  return execute;
}
