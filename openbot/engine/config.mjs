// The HTTP input never selects an address, an API key, or a provider.
import { constants, closeSync, fstatSync, lstatSync, openSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { isAbsolute, join } from "node:path";

export const HOST = "127.0.0.1";
export function listenPort(value = "4215") {
  check(typeof value === "string" && /^[1-9][0-9]{3,4}$/.test(value));
  const port = Number(value);
  check(port >= 1024 && port <= 65535);
  return port;
}
export const TOKEN = /^[A-Za-z0-9._~-]{24,256}$/;
const MODEL = /^[A-Za-z0-9][A-Za-z0-9._:/+@-]{0,127}$/;
export const DEFAULT_BASE = "http://127.0.0.1:1234/v1";

export function check(ok) {
  if (!ok) throw new Error("Invalid DeskPet OpenBot configuration or event");
}

export function tokenPath(env) {
  const explicit = env.DESKPET_OPENBOT_TOKEN_FILE;
  if (explicit !== undefined) {
    check(isAbsolute(explicit));
    return explicit;
  }
  if (process.platform === "win32") {
    check(env.LOCALAPPDATA && isAbsolute(env.LOCALAPPDATA));
    return join(env.LOCALAPPDATA, "DeskPet-OpenBot", "engine.token");
  }
  const state = env.XDG_STATE_HOME || join(homedir(), ".local", "state");
  check(isAbsolute(state));
  return join(state, "deskpet-openbot", "engine.token");
}

export function privateLine(file) {
  check(isAbsolute(file) && lstatSync(file).isFile());
  const fd = openSync(file, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0));
  try {
    const stat = fstatSync(fd);
    check(stat.isFile() && stat.nlink === 1 && stat.size > 0 && stat.size <= 4098);
    if (process.platform !== "win32") {
      check(stat.uid === process.getuid() && (stat.mode & 0o077) === 0);
    }
    const line = readFileSync(fd, "utf8").replace(/\r?\n$/, "");
    check(/^[!-~]+$/.test(line));
    return line;
  } finally {
    closeSync(fd);
  }
}

export function modelName(model) {
  return typeof model === "string" && MODEL.test(model) && model !== "auto" &&
    !model.includes("..") && !model.includes("://");
}

export function baseUrl(raw, allowExternal, listener = 4215) {
  const base = raw.replace(/\/$/, "");
  const match = /^http:\/\/127\.0\.0\.1:([1-9][0-9]{0,4})\/v1$/.exec(base);
  if (match) {
    const port = Number(match[1]);
    check(port >= 1024 && port <= 65535 && port !== listener);
    return { base, remote: false };
  }
  check(allowExternal === "1" && base === "https://api.openai.com/v1");
  return { base, remote: true };
}

export function settings(env) {
  const model = env.DESKPET_OPENBOT_MODEL;
  const port = listenPort(env.DESKPET_OPENBOT_PORT);
  check(modelName(model));
  const { base, remote } = baseUrl(env.DESKPET_OPENBOT_BASE_URL ?? DEFAULT_BASE,
    env.DESKPET_OPENBOT_ALLOW_EXTERNAL, port);
  check(!(env.DESKPET_OPENBOT_TOKEN && env.DESKPET_OPENBOT_TOKEN_FILE));
  const token = env.DESKPET_OPENBOT_TOKEN ?? privateLine(tokenPath(env));
  check(TOKEN.test(token) && !model.includes(token));
  const file = env.DESKPET_OPENBOT_API_KEY_FILE;
  check(!(file && env.DESKPET_OPENBOT_API_KEY));
  const key = file ? privateLine(file) : (env.DESKPET_OPENBOT_API_KEY ?? "");
  check((!key && !remote) || (/^[!-~]{1,4096}$/.test(key) && key !== token &&
      !key.includes(token) && !model.includes(key)));
  return Object.freeze({ model, token, base, key, remote, port });
}

export function cleanEnvironment() {
  // A standalone worker must never inherit SDK tracing, a proxy, a route, or an unrelated API key.
  for (const name of Object.keys(process.env)) {
    if (!/^(?:SystemRoot|WINDIR|TEMP|TMP|TMPDIR|LANG|LC_ALL|TZ)$/i.test(name)) delete process.env[name];
  }
  process.env.NODE_ENV = "production";
  process.env.LANGCHAIN_TRACING_V2 = "false";
  process.env.LANGSMITH_TRACING = "false";
}
