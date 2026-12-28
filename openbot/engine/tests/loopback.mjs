// Starts only this test's own loopback model and disposable Momo worker.
import assert from "node:assert/strict";
import { randomBytes, randomUUID } from "node:crypto";
import { once } from "node:events";
import { createServer } from "node:http";
import { spawn } from "node:child_process";
import { resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";

const port = process.argv[3] || "14215";
const worker = resolve(process.argv[2] || ".", "server.mjs");
const model = "momo-test:0.6b", token = randomBytes(32).toString("base64url");
const providerKey = randomBytes(32).toString("base64url");
const granted = ["desk_list", "desk_add", "desk_edit", "desk_action", "briefing", "timer",
  "os_status", "os_control", "web_search", "clock", "search_tools"];
const tools = granted.map(name => ({ name, description: "Local " + name, parameters:
  { type: "object", properties: { section: { type: "string" } }, additionalProperties: false } }));
const user = content => ({ id: "m-0", role: "user", content });
const prompt = (content, language = "ko") => ({
  threadId: randomUUID(), runId: randomUUID(), state: {}, context: [], tools,
  messages: [{ id: "standing-role:momo", role: "system", content: "Use verified local receipts." }, user(content)],
  forwardedProps: { language, openbotModel: { model: "auto" } },
});
let requests = 0, mode = "text", lastBody, badRequest = false, abortSeen = false;
const fixture = createServer(async (req, res) => {
  requests++;
  try {
    assert.equal(req.method, "POST");
    assert.equal(req.url, "/v1/chat/completions");
    assert.ok(req.headers.authorization === "Bearer " + providerKey);
    assert.ok(!JSON.stringify(req.headers).includes(token));
    let raw = "";
    for await (const part of req) raw += part;
    assert.ok(!raw.includes(token) && !raw.includes(providerKey));
    const body = JSON.parse(raw);
    lastBody = body;
    assert.equal(body.model, model);
    assert.equal(body.stream, true);
    assert.equal(body.max_tokens, 2048);
    assert.equal(body.messages[0].role, "system");
    assert.match(body.messages[0].content, /DeskPet OS/);
    if (mode === "redirect") {
      res.writeHead(307, { location: "http://127.0.0.1:" + fixture.address().port + "/other" });
      res.end();
      return;
    }
    if (mode === "refused") {
      res.writeHead(429, { "content-type": "application/json" });
      res.end(JSON.stringify({ error: { message: providerKey } }));
      return;
    }
    res.writeHead(200, { "content-type": "text/event-stream", connection: "close" });
    const send = (delta, finish_reason = null) => res.write("data: " + JSON.stringify({
      id: "chatcmpl-fixture", object: "chat.completion.chunk", created: 1800000000, model,
      choices: [{ index: 0, delta, finish_reason }],
    }) + "\n\n");
    send({ role: "assistant" });
    if (mode === "pause") {
      res.once("close", () => { abortSeen = true; });
      return;
    }
    const tool = ["tools", "badTool", "cut"].includes(mode);
    if (tool) {
      send({ content: "A premature statement must stay private." });
      send({ tool_calls: [{ index: 0, id: "status-id", type: "function",
        function: { name: mode === "badTool" ? "not_granted" : "os_status", arguments: "{\"sec" } }] });
      send({ tool_calls: [{ index: 0, function: { arguments: "tion\":\"clock\"}" } }] });
      if (mode === "tools") send({ tool_calls: [{ index: 1, id: "clock-id", type: "function",
        function: { name: "clock", arguments: "{}" } }] });
    } else if (mode === "secret") {
      send({ content: providerKey.slice(0, 10) });
      send({ content: providerKey.slice(10) });
    } else {
      send({ reasoning_content: "private reasoning", content: "<think>concealed</think>" });
      send({ content: "Momo " });
      send({ content: "ready." });
    }
    if (mode !== "cut") {
      send({}, tool ? "tool_calls" : "stop");
      res.write("data: " + JSON.stringify({ id: "chatcmpl-fixture", object: "chat.completion.chunk",
        created: 1800000000, model, choices: [], usage: { prompt_tokens: 7, completion_tokens: 2, total_tokens: 9 } }) + "\n\n");
      res.write("data: [DONE]\n\n");
    }
    res.end();
  } catch {
    badRequest = true;
    res.writeHead(400).end();
  }
});
fixture.listen(0, "127.0.0.1");
await once(fixture, "listening");
const env = { DESKPET_OPENBOT_PORT: port, DESKPET_OPENBOT_TOKEN: token, DESKPET_OPENBOT_API_KEY: providerKey,
  DESKPET_OPENBOT_BASE_URL: "http://127.0.0.1:" + fixture.address().port + "/v1", DESKPET_OPENBOT_MODEL: model };
for (const key of ["SystemRoot", "WINDIR", "TEMP", "TMP", "TMPDIR"]) if (process.env[key]) env[key] = process.env[key];
const child = spawn(process.execPath, ["--no-warnings", worker], { env, windowsHide: true, stdio: ["ignore", "pipe", "pipe"] });
const base = "http://127.0.0.1:" + port;
const auth = { "x-openbot-agent-token": token };
let logged = "";
child.stdout.on("data", data => { logged += data; });
child.stderr.on("data", data => { logged += data; });
async function post(body, extra = {}) {
  return fetch(base, { method: "POST", headers: { ...auth, "content-type": "application/json", accept: "text/event-stream" },
    body: JSON.stringify(body), signal: AbortSignal.timeout(22000), ...extra });
}
async function events(request) {
  const r = await post(request);
  assert.equal(r.status, 200);
  assert.match(r.headers.get("content-type"), /^text\/event-stream/);
  const raw = await r.text();
  assert.ok(!raw.includes(providerKey) && !raw.includes(token));
  assert.doesNotMatch(raw, /"usage"|REASONING|private reasoning|concealed|premature|CUSTOM|encryptedValue/);
  return raw.split(/\r?\n/).filter(row => row.startsWith("data:")).map(row => JSON.parse(row.slice(5)));
}
try {
  for (let n = 0; n < 250 && !logged.includes("MOMO_ENGINE_READY") && child.exitCode === null; n++) await delay(100);
  assert.ok(logged.includes("MOMO_ENGINE_READY") && child.exitCode === null, "worker startup");
  const caps = await fetch(base + "/capabilities", { headers: auth });
  assert.equal(caps.status, 200);
  const stated = await caps.json();
  assert.equal(stated.custom["openbot.clientExecutedTools"].version, 1);
  assert.deepEqual(stated.momo, { version: 1, model });
  assert.equal((await fetch(base + "/capabilities")).status, 401);
  assert.equal((await fetch(base + "/health")).status, 401);
  assert.equal((await fetch(base + "/models", { headers: auth })).status, 404);
  assert.equal((await post(prompt("test"), { headers: { ...auth, origin: "null" } })).status, 403);
  for (const mutate of [
    x => { x.forwardedProps.openbotRoute = { via: "other" }; },
    x => { x.forwardedProps.openbotModelRoute = {}; },
    x => { x.forwardedProps.env = {}; },
    x => { x.forwardedProps.openbotModel.model = "other"; },
    x => { x.baseUrl = "http://127.0.0.1:1"; },
    x => { x.forwardedProps.language = "unknown"; },
    x => { x.context = [{ description: "raw", value: "unknown" }]; },
    x => { x.tools = [{ name: "not_granted", description: "N/A", parameters: {} }]; },
    x => { x.messages.push(user("duplicate")); },
    x => { x.messages[1].content = token; },
  ]) {
    const input = prompt("test");
    mutate(input);
    assert.equal((await post(input)).status, 422);
  }
  assert.equal((await post(prompt("x".repeat(540000)))).status, 413);
  assert.equal(requests, 0);
  console.log("PASS authenticated AG-UI capabilities and local request boundary");
  for (const [lang, pattern] of [["ko", /한국어/], ["en", /English/], ["ja", /日本語/], ["zh-CN", /简体中文/]]) {
    const input = prompt("Local test", lang);
    if (lang === "en") input.forwardedProps.openbotModel.model = model;
    const result = await events(input);
    assert.deepEqual(result.map(e => e.type),
      ["RUN_STARTED", "TEXT_MESSAGE_START", "TEXT_MESSAGE_CONTENT", "TEXT_MESSAGE_END", "RUN_FINISHED"]);
    assert.equal(result[2].delta, "Momo ready.");
    assert.equal(result.at(-1).runId, input.runId);
    assert.match(lastBody.messages[0].content, pattern);
    assert.deepEqual(lastBody.tools.map(t => t.function.name), granted);
  }
  console.log("PASS four languages, pinned model, 11 declared tools, no hidden output");
  mode = "tools";
  const turn = prompt("Clock test");
  const proposal = await events(turn);
  assert.deepEqual(proposal.map(e => e.type), ["RUN_STARTED", "TOOL_CALL_START", "TOOL_CALL_ARGS", "TOOL_CALL_END",
    "TOOL_CALL_START", "TOOL_CALL_ARGS", "TOOL_CALL_END", "RUN_FINISHED"]);
  assert.deepEqual(proposal.at(-1).outcome, { type: "success", pendingToolCallIds: ["status-id", "clock-id"] });
  turn.messages.push({ id: "m-1", role: "assistant", toolCalls: [1, 4].map(i => ({
    id: proposal[i].toolCallId, type: "function", function: { name: proposal[i].toolCallName,
      arguments: proposal[i + 1].delta },
  })) });
  turn.messages.push({ id: "m-2", role: "tool", toolCallId: "status-id", content: "{\"ok\":false}" },
    { id: "m-3", role: "tool", toolCallId: "clock-id", content: "{\"ok\":true}" });
  turn.runId = randomUUID();
  mode = "text";
  const final = await events(turn);
  assert.equal(final[0].threadId, turn.threadId);
  assert.equal(final.at(-1).runId, turn.runId);
  assert.equal(lastBody.messages.at(-2).role, "tool");
  assert.equal(lastBody.messages.at(-2).content, "{\"ok\":false}");
  assert.equal(lastBody.messages.at(-1).tool_call_id, "clock-id");
  console.log("PASS deferred tool proposals and receipt follow-up");
  for (mode of ["redirect", "refused", "badTool", "cut", "secret"]) {
    const before = requests;
    const error = await events(prompt("Offline test"));
    assert.deepEqual(error.map(e => e.type), ["RUN_ERROR"]);
    assert.equal(requests, before + 1);
  }
  mode = "pause";
  const stop = new AbortController();
  const before = requests;
  const waiting = await post(prompt("Abort"), { signal: stop.signal });
  for (let n = 0; n < 60 && requests === before; n++) await delay(50);
  assert.equal(requests, before + 1);
  assert.equal((await post(prompt("Busy"))).status, 429);
  stop.abort();
  await waiting.text().catch(() => {});
  for (let n = 0; n < 40 && !abortSeen; n++) await delay(50);
  assert.ok(abortSeen);
  assert.ok(!badRequest && !logged.includes(token) && !logged.includes(providerKey));
  console.log("PASS cancellation, concurrency, redirects, failed streams, redaction and no retries");
} finally {
  child.kill("SIGTERM");
  fixture.closeAllConnections();
  fixture.close();
  if (child.exitCode === null && !child.signalCode) await once(child, "exit");
}
