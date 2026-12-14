import init from "./pkg/moeland_web.js";
import { modelHost, observeViewport } from "./host.js";

const byId = id => document.getElementById(id);
const canvas = document.querySelector("canvas");
const host = modelHost(canvas, true);
const status = byId("status");
const open = byId("open");
const folder = byId("folder");
let viewer;

let pending = 0;
let previous;
let visible = true;
const retry = byId("retry");

function stop() {
  cancelAnimationFrame(pending);
  pending = 0;
  previous = undefined;
}

function wake() {
  if (!viewer || document.hidden || !visible || !viewer.needsTick) {
    stop();
    return;
  }
  if (!pending) pending = requestAnimationFrame(tick);
}

function tick(now) {
  pending = 0;
  try {
    viewer.checkDevice();
    const dt = previous === undefined ? 0 : (now - previous) / 1000;
    previous = now;
    if (viewer.advance(dt)) viewer.draw();
    inspect(now);
    if (motionSelected) syncChoices();
    wake();
  } catch (error) { report(error); }
}

document.addEventListener("visibilitychange", wake);

new IntersectionObserver(([entry]) => { visible = entry.isIntersecting; wake(); }).observe(canvas);

function report(error) {
  if (error.name === "AbortError") return;
  if (/GPU device lost|recreate surface/.test(error.message)) {
    stop();
    retry.hidden = false;
  }
  status.className = "error";
  status.textContent = String(error);
  console.error(error);
}

function draw() {
  viewer.draw();
  const current = viewer;
  requestAnimationFrame(() => {
    if (current === viewer) {
      try { current.checkDevice(); } catch (error) { report(error); }
    }
  });
  byId("pause").textContent = viewer.paused ? "继续" : "暂停";
  wake();
  byId("zoom").textContent = Math.round(viewer.zoom * 100) + "%";
}

function resize() {
  const { clientWidth: width, clientHeight: height } = canvas;
  if (!width || !height) return;
  if (!viewer) {
    canvas.width = width;
    canvas.height = height;
  } else {
    viewer.resize(width, height, devicePixelRatio);
    draw();
  }
}

observeViewport(canvas, () => {
  try { resize(); } catch (error) { report(error); }
});

async function load(files) {
  status.className = "";
  status.textContent = "正在加载模型…";
  try {
    if (!files) { stop(); viewer = undefined; }
    const result = await (files ? host.load(files) : host.recover());
    stop();
    viewer = result.player;
    clearTimeout(hoverTimer);
    setupPanel();
    resize();
    byId("welcome").hidden = true;
    byId("tools").hidden = false;
    retry.hidden = true;
    status.textContent = result.name;
  } catch (error) { report(error); }
}

retry.onclick = () => load();
open.onclick = () => folder.click();
folder.onchange = () => {
  const files = [...folder.files];
  folder.value = "";
  load(files);
};
window.addEventListener("pagehide", e => { clearTimeout(hoverTimer); stop(); if (!e.persisted) host.dispose(); });
window.addEventListener("pageshow", wake);

function bind(element, type, handler) {
  element.addEventListener(type, event => {
    if (!viewer) return;
    event.preventDefault();
    try {
      if (handler(event) !== false) draw();
    } catch (error) { report(error); }
  });
}

bind(byId("pause"), "click", () => { viewer.paused = !viewer.paused; });
bind(byId("less"), "click", () => viewer.scroll(false));
bind(byId("more"), "click", () => viewer.scroll(true));
bind(byId("menu"), "click", () => viewer.menu(canvas.clientWidth - 224, canvas.clientHeight - 254));
bind(canvas, "contextmenu", e => viewer.menu(e.offsetX, e.offsetY));
bind(canvas, "wheel", e => e.deltaY !== 0 && viewer.scroll(e.deltaY < 0));

// Listen on the whole stage so the panel and canvas menu keep gaze alive.
// Leave native scrolling, selection and button handling to the panel.
function gaze(x, y) {
  if (!viewer) return;
  try {
    viewer.lookAt(x, y);
    wake();
  } catch (error) { report(error); }
}

const stage = byId("stage");
stage.addEventListener("pointerleave", () => gaze(0, 0));
stage.addEventListener("pointermove", e => {
  if (!viewer) return;
  const rect = canvas.getBoundingClientRect();
  if (!rect.width || !rect.height) return;
  const unit = v => Math.max(-1, Math.min(1, v));
  gaze(unit(2 * (e.clientX - rect.left) / rect.width - 1),
       unit(1 - 2 * (e.clientY - rect.top) / rect.height));
});

for (const type of ["pointermove", "pointerdown", "pointerup"]) {
  bind(canvas, type, e => {
    if (!viewer.menuOpen || (e.button !== 0 && type !== "pointermove")) return false;
    if (type === "pointerdown") canvas.setPointerCapture(e.pointerId);
    viewer.pointer(e.offsetX, e.offsetY, type === "pointermove" ? undefined : type === "pointerdown");
  });
}

try {
  if (!navigator.gpu || !await navigator.gpu.requestAdapter()) {
    throw Error("当前浏览器无法使用 WebGPU，请检查硬件加速及安全上下文。");
  }
  await init();
  status.textContent = "滚轮缩放 · 右键打开菜单";
  open.disabled = false;
} catch (error) { report(error); }

let sampledAt = -Infinity;
function inspect(now = Infinity) {
  if (!viewer || byId("panel").hidden || !byId("inspect").closest("details").open ||
      now - sampledAt < 100) return;
  sampledAt = performance.now();
  const p = viewer.parameters().find(p => p.id === byId("inspect").value);
  if (!p) return;
  const { tracking, motion, expression, physics } = p.layers;
  byId("layers").replaceChildren(...[
    ["默认", p.default], ["视线与自动", tracking], ["动作", motion],
    ["表情与衣装", expression], ["物理", physics], ["最终", p.value],
  ].map(([label, value]) => {
    const line = document.createElement("div");
    const number = document.createElement("b");
    number.textContent = value.toFixed(4);
    line.append(label, number);
    return line;
  }));
}

let hoverTimer;
let selectedIds;
let choices = [];
let motionSelected = false;
function syncChoices() {
  if (byId("panel").hidden || !choices.length) return;
  const ids = viewer.selected;
  if (selectedIds && ids.length === selectedIds.length && ids.every((v, i) => v === selectedIds[i])) return;
  selectedIds = ids;
  motionSelected = false;
  for (const button of choices) {
    const active = ids.includes(button.value);
    button.setAttribute("aria-pressed", String(active));
    if (active && button.dataset.kind === "motion") motionSelected = true;
  }
}

function cancelPreview() {
  clearTimeout(hoverTimer);
  try {
    if (viewer?.preview()) draw();
  } catch (error) { report(error); }
}

function setupPanel() {
  const commands = viewer.commands();
  const container = byId("commands");
  const tabs = document.createElement("div");
  tabs.className = "categories";
  container.replaceChildren(tabs);
  selectedIds = undefined;
  choices = [];
  function button(text, action) {
    const b = document.createElement("button");
    b.textContent = text;
    b.onclick = () => {
      clearTimeout(hoverTimer);
      try { action(); } catch (error) { report(error); }
    };
    return b;
  }
  for (const [kind, title] of [["expression","表情"], ["motion","动作"], ["outfit","衣装"]]) {
    const list = commands.filter(c => c.kind === kind);
    if (!list.length) continue;
    const group = document.createElement("div");
    const tab = button(title, () => {
      cancelPreview();
      for (const t of tabs.children) t.setAttribute("aria-pressed", String(t === tab));
      for (const g of container.querySelectorAll(".choice-group")) g.hidden = g !== group;
    });
    group.hidden = !!tabs.childElementCount;
    group.className = "choice-group";
    tab.setAttribute("aria-pressed", String(!group.hidden));
    tabs.append(tab);
    const reset = button("恢复默认", () => {
      viewer.clearChoice(kind);
      draw();
      syncChoices();
      inspect();
    });
    const hint = document.createElement("div");
    hint.className = "choice-hint";
    hint.append("悬停预览 · 点击应用", reset);
    const grid = document.createElement("div");
    grid.className = "choice-grid";
    for (const command of list) {
      const item = button(command.label + (command.looping ? " ↻" : ""), () => {
        viewer.choose(command.id);
        draw();
        syncChoices();
        inspect();
      });
      item.value = command.id;
      item.dataset.kind = kind;
      item.title = command.label;
      item.onpointerenter = e => {
        if (e.pointerType === "touch" || e.buttons) return;
        clearTimeout(hoverTimer);
        hoverTimer = setTimeout(() => {
          try {
            if (item.matches(":hover") && viewer.preview(command.id)) draw();
          } catch (error) { report(error); }
        }, 180);
      };
      item.onpointerleave = cancelPreview;
      choices.push(item);
      grid.append(item);
    }
    group.append(hint, grid);
    container.append(group);
  }
  if (!commands.length) container.textContent = "模型没有动作、表情或衣装";
  syncChoices();
  const warnings = viewer.warnings();
  byId("warnings").hidden = !warnings.length;
  byId("warnings").querySelector("small").textContent = warnings.join("\n");
  byId("inspect").replaceChildren(...viewer.parameters().map(p => new Option(p.id, p.id)));
  byId("studio").hidden = false;
  inspect();
}
byId("inspect").onchange = () => inspect();
byId("inspect").closest("details").ontoggle = () => inspect();
byId("studio").onclick = () => {
  const panel = byId("panel");
  panel.hidden = !panel.hidden;
  if (panel.hidden) cancelPreview();
  else syncChoices();
  byId("studio").setAttribute("aria-expanded", String(!panel.hidden));
  inspect();
};
