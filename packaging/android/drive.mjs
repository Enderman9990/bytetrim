// Drives the debug app on an emulator through its web view: add a picture and a
// PDF, shrink them, read the hidden details, and save one with Android's picker.
import { execFileSync } from "node:child_process";
import fs from "node:fs";

const APP = "io.github.enderman9990.bytetrim";
const adb = (...args) => execFileSync("adb", args, { maxBuffer: 1 << 26 });
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const shot = (name) => fs.writeFileSync(`shots/${name}.png`, adb("exec-out", "screencap", "-p"));
fs.mkdirSync("shots", { recursive: true });

adb("shell", "am", "start", "-W", "-n", `${APP}/.MainActivity`);
await wait(8000);
const pid = String(adb("shell", "pidof", APP)).trim();
adb("forward", "tcp:9333", `localabstract:webview_devtools_remote_${pid}`);
const page = (await (await fetch("http://127.0.0.1:9333/json")).json()).find((p) => p.type === "page");
const ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
let id = 0;
const waiting = new Map();
ws.onmessage = (e) => {
  const m = JSON.parse(e.data);
  waiting.get(m.id)?.(m);
};
const js = async (expression) => {
  const reply = await new Promise((r) => {
    waiting.set(++id, r);
    ws.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, awaitPromise: true, returnByValue: true } }));
  });
  if (reply.result.exceptionDetails) throw new Error(JSON.stringify(reply.result.exceptionDetails));
  return reply.result.result.value;
};
const text = () => js("document.body.innerText");
const click = (label) => js(`[...document.querySelectorAll('button')].find(b => b.innerText.trim() === ${JSON.stringify(label)}).click()`);
const until = async (check, what) => {
  for (let i = 0; i < 60; i++) {
    if (check(await text())) return;
    await wait(1000);
  }
  shot("failed");
  throw new Error(`Timed out waiting for ${what}:\n${await text()}`);
};

shot("1-start");
// A noisy picture, so there is something to shrink, and a one-page PDF with an author.
await js(`(async () => {
  const c = document.createElement("canvas"); c.width = c.height = 2200;
  const g = c.getContext("2d"), d = g.createImageData(2200, 2200);
  for (let i = 0; i < d.data.length; i++) d.data[i] = i % 4 === 3 ? 255 : Math.random() * 256;
  g.putImageData(d, 0, 0);
  const png = await new Promise(r => c.toBlob(r, "image/png"));
  const objects = ["<</Type/Catalog/Pages 2 0 R>>", "<</Type/Pages/Kids[3 0 R]/Count 1>>", "<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]>>", "<</Author(Test Person)>>"];
  let pdf = "%PDF-1.4\\n"; const at = [];
  objects.forEach((o, n) => { at.push(pdf.length); pdf += (n + 1) + " 0 obj\\n" + o + "\\nendobj\\n"; });
  const xref = pdf.length;
  pdf += "xref\\n0 5\\n0000000000 65535 f \\n" + at.map(a => String(a).padStart(10, "0") + " 00000 n \\n").join("") + "trailer\\n<</Size 5/Root 1 0 R/Info 4 0 R>>\\nstartxref\\n" + xref + "\\n%%EOF";
  const files = new DataTransfer();
  files.items.add(new File([png], "noise.png", { type: "image/png" }));
  files.items.add(new File([pdf], "letter.pdf", { type: "application/pdf" }));
  const input = document.querySelector("input[type=file]");
  input.files = files.files;
  input.dispatchEvent(new Event("change", { bubbles: true }));
})()`);
await until((t) => t.includes("noise.png") && t.includes("letter.pdf") && !t.includes("Working"), "both files");
await click("9.5 MB");
await click("Shrink");
await until((t) => (t.match(/→/g) || []).length === 2, "both results");
const after = await text();
console.log(after);
const [, before, now] = after.match(/noise\.png\s+([\d.]+) MB → ([\d.]+) MB/) ?? [];
if (!(Number(before) > 9.5 && Number(now) <= 9.5)) throw new Error(`The picture did not shrink under 9.5 MB: ${before} -> ${now}`);
shot("2-shrunk");
await js(`[...document.querySelectorAll('button')].filter(b => b.innerText.includes("hidden") && b.closest("li"))[1].click()`);
await until((t) => t.includes("Test Person") && t.includes("In the cleaned copy"), "the PDF's author");
shot("3-hidden");
await js(`document.querySelector('[aria-label=Close]').click()`);

await click("Save");
await wait(5000);
shot("4-picker");
adb("shell", "uiautomator", "dump", "/sdcard/ui.xml");
const ui = String(adb("shell", "cat", "/sdcard/ui.xml"));
const button = ui.match(/text="(?:SAVE|Save)"[^>]*bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"/);
if (!button) throw new Error("No Save button in the system picker");
const [x1, y1, x2, y2] = button.slice(1).map(Number);
adb("shell", "input", "tap", String((x1 + x2) / 2), String((y1 + y2) / 2));
await until((t) => t.includes("Saved"), "the saved message");
shot("5-saved");
const saved = String(adb("shell", "ls", "-l", "/sdcard/Download"));
console.log(saved);
if (!/noise_trimmed\S*/.test(saved)) throw new Error("The saved file is not in Downloads");
console.log("Android check passed");
process.exit(0);
