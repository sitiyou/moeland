// Minimal DOM-only host. No animation loop or egui menu.
import init from "./pkg/moeland_web.js";
import { modelHost, observeViewport } from "./host.js";

const $ = id => document.getElementById(id);
const canvas = document.querySelector("canvas");
const host = modelHost(canvas, false);
const select = $("parameter");
const slider = $("slider");
let player;
let params = [];

function report(error) {
  if (error.name === "AbortError") return;
  if (/GPU device lost|recreate surface/.test(error.message)) $("retry").hidden = false;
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
  $("limits").textContent = param ? [param.min, param.max].join("  →  ") : "No matches";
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

async function load(files) {
  $("status").className = "";
  $("status").textContent = "Loading…";
  try {
    if (!files) player = undefined;
    const result = await (files ? host.load(files) : host.recover());
    const { name } = result;
    player = result.player;
    $("retry").hidden = true;
    $("filter").value = "";
    player.resize(canvas.clientWidth, canvas.clientHeight, devicePixelRatio);
    params = player.parameters();
    $("filter").disabled = select.disabled = false;
    filter();
    render();
    $("welcome").hidden = true;
    $("status").textContent = name + " · " + params.length + (params.length === 1 ? " parameter" : " parameters");
  } catch (error) { report(error); }

}

observeViewport(canvas, () => {
  if (!player || !canvas.clientWidth || !canvas.clientHeight) return;
  try { player.resize(canvas.clientWidth, canvas.clientHeight, devicePixelRatio); render(); }
  catch (error) { report(error); }
});

$("open").onclick = () => $("folder").click();
$("folder").onchange = () => {
  const files = [...$("folder").files];
  $("folder").value = "";
  load(files);
};
$("retry").onclick = () => load();
window.addEventListener("pagehide", e => { if (!e.persisted) host.dispose(); });
$("filter").oninput = filter;
select.onchange = showParameter;
slider.oninput = () => update(false);
$("reset").onclick = () => update(true);

try {
  if (!navigator.gpu || !await navigator.gpu.requestAdapter()) throw Error("WebGPU is unavailable. Use HTTPS or localhost and check hardware acceleration.");
  await init();
  $("open").disabled = false;
  $("status").textContent = "Manual preview · Files stay on this device";
} catch (error) { report(error); }
