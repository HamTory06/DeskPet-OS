// Dedicated loopback worker. There are no shell, file, browser, tool or
// device execution endpoints. The Rust client owns all approvals and actions.
import { timingSafeEqual } from "node:crypto";
import { createServer } from "node:http";
import { HOST, check, cleanEnvironment, settings } from "./config.mjs";
import { appliance } from "./appliance.mjs";
import { prepare, failureMessage } from "./protocol.mjs";
import { receipt } from "./events.mjs";
import { fixedModel } from "./transport.mjs";

const LIMIT = 512 * 1024;
const IDLE = 180000;
const silent = () => {};
const log = { info: silent, warn: silent, error: silent, debug: silent, log: silent };
const fail = (reason) => {
  process.stderr.write(reason + "\n");
  process.exit(1);
};
process.on("uncaughtException", () => fail("MOMO_ENGINE_STOPPED"));
process.on("unhandledRejection", () => fail("MOMO_ENGINE_STOPPED"));

function authorized(req, secret) {
  const values = req.headersDistinct["x-openbot-agent-token"];
  if (!values || values.length !== 1) return false;
  const input = Buffer.from(values[0]);
  return input.length === secret.length && timingSafeEqual(input, secret);
}
function json(res, status, obj) {
  if (res.destroyed || res.writableEnded) return;
  res.writeHead(status, { "content-type": "application/json; charset=utf-8",
    "cache-control": "no-store", connection: "close", "x-content-type-options": "nosniff" });
  res.end(JSON.stringify(obj));
}

async function read(req) {
  const size = req.headers["content-length"];
  if (size && Number(size) > LIMIT) return null;
  const chunks = [];
  let bytes = 0;
  for await (const chunk of req.iterator({ destroyOnReturn: false })) {
    if ((bytes += chunk.length) > LIMIT) return null;
    chunks.push(chunk);
  }
  return new TextDecoder("utf8", { fatal: true }).decode(Buffer.concat(chunks));
}

async function main() {
  check(process.argv.length === 2);
  const mode = process.env.DESKPET_OPENBOT_APPLIANCE;
  check(mode === undefined || mode === "0" || mode === "1");
  if (mode !== "1") check(!process.env.LISTEN_PID && !process.env.LISTEN_FDS);
  const cfg = mode === "1" ? appliance(process.env) : settings(process.env);
  cleanEnvironment();
  const secret = Buffer.from(cfg.token);
  // LangChain and SDK logs may contain provider payloads. Never send them
  // through stderr, including in the error path.
  for (const key of Object.keys(log)) console[key] = silent;
  globalThis.fetch = async () => { throw new Error("Use the pinned model"); };
  await import("./vendor/agent-langgraph-ts/src/json-modules.ts");
  const { runAgent } = await import("./vendor/agent-langgraph-ts/src/run.ts");
  const { openAIModel } = await import("./vendor/agent-langgraph-ts/src/models/openai.ts");
  const { engineCapabilities } = await import("./vendor/agent-langgraph-ts/src/capabilities.ts");
  const { RunAgentInputSchema } = await import("@ag-ui/core/schemas");
  const { EventEncoder } = await import("@ag-ui/encoder");
  const env = Object.freeze({ BOT_MODEL: cfg.model, BOT_PROVIDER: "openai",
    OPENAI_BASE_URL: cfg.base, COPILOTKIT_OPENAI_API: "chat", BOT_MAX_OUTPUT_TOKENS: "2048" });
  const active = new Set();
  let idle, stopping = false;
  function shutdown() {
    if (stopping) return;
    stopping = true;
    clearTimeout(idle);
    for (const cancel of active) cancel.abort();
    server.close(() => process.exit(0));
    server.closeAllConnections();
  }
  function activity() {
    if (!cfg.appliance || stopping) return;
    clearTimeout(idle);
    if (!active.size) idle = setTimeout(shutdown, IDLE);
  }
  const authorities = cfg.appliance ? ["127.0.0.1:4215", "localhost"] : [HOST + ":" + cfg.port];
  const server = createServer({ maxHeaderSize: 8192, headersTimeout: 6000,
    requestTimeout: 12000, keepAliveTimeout: 1000 }, async (req, res) => {
    const reject = (code) => { req.resume(); json(res, code, { error: "request refused" }); };
    if (!authorized(req, secret)) return reject(401);
    if (!authorities.includes(req.headers.host) || req.headers.origin !== undefined ||
        req.headers["sec-fetch-site"] !== undefined || req.headers["content-encoding"]) return reject(403);
    if (req.method === "GET" && req.url === "/capabilities") {
      activity();
      return json(res, 200, { ...engineCapabilities(), momo: { version: 1, model: cfg.model } });
    }
    if (req.method !== "POST" || req.url !== "/") return reject(404);
    if (!/^application\/json(?:\s*;\s*charset=utf-8)?$/i.test(req.headers["content-type"] ?? "")) return reject(415);
    if (active.size !== 0) return reject(429);
    const cancel = new AbortController();
    active.add(cancel);
    activity();
    const timer = setTimeout(() => cancel.abort(), cfg.appliance ? 210000 : 90000);
    res.on("close", () => { if (!res.writableFinished) cancel.abort(); });
    try {
      let parsed;
      try {
        const raw = await read(req);
        if (raw === null) return reject(413);
        parsed = prepare(JSON.parse(raw), cfg, RunAgentInputSchema);
      } catch {
        return reject(422);
      }
      const { input, allowed, language } = parsed;
      const out = receipt(input, allowed, cfg);
      const modelFetch = fixedModel(cfg, cancel.signal, allowed);
      const encoder = new EventEncoder({ accept: "text/event-stream" });
      res.writeHead(200, { "content-type": "text/event-stream; charset=utf-8", "cache-control": "no-store",
        "x-accel-buffering": "no", connection: "close", "x-content-type-options": "nosniff" });
      res.flushHeaders();
      let events;
      try {
        await runAgent(input, { env, emit: out.emit, log, signal: cancel.signal,
          makeModel: run => openAIModel(cfg.model, run, env, modelFetch) });
        check(!cancel.signal.aborted);
        events = out.finish();
      } catch {
        events = [{ type: "RUN_ERROR", code: "MOMO_MODEL_ERROR", message: failureMessage(language) }];
      }
      // Hand back only validated complete frames. A failed step has exactly
      // one error frame, with no partial text or tool calls for the client.
      if (!res.destroyed) {
        for (const event of events) res.write(encoder.encode(event));
        res.end();
      }
    } catch {
      if (!res.headersSent) reject(400);
      else res.destroy();
    } finally {
      clearTimeout(timer);
      active.delete(cancel);
      activity();
    }
  });
  server.on("error", () => fail("MOMO_ENGINE_PORT_UNAVAILABLE"));
  server.on("clientError", (_, conn) => conn.destroy());
  server.on("checkContinue", (_, res) => json(res, 417, { error: "request refused" }));
  server.maxConnections = 12;
  server.maxRequestsPerSocket = 1;
  for (const event of ["SIGINT", "SIGTERM"]) {
    process.once(event, shutdown);
  }
  const listener = cfg.appliance ? { fd: 3, exclusive: true } : { host: HOST, port: cfg.port, exclusive: true };
  server.listen(listener, () => {
    activity();
    process.stdout.write("MOMO_ENGINE_READY " + (cfg.appliance ? "unix" : "http://127.0.0.1:" + cfg.port) + "\n");
  });
}

main().catch(() => fail("MOMO_ENGINE_CONFIGURATION_OR_START_FAILED"));
