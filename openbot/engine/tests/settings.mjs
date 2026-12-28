// Pairing and startup checks use a new synthetic profile only.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmdirSync, statSync, unlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const root = resolve(process.argv[2] || ".");
const { ensureToken, loadProfile, saveProfile, userFiles } = await import(pathToFileURL(join(root, "pairing.mjs")));
const { baseUrl, modelName, settings, listenPort, TOKEN } = await import(pathToFileURL(join(root, "config.mjs")));
const directory = mkdtempSync(join(tmpdir(), "momo-private-fixture-"));
const env = { HOME: directory, XDG_STATE_HOME: directory, LOCALAPPDATA: directory, TEMP: directory, TMP: directory };
for (const name of ["SystemRoot", "WINDIR"]) if (process.env[name]) env[name] = process.env[name];
const { file, prefs } = userFiles(env);
assert.equal(dirname(dirname(file)), directory);
assert.equal(dirname(file), dirname(prefs));
try {
  for (const bad of ["", "80", "65536", "0", "-1073", "04215", "1234x", "127.0.0.1:4215"]) {
    assert.throws(() => listenPort(bad));
  }
  assert.equal(listenPort(), 4215);
  assert.equal(listenPort("1024"), 1024);
  assert.equal(listenPort("65535"), 65535);
  for (const bad of ["", "auto", "../model", "x..y", "a://b", "model name", "x".repeat(129)]) {
    assert.ok(!modelName(bad));
  }
  for (const valid of ["llama3.2:1b", "Qwen/Qwen3-0.6B+q4@gguf", "a".repeat(128)]) assert.ok(modelName(valid));
  for (const bad of ["http://0.0.0.0:8080/v1", "http://localhost:8080/v1", "http://127.0.0.1:4215/v1",
    "http://127.0.0.1:8080/v1?x", "https://api.openai.com/v1", "https://example.org/v1"]) {
    assert.throws(() => baseUrl(bad, "0"));
  }
  assert.equal(baseUrl("https://api.openai.com/v1", "1").remote, true);
  assert.throws(() => baseUrl("https://example.org/v1", "1"));
  assert.throws(() => userFiles({ ...env, DESKPET_OPENBOT_TOKEN_FILE: file }));
  const pair = ensureToken(file);
  assert.ok(pair.created && TOKEN.test(pair.value) && pair.value.length === 43);
  const again = ensureToken(file);
  assert.ok(!again.created && again.value === pair.value);
  assert.ok(readFileSync(file, "utf8") === pair.value + "\n");
  if (process.platform !== "win32") assert.equal(statSync(file).mode & 0o777, 0o600);
  assert.equal(loadProfile(prefs), undefined);
  assert.throws(() => saveProfile(prefs, { model: pair.value, base: "http://127.0.0.1:8080/v1" }));
  const saved = saveProfile(prefs, { model: "fixture", base: "http://127.0.0.1:11434/v1", token: pair.value });
  assert.ok(!readFileSync(prefs, "utf8").includes(pair.value));
  assert.deepEqual(loadProfile(prefs), saved);
  const cfg = settings({ ...env, DESKPET_OPENBOT_MODEL: "fixture" });
  assert.ok(cfg.token === pair.value && cfg.base === "http://127.0.0.1:1234/v1");
  for (const token of ["a".repeat(23), "b".repeat(257), "x".repeat(26) + "@", "x".repeat(24) + "\n"]) {
    assert.throws(() => settings({ ...env, DESKPET_OPENBOT_TOKEN: token, DESKPET_OPENBOT_MODEL: "fixture" }));
  }
  for (const mode of ["start", "setup", "code"]) {
    const result = spawnSync(process.execPath, [join(root, "launch.mjs"), mode], {
      env, windowsHide: true, stdio: ["ignore", "pipe", "pipe"], encoding: "utf8", timeout: 8000,
    });
    assert.equal(result.status, 1);
    assert.ok(!result.stdout.includes(pair.value) && !result.stderr.includes(pair.value));
  }
  console.log("PASS synthetic private profile, token reuse, valid ports and models, restricted endpoints and no redirected pairing");
} finally {
  if (existsSync(file)) unlinkSync(file);
  if (existsSync(prefs)) unlinkSync(prefs);
  rmdirSync(dirname(file));
  rmdirSync(directory);
}
