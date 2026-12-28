// Build in a new directory. No install, update, or cleanup touches the source.
import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import {
  existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync,
  readdirSync, realpathSync, rmSync, writeFileSync,
} from "node:fs";
import { dirname, isAbsolute, join, relative, resolve, sep } from "node:path";
import { parseArgs } from "node:util";
import { compact } from "./compact.mjs";

const ROOT = resolve(import.meta.dirname, "..");
const PIN = "d9215e0d433c2a8fc66ed188d68e94caee381a41750993ec4d87d4776dff4378";
const NOTICE_PIN = "d23cc04ad30744e005d87b9a216d09006bbd58818a88c7eb277507be95c3e8f3";
const { values } = parseArgs({ options: {
  out: { type: "string" }, "compact-out": { type: "string" }, cache: { type: "string" }, source: { type: "string" },
  "npm-cli": { type: "string" }, offline: { type: "boolean" },
}});
function require(ok, detail) {
  if (!ok) throw new Error(detail);
}
const sha = bytes => createHash("sha256").update(bytes).digest("hex");
function read(path, pin) {
  require(lstatSync(path).isFile(), "Use a regular source file");
  const bytes = readFileSync(path);
  require(!pin || sha(bytes) === pin, "Source pin mismatch for " + path);
  return bytes;
}
function inside(base, name) {
  const target = resolve(base, name);
  require(!isAbsolute(name) && target.startsWith(base + sep), "Invalid source path");
  return target;
}
function copy(base, name, target, pin) {
  const file = inside(base, name);
  const bytes = read(file, pin);
  const dest = inside(target, name);
  mkdirSync(dirname(dest), { recursive: true });
  writeFileSync(dest, bytes, { flag: "wx" });
}
function plain(obj, file) {
  writeFileSync(file, JSON.stringify(obj, null, 2) + "\n", { flag: "wx" });
}
function npmLocation() {
  const dir = dirname(process.execPath);
  const choices = [
    values["npm-cli"], join(dir, "node_modules/npm/bin/npm-cli.js"),
    resolve(dir, "../lib/node_modules/npm/bin/npm-cli.js"), "/usr/share/nodejs/npm/bin/npm-cli.js",
  ].filter(Boolean);
  const found = choices.find(p => existsSync(p) && lstatSync(p).isFile());
  require(found, "Provide a trusted --npm-cli /path/to/npm-cli.js");
  return resolve(found);
}

require(Number(process.versions.node.split(".")[0]) >= 24, "Use Node 24 or later");
require(values.out, "Choose a new --out directory");
const output = resolve(values.out);
const source = values.source ? resolve(values.source) : join(ROOT, "vendor");
require(!existsSync(output) && !output.startsWith(source + sep) && !output.startsWith(ROOT + sep),
  "Use a new build directory outside the sources");
const cache = values.cache && resolve(values.cache);
require(!cache || (!cache.startsWith(output + sep) && cache !== output), "Keep the npm cache outside the runtime");
const manifest = JSON.parse(read(join(ROOT, "upstream.lock.json"), PIN));
const notices = JSON.parse(read(join(ROOT, "notices/sources.json"), NOTICE_PIN));
const npm = npmLocation();
const pack = "agent-langgraph-ts/package-lock.json";
const lock = JSON.parse(read(join(source, pack), manifest.files[pack]));
const active = Object.entries(lock.packages).filter(([name, row]) => name && !row.dev);
require(lock.lockfileVersion === 3 && active.length === 71, "Unreviewed dependency set");
for (const [name, row] of active) {
  require(name.startsWith("node_modules/") && row.resolved?.startsWith("https://registry.npmjs.org/") &&
    /^sha512-[A-Za-z0-9+/]+=*$/.test(row.integrity) && !row.hasInstallScript && !row.os && !row.cpu && !row.link,
    "Unexpected runtime dependency " + name);
}
mkdirSync(dirname(output), { recursive: true });
mkdirSync(output, { mode: 0o700 });
for (const [name, pin] of Object.entries(manifest.files)) copy(source, name, join(output, "vendor"), pin);
for (const path of ["appliance.mjs", "config.mjs", "server.mjs", "transport.mjs", "events.mjs", "protocol.mjs", "launch.mjs",
  "pairing.mjs", "START.md", "NOTICE.md", "upstream.lock.json", "notices/sources.json"]) copy(ROOT, path, output);
for (const sources of Object.values(notices)) {
  for (const [name, entry] of Object.entries(sources)) copy(ROOT, "notices/" + name, output, entry.sha256);
}
const workspace = join(output, "vendor/agent-langgraph-ts");
function install(folder) {
  const scratch = mkdtempSync(join(dirname(output), ".openbot-npm-"));
  try {
    const env = {
      PATH: dirname(process.execPath), HOME: scratch, USERPROFILE: scratch, TMP: scratch, TEMP: scratch, TMPDIR: scratch,
      NPM_CONFIG_USERCONFIG: join(scratch, "user.npmrc"), NPM_CONFIG_GLOBALCONFIG: join(scratch, "global.npmrc"),
      NPM_CONFIG_CACHE: cache || join(scratch, "cache"), NPM_CONFIG_REGISTRY: "https://registry.npmjs.org/",
      NPM_CONFIG_STRICT_SSL: "true", NPM_CONFIG_UPDATE_NOTIFIER: "false", NPM_CONFIG_IGNORE_SCRIPTS: "true",
    };
    for (const key of ["SystemRoot", "ComSpec", "WINDIR"]) if (process.env[key]) env[key] = process.env[key];
    writeFileSync(env.NPM_CONFIG_USERCONFIG, "");
    writeFileSync(env.NPM_CONFIG_GLOBALCONFIG, "");
    const args = [npm, "ci", "--ignore-scripts", "--omit=dev", "--no-bin-links", "--no-audit", "--no-fund",
      "--no-progress", "--fetch-retries=1", "--fetch-timeout=30000"];
    if (values.offline) args.push("--offline");
    const child = spawnSync(process.execPath, args, { cwd: folder, env, stdio: "inherit",
      windowsHide: true, shell: false, timeout: 240000 });
    require(child.status === 0, "Locked npm install failed");
  } finally {
    // mkdtempSync created this empty, private folder for this invocation alone.
    require(lstatSync(scratch).isDirectory() && dirname(realpathSync(scratch)) === realpathSync(dirname(output)),
      "Refusing to remove an unexpected scratch directory");
    rmSync(scratch, { recursive: true, force: true, maxRetries: 3 });
  }
}
install(workspace);

const index = [], indexLines = [
  "OpenBot   Copyright (c) 2026 CopilotKit   MIT   vendor/LICENSE",
  "The package license files listed below are included in this distribution.", "",
];
for (const [name, row] of active) {
  const here = inside(workspace, name);
  require(lstatSync(here).isDirectory(), "Unexpected package directory");
  const pack = JSON.parse(read(join(here, "package.json")));
  require(row.version === pack.version && name.endsWith("/" + pack.name), "Installed package mismatch");
  const paths = readdirSync(here).filter(item => /^(?:licen[cs]e|notice|copying)/i.test(item))
    .filter(item => lstatSync(join(here, item)).isFile())
    .map(item => "vendor/agent-langgraph-ts/" + name + "/" + item);
  for (const item of Object.keys(notices[pack.name] ?? {})) paths.push("notices/" + item);
  require(paths.length && row.license, "Missing notice " + pack.name);
  index.push({ name: pack.name, version: row.version, license: row.license, integrity: row.integrity, paths });
  indexLines.push(pack.name + "@" + row.version + "   " + row.license, ...paths.map(x => "  " + x));
}
plain({ source: manifest.upstream, commit: manifest.commit, protocol: 1, dependencies: index },
  join(output, "ENGINE.json"));
writeFileSync(join(output, "THIRD-PARTY-NOTICES.txt"), indexLines.join("\n") + "\n", { flag: "wx" });
function verifyTree(folder) {
  for (const item of readdirSync(folder, { withFileTypes: true })) {
    const child = join(folder, item.name);
    if (item.isDirectory()) verifyTree(child);
    else require(item.isFile() && !/\.(?:node|exe|dll|cmd|bat|ps1|token|pem|key)$/i.test(item.name) &&
      ![".npmrc", ".env", "model.json"].includes(item.name), "Unexpected file " + relative(output, child));
  }
}
verifyTree(output);
console.log("MOMO_ENGINE_BUILT", manifest.commit, index.length, "runtime dependencies");
if (values["compact-out"]) {
  const scratch = mkdtempSync(join(dirname(output), ".openbot-compile-"));
  try {
    await compact(output, resolve(values["compact-out"]), join(scratch, "compiler"), install);
  } finally {
    require(lstatSync(scratch).isDirectory() && dirname(realpathSync(scratch)) === realpathSync(dirname(output)),
      "Unexpected temporary compiler directory");
    rmSync(scratch, { recursive: true, force: true, maxRetries: 6, retryDelay: 250 });
  }
}
