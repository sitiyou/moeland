import init, { Moeland } from "./pkg/moeland_web.js";
import { readModel } from "./assets.js";

const byId = id => document.getElementById(id);
const canvas = document.querySelector("canvas");
const status = byId("status");
const open = byId("open");
const folder = byId("folder");
let viewer;

let pending = 0;
let previous;

function stop() {
  cancelAnimationFrame(pending);
  pending = 0;
  previous = undefined;
}

function wake() {
  if (!viewer || document.hidden || !viewer.needsTick) {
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

function report(error) {
  stop();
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
    viewer.resize(width, height);
    draw();
  }
}

new ResizeObserver(() => {
  try { resize(); } catch (error) { report(error); }
}).observe(canvas);

async function load(files) {
  const { name, moc, textures } = await readModel(files);
  stop();
  viewer?.free();
  viewer = undefined;
  byId("tools").hidden = true;
  byId("welcome").hidden = false;
  viewer = await Moeland.create(canvas, moc, textures, true);
  resize();
  byId("welcome").hidden = true;
  byId("tools").hidden = false;
  status.textContent = name;
}

open.onclick = () => folder.click();
folder.onchange = async () => {
  open.disabled = true;
  status.className = "";
  status.textContent = "正在加载模型…";
  try { await load([...folder.files]); }
  catch (error) { report(error); }
  finally { open.disabled = false; folder.value = ""; }
};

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
bind(byId("menu"), "click", () => viewer.menu(canvas.width - 224, canvas.height - 254));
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
