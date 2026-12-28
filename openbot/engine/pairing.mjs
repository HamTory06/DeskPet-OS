import { randomBytes } from "node:crypto";
import { existsSync, lstatSync, mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { baseUrl, check, modelName, privateLine, tokenPath, TOKEN } from "./config.mjs";

export function userFiles(env) {
  // A system service uses server.mjs directly. Never pair, modify or show
  // credentials injected by a service manager or command environment.
  for (const name of ["TOKEN", "TOKEN_FILE", "API_KEY", "API_KEY_FILE", "ALLOW_EXTERNAL"]) {
    check(env["DESKPET_OPENBOT_" + name] === undefined);
  }
  const file = tokenPath(env);
  const dir = dirname(file);
  mkdirSync(dir, { recursive: true, mode: 0o700 });
  const stat = lstatSync(dir);
  check(stat.isDirectory() && !stat.isSymbolicLink());
  if (process.platform !== "win32") check(stat.uid === process.getuid() && (stat.mode & 0o077) === 0);
  return { file, prefs: join(dir, "model.json") };
}

export function ensureToken(file) {
  const created = !existsSync(file);
  if (created) {
    const token = randomBytes(32).toString("base64url");
    writeFileSync(file, token + "\n", { flag: "wx", mode: 0o600 });
  }
  const value = privateLine(file);
  check(TOKEN.test(value));
  return { created, value };
}

function profile(value) {
  check(typeof value.base === "string" && modelName(value.model));
  check(!/^sk-[a-zA-Z0-9_-]{16,}/.test(value.model));
  const { base } = baseUrl(value.base, "0");
  return { base, model: value.model };
}
export function loadProfile(file) {
  if (!existsSync(file)) return;
  const stat = lstatSync(file);
  check(stat.isFile() && stat.size < 2048);
  return profile(JSON.parse(readFileSync(file, "utf8")));
}
export function saveProfile(file, value) {
  const safe = profile(value);
  const paired = join(dirname(file), "engine.token");
  if (existsSync(paired)) check(!safe.model.includes(privateLine(paired)));
  const tmp = file + "." + randomBytes(12).toString("hex");
  writeFileSync(tmp, JSON.stringify(safe) + "\n", { flag: "wx", mode: 0o600 });
  renameSync(tmp, file);
  return safe;
}
