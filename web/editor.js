// Minimal DOM-only host. No animation loop or egui menu.
import init, { Moeland } from "./pkg/moeland_web.js";
import { readModel } from "./assets.js";

const $ = id => document.getElementById(id);
const canvas = document.querySelector("canvas");
const select = $("parameter");
const slider = $("slider");
let player;
let params = [];

function report(error) {
  $("status").className = "error";
  $("status").textContent = String(error);
  console.error(error);
}

function render() {
  player.draw();
  const current = player;
  requestAnimationFrame(() => {
    try { if (current === player) current.checkDevice(); }
    catch (error) { report(error); }
  });
}

function showParameter() {
  const param = params.find(p => p.id === select.value);
  slider.disabled = !param || param.max === param.min;
  $("reset").disabled = !param;
  $("limits").textContent = param ? [param.min, param.max].join("  →  ") : "没有匹配项";
  $("value").value = param ? param.value.toFixed(2) : "—";
  if (!param) return;
  slider.min = param.min;
  slider.max = param.max;
  slider.value = param.value;
}

function filter() {
  const query = $("filter").value.toLowerCase().trim();
  const matches = params.filter(p => p.id.toLowerCase().includes(query));
  select.replaceChildren(...matches.map(p => new Option(p.id, p.id)));
  select.selectedIndex = matches.length ? 0 : -1;
  showParameter();
}

function update(reset) {
  try {
    if (reset) player.resetParameter(select.value);
    else player.setParameter(select.value, slider.valueAsNumber);
    params = player.parameters();
    showParameter();
    render();
  } catch (error) { report(error); }
}

async function load() {
  $("open").disabled = true;
  $("status").className = "";
  $("status").textContent = "加载中…";
  try {
    const { name, moc, textures } = await readModel([...$("folder").files]);
    player?.free();
    player = undefined;
    params = [];
    $("filter").value = "";
    $("filter").disabled = select.disabled = true;
    filter();
    $("welcome").hidden = false;
    player = await Moeland.create(canvas, moc, textures, false);
    player.resize(canvas.clientWidth, canvas.clientHeight);
    params = player.parameters();
    $("filter").disabled = select.disabled = false;
    filter();
    render();
    $("welcome").hidden = true;
    $("status").textContent = name + " · " + params.length + " 项参数";
  } catch (error) { report(error); }
  finally { $("folder").value = ""; $("open").disabled = false; }
}

new ResizeObserver(() => {
  if (!player || !canvas.clientWidth || !canvas.clientHeight) return;
  try { player.resize(canvas.clientWidth, canvas.clientHeight); render(); }
  catch (error) { report(error); }
}).observe(canvas);

$("open").onclick = () => $("folder").click();
$("folder").onchange = load;
$("filter").oninput = filter;
select.onchange = showParameter;
slider.oninput = () => update(false);
$("reset").onclick = () => update(true);

try {
  if (!navigator.gpu || !await navigator.gpu.requestAdapter()) throw Error("浏览器无法使用 WebGPU");
  await init();
  $("open").disabled = false;
  $("status").textContent = "手动预览 · 模型仅在本机读取";
} catch (error) { report(error); }
