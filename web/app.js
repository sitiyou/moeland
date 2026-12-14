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
window.addEventListener("pagehide", e => { stop(); if (!e.persisted) host.dispose(); });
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
function gaze(x, y) {
  viewer.lookAt(x, y);
  wake();
  return false;
}

bind(canvas, "pointerleave", () => gaze(0, 0));
for (const type of ["pointermove", "pointerdown", "pointerup"]) {
  bind(canvas, type, e => {
    if (!viewer.menuOpen && type === "pointermove") {
      const rect = canvas.getBoundingClientRect();
      const unit = v => Math.max(-1, Math.min(1, v));
      return gaze(unit(2 * e.offsetX / rect.width - 1), unit(1 - 2 * e.offsetY / rect.height));
    }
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
