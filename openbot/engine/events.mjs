import { check } from "./config.mjs";
import { id, noSecrets, record } from "./protocol.mjs";

function publicText(raw, cfg) {
  noSecrets(raw, cfg);
  const clean = raw.replace(/<(think|thinking|analysis|reasoning|thought)\b[^>]*>[\s\S]*?<\/\1\s*>/gi, "").trim();
  check(!/<\/?(?:think|analysis|reasoning|thought)|<\|(?:channel|analysis|start)\|>/i.test(clean));
  return clean;
}

// AG-UI allows an early TOOL_CALL_END, followed by a failed run. Momo must
// only see a proposal after the *complete* hand-back agrees with every ID.
export function receipt(input, allowed, cfg) {
  const { runId, threadId } = input;
  const calls = new Map(), texts = new Map();
  let started = false, closed = false, invalid = false, size = 0, count = 0, outcome;
  function append(slot, piece, limit) {
    check(slot && !slot.closed && typeof piece === "string");
    check((size += piece.length) <= 131072 && slot.body.length + piece.length <= limit);
    slot.body += piece;
  }
  function accept(event) {
    check(++count <= 16384 && !closed);
    if (event.type === "RUN_STARTED") {
      check(!started && event.runId === runId && event.threadId === threadId);
      started = true;
      return;
    }
    check(started);
    switch (event.type) {
      case "TEXT_MESSAGE_START": {
        const key = id(event.messageId);
        check(!texts.has(key) && event.role === "assistant" && texts.size < 8);
        texts.set(key, { body: "" });
        break;
      }
      case "TEXT_MESSAGE_CONTENT":
        append(texts.get(event.messageId), event.delta, 65536);
        break;
      case "TEXT_MESSAGE_END": {
        const slot = texts.get(event.messageId);
        check(slot && !slot.closed);
        slot.closed = true;
        break;
      }
      case "TOOL_CALL_START": {
        const key = id(event.toolCallId);
        check(allowed.has(event.toolCallName) && !calls.has(key) && calls.size < 16);
        check(!input.messages.some(row => row.toolCalls?.some(call => call.id === key)));
        calls.set(key, { body: "", name: event.toolCallName,
          parent: event.parentMessageId ? id(event.parentMessageId) : undefined });
        break;
      }
      case "TOOL_CALL_ARGS":
        append(calls.get(event.toolCallId), event.delta, 32768);
        break;
      case "TOOL_CALL_END": {
        const slot = calls.get(event.toolCallId);
        check(slot && !slot.closed);
        const raw = slot.body.trim();
        noSecrets(record(JSON.parse(raw)), cfg);
        check(!/<\/?(?:think|analysis|reasoning|thought)|<\|channel\|>/i.test(raw));
        slot.closed = true;
        break;
      }
      case "RUN_FINISHED":
        check(event.runId === runId && event.threadId === threadId);
        closed = true;
        outcome = event.outcome;
        break;
      case "RUN_ERROR":
      case "MESSAGES_SNAPSHOT":
      case "TOOL_CALL_RESULT":
        invalid = true;
        break;
      default:
        // No reasoning tokens, custom telemetry, progress data or snapshots.
        break;
    }
  }
  return {
    emit(event) {
      if (invalid) return;
      try { accept(event); } catch { invalid = true; }
    },
    finish() {
      check(!invalid && closed && started && (calls.size || texts.size));
      check([...calls.values(), ...texts.values()].every(s => s.closed));
      const events = [{ type: "RUN_STARTED", runId, threadId }];
      const end = { type: "RUN_FINISHED", runId, threadId };
      if (calls.size) {
        const ids = [...calls.keys()];
        check(outcome?.type === "success" && JSON.stringify(ids) === JSON.stringify(outcome.pendingToolCallIds));
        end.outcome = { type: "success", pendingToolCallIds: ids };
        // A request for a tool is not an execution receipt. Only the Rust
        // client may decide to ask for consent, issue or deny it, and resume.
        for (const [toolCallId, slot] of calls) {
          events.push({ type: "TOOL_CALL_START", toolCallId, toolCallName: slot.name,
            ...(slot.parent ? { parentMessageId: slot.parent } : {}) });
          events.push({ type: "TOOL_CALL_ARGS", toolCallId, delta: slot.body });
          events.push({ type: "TOOL_CALL_END", toolCallId });
        }
      } else {
        check(outcome === undefined);
        for (const [messageId, slot] of texts) {
          const delta = publicText(slot.body, cfg);
          if (!delta) continue;
          events.push({ type: "TEXT_MESSAGE_START", role: "assistant", messageId });
          events.push({ type: "TEXT_MESSAGE_CONTENT", messageId, delta });
          events.push({ type: "TEXT_MESSAGE_END", messageId });
        }
        check(events.length > 1);
      }
      events.push(end);
      noSecrets(events, cfg);
      noSecrets(events.map(e => e.delta ?? "").join(""), cfg);
      return events;
    },
  };
}
