// The appliance has no network listener or model route. systemd owns the
// listener and the llama-server socket, and grants access to a private token.
import { closeSync, constants, fstatSync, lstatSync, openSync, readFileSync, readlinkSync } from "node:fs";
import { request } from "node:http";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { check, privateLine, TOKEN } from "./config.mjs";

export const ENGINE_SOCKET = "/run/deskpet-openbot.sock";
const MODEL_SOCKET = "/run/deskpet-model/model.sock";

const SERVICE_DIRECTORY = "/run/credentials/deskpet-openbot.service";
const SERVICE_TOKEN = SERVICE_DIRECTORY + "/engine.token";

// systemd may retain root ownership and grant the service read access with a
// named ACL. This branch is reached only after the inherited listener check.
// Never apply these exceptions to the standalone user's token or model key.
function credential(env) {
  const file = env.DESKPET_OPENBOT_TOKEN_FILE;
  check(file && file.endsWith("/engine.token") && process.getuid() !== 0);
  if (env.CREDENTIALS_DIRECTORY) check(file === join(env.CREDENTIALS_DIRECTORY, "engine.token"));
  const before = lstatSync(file);
  if (before.uid !== 0) return privateLine(file);
  check(env.CREDENTIALS_DIRECTORY === SERVICE_DIRECTORY && file === SERVICE_TOKEN);
  check(process.getgid() !== 0 && !process.getgroups().includes(0));
  for (const path of ["/run", "/run/credentials", SERVICE_DIRECTORY]) {
    const dir = lstatSync(path);
    check(dir.isDirectory() && dir.uid === 0 && (dir.mode & 0o022) === 0);
  }
  check(before.isFile());
  // Actual access is checked by the kernel as the service UID. Reject a
  // symlink, a changed inode, hard links, any writer or an unrelated owner.
  const fd = openSync(file, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
  try {
    const stat = fstatSync(fd);
    const mode = stat.mode & 0o7777;
    check(stat.dev === before.dev && stat.ino === before.ino && stat.isFile() && stat.nlink === 1);
    check(stat.uid === 0 && stat.gid === 0 && (mode === 0o440 || mode === 0o400));
    check(stat.size >= 24 && stat.size <= 258);
    return readFileSync(fd, "utf8").replace(/\r?\n$/, "");
  } finally {
    closeSync(fd);
  }
}

export function appliance(env) {
  check(process.platform === "linux" && env.DESKPET_OPENBOT_APPLIANCE === "1");
  check(env.LISTEN_PID === String(process.pid) && env.LISTEN_FDS === "1");
  check(fstatSync(3).isSocket() && lstatSync(ENGINE_SOCKET).isSocket());
  // The socket object and its pathname have different inodes. Compare the
  // inherited descriptor with the kernel's own Unix listener table.
  const inode = /^socket:\[([0-9]+)\]$/.exec(readlinkSync("/proc/self/fd/3"))?.[1];
  const unix = readFileSync("/proc/self/net/unix", "utf8");
  check(inode && unix.split("\n").some(line => {
    const row = line.trim().split(/\s+/);
    return row.length === 8 && row[3] === "00010000" && row[4] === "0001" &&
      row[5] === "01" && row[6] === inode && row[7] === ENGINE_SOCKET;
  }));
  for (const name of ["PORT", "TOKEN", "BASE_URL", "API_KEY", "API_KEY_FILE", "ALLOW_EXTERNAL"]) {
    check(env["DESKPET_OPENBOT_" + name] === undefined);
  }
  const model = "qwen3-momo";
  check(env.DESKPET_OPENBOT_MODEL === undefined || env.DESKPET_OPENBOT_MODEL === model);
  const token = credential(env);
  check(TOKEN.test(token));
  // LangChain constructs a Request object with this origin. Only the path
  // below is transmitted, through socketPath. No TCP request is made.
  return Object.freeze({ appliance: true, model, token, base: "http://localhost/v1", key: "", remote: false });
}

async function ready(signal) {
  const stop = AbortSignal.any([signal, AbortSignal.timeout(85000)]);
  while (!stop.aborted) {
    try {
      if (lstatSync(MODEL_SOCKET).isSocket()) {
        const status = await new Promise((resolve, reject) => {
          const probe = request({ socketPath: MODEL_SOCKET, path: "/health", method: "GET",
            agent: false, signal: stop, headers: { host: "localhost", connection: "close" } }, res => {
            const result = res.statusCode;
            res.destroy();
            resolve(result);
          });
          probe.once("error", reject);
          probe.end();
        });
        if (status === 200) return;
        if (status !== 503) break;
      }
    } catch (err) {
      if (!["ENOENT", "ECONNREFUSED", "ECONNRESET", "EPIPE"].includes(err.code)) break;
    }
    await delay(750, undefined, { signal: stop });
  }
  throw new Error("Local model is not ready");
}

export async function localModel(data, signal) {
  await ready(signal);
  return new Promise((resolve, reject) => {
    const call = request({
      socketPath: MODEL_SOCKET, path: "/v1/chat/completions", method: "POST", signal, agent: false,
      headers: { host: "localhost", connection: "close", "content-type": "application/json",
        "content-length": data.length, accept: "text/event-stream" },
    }, resolve);
    call.once("error", reject);
    call.end(data);
  });
}
