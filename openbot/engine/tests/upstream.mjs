// Baseline, before the DeskPet transport and event gate. The real upstream
// runAgent calls its own chatModel. Its only allowed HTTP destination is this fixture.
import { createServer } from "node:http";
import { once } from "node:events";
import { randomBytes, randomUUID } from "node:crypto";
import assert from "node:assert/strict";
import { pathToFileURL } from "node:url";
import { resolve } from "node:path";

const src = pathToFileURL(resolve(process.argv[2] || ".", "vendor/agent-langgraph-ts/src") + "/");
for (const key of Object.keys(process.env)) {
  if (!/^(?:systemroot|windir|temp|tmp|tmpdir|lang|tz)$/i.test(key)) delete process.env[key];
}
const secret = randomBytes(32).toString("hex");
const model = "momo-upstream-test";
let requests = 0;
const fixture = createServer(async (req, res) => {
  let raw = "";
  for await (const chunk of req) raw += chunk;
  const body = JSON.parse(raw);
  assert.equal(req.url, "/v1/chat/completions");
  assert.ok(req.headers.authorization === "Bearer " + secret);
  assert.equal(body.model, model);
  assert.equal(body.stream, true);
  requests++;
  const tools = body.tools?.length;
  const send = (delta, reason = null) => "data: " + JSON.stringify({
    id: "fixture", object: "chat.completion.chunk", model,
    choices: [{ index: 0, delta, finish_reason: reason }],
  }) + "\n\n";
  const content = tools ? { tool_calls: [{ index: 0, id: "fixture-clock", type: "function",
    function: { name: "clock", arguments: "{}" } }] } : { content: "Fixture reply" };
  res.writeHead(200, { "content-type": "text/event-stream" });
  res.end(send({ role: "assistant" }) + send(content) + send({}, tools ? "tool_calls" : "stop") + "data: [DONE]\n\n");
});
fixture.listen(0, "127.0.0.1");
await once(fixture, "listening");
try {
  const base = "http://127.0.0.1:" + fixture.address().port + "/v1";
  const local = globalThis.fetch.bind(globalThis);
  globalThis.fetch = async (input, init) => {
    const req = new Request(input, init);
    if (req.url !== base + "/chat/completions" || req.method !== "POST") throw new Error("Fixture boundary");
    return local(req, { redirect: "error" });
  };
  await import(new URL("json-modules.ts", src));
  const { runAgent } = await import(new URL("run.ts", src));
  for (const offered of [false, true]) {
    const events = [];
    await runAgent({
      threadId: randomUUID(), runId: randomUUID(), context: [], state: {},
      tools: offered ? [{ name: "clock", description: "Test local clock", parameters: { type: "object", properties: {} } }] : [],
      messages: [{ role: "user", id: "m-1", content: "Offline baseline" }],
      forwardedProps: { openbotSendOnce: true, openbotModel: { model } },
    }, {
      env: { BOT_PROVIDER: "openai", BOT_MODEL: model, OPENAI_BASE_URL: base,
        OPENAI_API_KEY: secret, COPILOTKIT_OPENAI_API: "chat" },
      emit: event => events.push(event), signal: AbortSignal.timeout(15000),
      log: { warn() {}, info() {}, error() {}, debug() {} },
    });
    assert.equal(events[0].type, "RUN_STARTED");
    assert.equal(events.at(-1).type, "RUN_FINISHED");
    if (offered) {
      assert.ok(events.some(e => e.type === "TOOL_CALL_START" && e.toolCallName === "clock"));
      assert.ok(!events.some(e => e.type === "TOOL_CALL_RESULT"));
      assert.deepEqual(events.at(-1).outcome, { type: "success", pendingToolCallIds: ["fixture-clock"] });
    } else {
      assert.ok(events.some(e => e.type === "TEXT_MESSAGE_CONTENT" && e.delta === "Fixture reply"));
    }
  }
  assert.equal(requests, 2);
  console.log("PASS pinned upstream OpenBot runAgent + default chatModel, text and tool hand-back");
} finally {
  fixture.closeAllConnections();
  fixture.close();
}
