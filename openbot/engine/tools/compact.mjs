import { createHash } from "node:crypto";
import { copyFileSync, existsSync, lstatSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { isBuiltin } from "node:module";
import { dirname, join, resolve, sep } from "node:path";
import { pathToFileURL } from "node:url";

const HASH = "b1b6b769d7028f3b464f136394060afede710857d213828d21bbe584f2531aac";
const sha = bytes => createHash("sha256").update(bytes).digest("hex");
const read = name => readFileSync(name, "utf8");
const write = (name, data) => writeFileSync(name, data, { flag: "wx" });

function require(ok, reason) {
  if (!ok) throw new Error(reason);
}

const pinnedOnly = {
  name: "deskpet-openai-wire",
  setup(build) {
    // These SDK constructors are also used in instanceof checks within
    // OpenBot. Keep the class checks, reject construction, and exclude SDK
    // code that could reach other services or launch child processes.
    build.onResolve({ filter: /^@langchain\/(anthropic|google)$/ },
      args => ({ path: args.path, namespace: "unused-provider" }));
    build.onLoad({ filter: /.*/, namespace: "unused-provider" }, () => ({
      contents: 'export class ChatAnthropic {constructor(){throw new Error("Provider unavailable")}} export class ChatGoogle {constructor(){throw new Error("Provider unavailable")}}',
    }));
    // All TS and JSON imports will have been resolved and inlined. The
    // original Node TS resolver is used only for the unbundled baseline.
    build.onResolve({ filter: /^\.\/vendor\/agent-langgraph-ts\/src\/json-modules\.ts$/ },
      () => ({ path: "hook", namespace: "native-ts" }));
    build.onLoad({ filter: /.*/, namespace: "native-ts" }, () => ({ contents: "export {}" }));
  },
};

export async function compact(full, target, compiler, install) {
  const repo = resolve(import.meta.dirname, "..");
  require(!existsSync(target) && !target.startsWith(repo + sep) && !target.startsWith(full + sep),
    "Choose a separate new compact directory");
  const packageLock = join(import.meta.dirname, "compiler/package-lock.json");
  require(sha(readFileSync(packageLock)) === HASH, "Unreviewed compiler lock");
  const browser = JSON.parse(read(packageLock));
  require(browser.packages["node_modules/esbuild"].version === "0.28.2", "Compiler version");
  for (const [name, row] of Object.entries(browser.packages)) {
    if (!name) continue;
    require(row.resolved.startsWith("https://registry.npmjs.org/") &&
      /^sha512-[A-Za-z0-9+/]+=*$/.test(row.integrity), "Unpinned build package");
  }
  mkdirSync(compiler, { mode: 0o700 });
  copyFileSync(packageLock, join(compiler, "package-lock.json"));
  copyFileSync(join(import.meta.dirname, "compiler/package.json"), join(compiler, "package.json"));
  install(compiler);
  delete process.env.ESBUILD_BINARY_PATH;
  const mod = join(compiler, "node_modules/esbuild");
  const esbuild = await import(pathToFileURL(join(mod, "lib/main.js")));
  require(esbuild.version === "0.28.2", "Wrong compiler");
  mkdirSync(dirname(target), { recursive: true });
  mkdirSync(target, { mode: 0o700 });
  const worker = join(target, "server.mjs");
  let graph;
  try {
    const result = await esbuild.build({
      absWorkingDir: full, entryPoints: ["server.mjs"], outfile: worker,
      platform: "node", format: "esm", target: "node24", bundle: true, treeShaking: true,
      nodePaths: [resolve(full, "vendor/agent-langgraph-ts/node_modules")],
      legalComments: "eof", minifyWhitespace: true, metafile: true, logLevel: "warning",
      plugins: [pinnedOnly],
    });
    require(!result.warnings.length && Object.keys(result.metafile.outputs).length === 1, "Unexpected graph build");
    graph = Object.values(result.metafile.outputs)[0];
  } finally {
    esbuild.stop();
  }
  for (const out of graph.imports) {
    require(out.external && isBuiltin(out.path) && out.kind === "import-statement"
      && !/child_process|cluster|node:vm|node:module/.test(out.path), "Unexpected external import " + out.path);
  }
  const inputs = Object.keys(graph.inputs);
  for (const needed of ["vendor/agent-langgraph-ts/src/run.ts", "vendor/shared/model-providers.ts",
    "vendor/agent-langgraph-ts/node_modules/@langchain/langgraph/dist/graph/state.js"]) {
    require(graph.inputs[needed]?.bytesInOutput > 0, "Required upstream module missing");
  }
  const source = read(worker);
  require(!source.includes("node:child_process") && !source.includes("node_modules/@anthropic-ai/sdk")
    && !source.includes(full) && !source.includes(full.replaceAll("\\", "/")), "Unexpected runtime reference");
  for (const path of ["launch.mjs", "pairing.mjs", "config.mjs", "START.md", "NOTICE.md",
    "upstream.lock.json", "vendor/LICENSE"]) {
    mkdirSync(dirname(join(target, path)), { recursive: true });
    copyFileSync(join(full, path), join(target, path));
  }
  const index = JSON.parse(read(join(full, "ENGINE.json")));
  const used = new Map(), sections = [
    "OpenBot   Copyright (c) 2026 CopilotKit   MIT   vendor/LICENSE",
    "This distribution includes code from the following npm packages.",
  ];
  for (const path of inputs.sort()) {
    const module = /^(.*\/node_modules\/(?:@[^/]+\/)?[^/]+)\//.exec(path)?.[1];
    if (!module || used.has(module)) continue;
    const data = JSON.parse(read(join(full, module, "package.json")));
    const dep = index.dependencies.find(row => row.name === data.name && row.version === data.version);
    require(dep && dep.paths.length, "Missing bundled dependency license");
    sections.push("\n============ " + dep.name + "@" + dep.version + "   " + dep.license + " ============");
    for (const license of dep.paths) {
      require(resolve(full, license).startsWith(full + sep) && lstatSync(join(full, license)).isFile(),
        "Unexpected notice path");
      sections.push("\n" + read(join(full, license)).trimEnd());
    }
    used.set(module, { ...dep, paths: ["THIRD-PARTY-NOTICES.txt"] });
  }
  const compilerNotice = readdirSync(mod).find(f => /^license/i.test(f));
  require(compilerNotice, "Compiler notice");
  sections.push("\n============ esbuild 0.28.2   Build tool   MIT ============", read(join(mod, compilerNotice)));
  write(join(target, "THIRD-PARTY-NOTICES.txt"), sections.join("\n") + "\n");
  const proof = {
    ...index, dependencies: Array.from(used.values()), compiler: "esbuild " + esbuild.version,
    compilerLock: HASH, components: inputs.length, workerSha256: sha(readFileSync(worker)),
    builtinImports: [...new Set(graph.imports.map(x => x.path))].sort(), externalPackages: [],
  };
  write(join(target, "ENGINE.json"), JSON.stringify(proof, null, 2) + "\n");
  console.log("MOMO_SINGLE_FILE", proof.workerSha256, inputs.length, "inputs", used.size, "npm package paths");
}
