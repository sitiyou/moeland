import init, { Moeland, references } from "./pkg/moeland_web.js";

const byId = id => document.getElementById(id);
const canvas = document.querySelector("canvas");
const status = byId("status");
const open = byId("open");
const folder = byId("folder");
let viewer;

function report(error) {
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
  byId("zoom").textContent = Math.round(viewer.zoom * 100) + "%";
}

function resize() {
  const { clientWidth: width, clientHeight: height } = canvas;
  if (!width || !height) return;
  canvas.width = width;
  canvas.height = height;
  if (viewer) {
    viewer.resize(width, height);
    draw();
  }
}

new ResizeObserver(() => {
  try { resize(); } catch (error) { report(error); }
}).observe(canvas);

async function load(files) {
  const manifests = files.filter(f => f.name.endsWith(".model3.json"));
  if (manifests.length !== 1) throw Error("请选择只含一份 .model3.json 的模型目录");
  const manifest = manifests[0];
  const root = manifest.webkitRelativePath.slice(0, -manifest.name.length);
  const index = new Map(files.map(f => [f.webkitRelativePath, f]));
  const names = references(new Uint8Array(await manifest.arrayBuffer()));
  const [moc, ...textures] = await Promise.all(names.map(async name => {
    const file = index.get(root + name);
    if (!file) throw Error("缺少文件 " + name);
    return new Uint8Array(await file.arrayBuffer());
  }));

  viewer?.free();
  viewer = undefined;
  byId("tools").hidden = true;
  byId("welcome").hidden = false;
  viewer = await Moeland.create(canvas, moc, textures, true);
  resize();
  byId("welcome").hidden = true;
  byId("tools").hidden = false;
  status.textContent = manifest.name.replace(/\.model3\.json$/, "");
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

bind(byId("less"), "click", () => viewer.scroll(false));
bind(byId("more"), "click", () => viewer.scroll(true));
bind(byId("menu"), "click", () => viewer.menu(canvas.width - 224, canvas.height - 218));
bind(canvas, "contextmenu", e => viewer.menu(e.offsetX, e.offsetY));
bind(canvas, "wheel", e => e.deltaY !== 0 && viewer.scroll(e.deltaY < 0));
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
