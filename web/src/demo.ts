// Demo page: pick a bundle from dist/, run it on a synthetic image.
// Serve the repo root (python3 -m http.server) and open /web/.

import { NotGrantedError, Plugin, parseManifest } from "./host.js";
import { type Pattern, render } from "./synth.js";

const PLUGINS = ["grayscale", "invert", "sepia", "boxblur"].flatMap((n) => [n, `${n}-as`]);

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const pluginSel = $<HTMLSelectElement>("plugin");
const patternSel = $<HTMLSelectElement>("pattern");
const paramsBox = $<HTMLDivElement>("params");
const status = $<HTMLPreElement>("status");
const before = $<HTMLCanvasElement>("before");
const after = $<HTMLCanvasElement>("after");

const W = 320;
const H = 200;
let current: Plugin | null = null;

for (const name of PLUGINS) pluginSel.add(new Option(name, name));

async function loadPlugin(name: string): Promise<Plugin> {
  const base = new URL(`../dist/${name}/`, location.href);
  const manifest = parseManifest(await (await fetch(new URL("plugin.toml", base))).text());
  const wasm = await (await fetch(new URL(manifest.entry, base))).arrayBuffer();
  return Plugin.load(manifest, wasm);
}

function showParams(p: Plugin) {
  paramsBox.replaceChildren();
  for (const [k, v] of Object.entries(p.manifest.params)) {
    const label = document.createElement("label");
    const input = document.createElement("input");
    input.name = k;
    input.value = String(v);
    label.append(`${k} `, input);
    paramsBox.append(label);
  }
}

function source(): ImageData {
  return new ImageData(render(patternSel.value as Pattern, W, H), W, H);
}

async function run() {
  if (!current) return;
  const img = source();
  before.getContext("2d")!.putImageData(img, 0, 0);
  const params: Record<string, string> = {};
  for (const input of paramsBox.querySelectorAll("input")) params[input.name] = input.value;
  const t = performance.now();
  try {
    await current.process(img, { params, policy: { clock: $<HTMLInputElement>("clock").checked } });
    after.getContext("2d")!.putImageData(img, 0, 0);
    status.textContent = `${current.manifest.name} ${current.manifest.version}: ${(performance.now() - t).toFixed(1)} ms`;
  } catch (e) {
    status.textContent = e instanceof NotGrantedError ? `not granted:\n  ${e.missing.join("\n  ")}` : String(e);
  }
}

async function select() {
  try {
    current = await loadPlugin(pluginSel.value);
    showParams(current);
    await run();
  } catch (e) {
    current = null;
    status.textContent = `${e}\n(did you build the plugins into dist/?)`;
  }
}

pluginSel.addEventListener("change", select);
patternSel.addEventListener("change", run);
$<HTMLButtonElement>("run").addEventListener("click", run);
select();
