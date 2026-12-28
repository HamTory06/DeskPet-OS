import { createInterface } from "node:readline/promises";
import { stdin, stdout } from "node:process";
import { check } from "./config.mjs";
import { ensureToken, loadProfile, saveProfile, userFiles } from "./pairing.mjs";

const language = new Intl.Locale(new Intl.DateTimeFormat().resolvedOptions().locale).language;
const labels = {
  ko: ["로컬 모델 서버 번호를 선택하세요 [1] ", "서버에 불러온 모델 ID를 입력하세요. 키를 입력하지 마세요. ",
    "모모의 OpenBot 연결 코드입니다. 다른 사람에게 공유하지 마세요.", "Enter를 누르거나 30초 후 화면에서 지워집니다.",
    "이 창을 열어 두세요. Ctrl+C로 종료합니다.", "시작할 수 없습니다. 전용 터미널과 로컬 모델 설정을 확인하세요."],
  en: ["Choose a local model server [1] ", "Loaded model ID only. Do not enter a key. ",
    "Momo pairing code. Keep this private.", "Press Enter to hide. This screen closes after 30 seconds.",
    "Keep this window open. Press Ctrl+C to stop.", "Cannot start. Check the terminal and local model settings."],
  ja: ["ローカルサーバーを選択してください [1] ", "読み込み済みのモデル ID のみ。キーは入力しないでください。 ",
    "モモの接続コードです。他の人に共有しないでください。", "Enter を押すか 30 秒後に表示を消します。",
    "この画面を開いたままにしてください。Ctrl+C で終了します。", "端末とローカルモデルの設定を確認してください。"],
  zh: ["请选择本地模型服务器 [1] ", "仅输入已加载的模型 ID。不要输入密钥。 ",
    "莫莫配对码，请勿分享。", "按 Enter 隐藏，或等待 30 秒自动隐藏。",
    "请保持此窗口开启。按 Ctrl+C 停止。", "无法启动，请检查终端和本地模型设置。"],
};
const words = labels[language] ?? labels.en;

async function displayCode(rl, code) {
  const end = new AbortController();
  const interrupt = () => end.abort();
  rl.on("SIGINT", interrupt);
  const timer = setTimeout(interrupt, 30000);
  try {
    stdout.write("\x1b[?1049h\x1b[2J\x1b[H" + words[2] + "\n\n" + code + "\n\n");
    await rl.question(words[3], { signal: end.signal }).catch(() => {});
  } finally {
    stdout.write("\x1b[2J\x1b[H\x1b[?1049l");
    clearTimeout(timer);
    rl.off("SIGINT", interrupt);
  }
}

async function launch() {
  const mode = process.argv[2] || "start";
  check(process.argv.length <= 3 && ["start", "setup", "code"].includes(mode));
  check(stdin.isTTY === true && stdout.isTTY === true && process.stderr.isTTY === true);
  const { file, prefs } = userFiles(process.env);
  const rl = createInterface({ input: stdin, output: stdout, terminal: true });
  try {
    if (mode === "code") {
      await displayCode(rl, ensureToken(file).value);
      return;
    }
    let chosen = mode === "setup" ? undefined : loadProfile(prefs);
    if (!chosen) {
      stdout.write("DeskPet OpenBot\n  1  LM Studio (1234)\n  2  llama.cpp (8080)\n  3  Ollama (11434)\n");
      const option = (await rl.question(words[0])).trim() || "1";
      check(["1", "2", "3"].includes(option));
      const model = (await rl.question(words[1])).trim();
      const base = "http://127.0.0.1:" + [1234, 8080, 11434][Number(option) - 1] + "/v1";
      chosen = saveProfile(prefs, { model, base });
    }
    const pair = ensureToken(file);
    if (pair.created) await displayCode(rl, pair.value);
    process.env.DESKPET_OPENBOT_BASE_URL = chosen.base;
    process.env.DESKPET_OPENBOT_MODEL = chosen.model;
    process.env.DESKPET_OPENBOT_TOKEN_FILE = file;
  } finally {
    rl.close();
  }
  process.argv.length = 2;
  stdout.write(words[4] + "\n");
  await import("./server.mjs");
}

launch().catch(() => {
  process.stderr.write(words[5] + "\n");
  process.exitCode = 1;
});
