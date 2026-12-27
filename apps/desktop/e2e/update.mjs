// An update on a slow line, the whole way: only for a machine nobody uses, because at the end the
// live version really is installed. The build under test (`cargo build -p yozma-desktop`) is told
// that the live installer is newer than itself. Its signature is the real one.
//
// 1. The installer comes over 5 and a half minutes. Copies up to 0.5.4 gave up after 5.
// 2. Yozma is stopped before it is installed, and started again: nothing is downloaded twice.
// 3. A version no longer wanted is replaced after a short break, with nobody asking and nothing to see.
//
// On a Mac the update takes seconds, and what matters is that the app replaces itself where it lies:
//     node update.mjs /Applications/Yozma.app   (a debug bundle, signed with a certificate)
import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";

if (!process.env.CI) throw new Error("This installs Yozma over whatever is there. It is for a test machine.");

const PORT = 8799;
const MAC = process.platform === "darwin";
const DOWNLOAD_SECONDS = MAC ? 8 : 330;
const STEP_MS = 250;
const bundle = process.argv[2];
const built = MAC ? join(bundle, "Contents/MacOS/Yozma") : join(import.meta.dirname, "../../../target/debug/yozma-desktop.exe");
const installed = MAC ? bundle : join(process.env.LOCALAPPDATA, "Yozma", "Yozma.exe");
const data = join(mkdtempSync(join(tmpdir(), "yozma-update-")), "data");
const kept = join(data, "update", "package");
mkdirSync(data, { recursive: true });

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const sha = (bytes) => createHash("sha256").update(bytes).digest("hex");
const told = (...command) => spawnSync(command[0], command.slice(1), { encoding: "utf8" }).stdout.trim();
const version = (app) =>
  MAC ? told("defaults", "read", join(app, "Contents/Info.plist"), "CFBundleShortVersionString") : told("powershell", "-NoProfile", "-Command", `(Get-Item '${app}').VersionInfo.ProductVersion`);
const isLive = () => existsSync(installed) && version(installed).startsWith(live.version);
/** What stands on the screen with a title: Yozma's own window is closed and its bar is always there, so anything else is the installer's. */
const windows = () =>
  MAC ? "" : told("powershell", "-NoProfile", "-Command", "(Get-Process | Where-Object { $_.MainWindowTitle -match 'Yozma' -and $_.MainWindowTitle -ne 'Yozma Bar' }).MainWindowTitle -join '; '");
async function until(what, seconds, done) {
  const from = Date.now();
  while (!done()) {
    if (Date.now() - from > seconds * 1000) throw new Error(`${what}: not within ${seconds} s`);
    await sleep(500);
  }
  const took = Math.round((Date.now() - from) / 1000);
  console.log(`ok  ${what} (${took} s)`);
  return took;
}
const must = (what, ok) => {
  if (!ok) throw new Error(what);
  console.log(`ok  ${what}`);
};

const live = await (await fetch("https://yozma.app/updates/latest.json")).json();
const { url, signature } = live.platforms[MAC ? "darwin-aarch64" : "windows-x86_64"];
const installer = Buffer.from(await (await fetch(url)).arrayBuffer());
console.log(`the live version is ${live.version}, ${Math.round(installer.length / 1e6)} MB`);

const downloads = [];
const server = createServer(async (request, response) => {
  if (request.url === "/latest.json") {
    response.setHeader("content-type", "application/json");
    response.end(JSON.stringify({ ...live, platforms: { [MAC ? "darwin-aarch64" : "windows-x86_64"]: { signature, url: `http://127.0.0.1:${PORT}/setup.exe` } } }));
    return;
  }
  const from = Date.now();
  const download = { seconds: null };
  downloads.push(download);
  response.setHeader("content-length", installer.length);
  const step = Math.ceil(installer.length / ((DOWNLOAD_SECONDS * 1000) / STEP_MS));
  for (let at = 0; at < installer.length && !response.destroyed; at += step) {
    // By the clock, so that late timers do not add up.
    await sleep(Math.max(0, from + (at / step) * STEP_MS - Date.now()));
    response.write(installer.subarray(at, at + step));
    // Yozma hangs up as soon as it has the last byte, so the time is taken here and not after the end.
    if (at + step >= installer.length && !response.destroyed) download.seconds = Math.round((Date.now() - from) / 1000);
  }
  response.end();
});
await new Promise((resolve) => server.listen(PORT, "127.0.0.1", resolve));

let app;
const start = () => {
  app = spawn(built, [], {
    env: { ...process.env, YOZMA_DATA_DIR: data, YOZMA_STT: "fake:salom", YOZMA_UPDATE_URL: `http://127.0.0.1:${PORT}/latest.json`, YOZMA_UPDATE_REQUIRED: "1" },
    stdio: "ignore",
  });
};
const stop = async () => {
  app.kill();
  await until("Yozma stopped", 20, () => app.exitCode !== null || app.signalCode !== null);
};

let failed = false;
try {
  // The first start makes the database. Someone who is past the setup has no Hub open.
  start();
  await until("the database is there", 60, () => existsSync(join(data, "yozma.db")));
  await sleep(5000);
  await stop();
  const db = new DatabaseSync(join(data, "yozma.db"));
  db.prepare("INSERT INTO setting (key, value) VALUES ('onboarded', 'true') ON CONFLICT (key) DO UPDATE SET value = 'true'").run();
  db.close();
  must("nothing was downloaded yet", downloads.length === 0);

  start();
  await until("the slow download is whole and kept", DOWNLOAD_SECONDS + 120, () => existsSync(kept));
  if (!MAC) must("it took longer than the 300 s it used to be given", downloads[0].seconds > 300);
  must("what was kept is the installer itself", sha(readFileSync(kept)) === sha(installer));
  must("it is not installed before a break", !isLive());
  await stop();

  start();
  const seen = new Set();
  await until("the live version is installed by itself", 240, () => (seen.add(windows()), isLive()));
  seen.delete("");
  must(`and no window came up for it${seen.size ? `: ${[...seen].join(", ")}` : ""}`, seen.size === 0);
  await until("the old one is gone", 30, () => app.exitCode !== null);
  must("and it was downloaded once", downloads.length === 1);
} catch (error) {
  failed = true;
  console.log(`FAIL ${error.message}`);
  console.log(`downloads: ${JSON.stringify(downloads)}`);
} finally {
  const logs = join(data, "logs");
  for (const name of existsSync(logs) ? readdirSync(logs) : []) {
    const lines = readFileSync(join(logs, name), "utf8").split("\n").filter((line) => /update|newer version|panic/i.test(line));
    console.log(`--- ${name}\n${lines.join("\n")}`);
  }
  if (app?.exitCode === null) app.kill();
  server.close();
}
process.exit(failed ? 1 : 0);
