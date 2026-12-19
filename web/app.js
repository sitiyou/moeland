import init from "./pkg/moeland_web.js";
import { modelHost, observeViewport } from "./host.js";

const byId = id => document.getElementById(id);
const canvas = document.querySelector("canvas");
const host = modelHost(canvas, true);
const status = byId("status");
const open = byId("open");
const folder = byId("folder");
let viewer;

const hoverDelay = 180;
const outfitSwitchDelay = 80;
const outfitLeaveDelay = 120;
let hoverTimer;
let previewedOutfit;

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
    const reaction = viewer.reaction ?? "";
    if (canvas.dataset.reaction !== reaction) canvas.dataset.reaction = reaction;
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
  byId("pause").textContent = viewer.paused ? "Resume" : "Pause";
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
  status.textContent = "Loading model…";
  try {
    if (!files) { stop(); viewer = undefined; }
    const result = await (files ? host.load(files) : host.recover());
    stop();
    viewer = result.player;
    clearHover();
    setupPanel();
    setupInteractions();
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
window.addEventListener("pagehide", e => {
  cancelPreview();
  stop();
  if (!e.persisted) host.dispose();
});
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
  if (press?.moved) return;
  try {
    viewer.lookAtPixel(e.clientX - rect.left, e.clientY - rect.top);
    wake();
  } catch (error) { report(error); }
});

let press;
for (const type of ["pointermove", "pointerdown", "pointerup", "pointercancel", "pointerleave", "lostpointercapture"]) {
  bind(canvas, type, e => {
    if (!e.isPrimary) return false;
    if (!viewer.menuOpen) {
      const x = e.offsetX, y = e.offsetY;
      if (type === "pointerdown" && e.button === 0 && viewer.contact("press", x, y)) {
        canvas.setPointerCapture(e.pointerId);
        press = { x, y, moved: false };
      } else if (type === "pointermove" && press) {
        const dx = x - press.x, dy = y - press.y;
        if (!press.moved && Math.hypot(dx, dy) <= 4) return false;
        press = { x, y, moved: true };
        viewer.contact("drag", dx, dy);
        return true;
      } else if (type === "pointermove" && !e.buttons) {
        viewer.contact("hover", x, y);
      } else if (type === "pointerup" && e.button === 0 && press) {
        if (!press.moved) viewer.contact("tap", press.x, press.y);
        viewer.contact("release", x, y);
        press = undefined;
      } else if (type === "pointercancel" || type === "lostpointercapture" || type === "pointerleave") {
        if (!press || type !== "pointerleave") {
          viewer.contact(press ? "release" : "leave", x, y);
          press = undefined;
        }
      }
      wake();
      return false;
    }
    press = undefined;
    if (!["pointermove","pointerdown","pointerup"].includes(type) ||
        (e.button !== 0 && type !== "pointermove")) return false;
    if (type === "pointerdown") canvas.setPointerCapture(e.pointerId);
    viewer.pointer(e.offsetX, e.offsetY, type === "pointermove" ? undefined : type === "pointerdown");
  });
}

try {
  if (!navigator.gpu || !await navigator.gpu.requestAdapter()) {
    throw Error("WebGPU is unavailable. Check hardware acceleration and use HTTPS or localhost.");
  }
  await init();
  status.textContent = "Scroll to zoom · Right-click for the menu";
  open.disabled = false;
} catch (error) { report(error); }

let sampledAt = -Infinity;
function inspect(now = Infinity) {
  if (!viewer || byId("panel").hidden || !byId("inspect").closest("details").open ||
      now - sampledAt < 100) return;
  sampledAt = performance.now();
  const p = viewer.parameters().find(p => p.id === byId("inspect").value);
  if (!p) return;
  const { tracking, motion, expression, interaction, physics } = p.layers;
  byId("layers").replaceChildren(...[
    ["Default", p.default], ["Gaze and idle", tracking], ["Moves", motion],
    ["Expression and outfit", expression], ["Interaction", interaction], ["Physics", physics], ["Final", p.value],
  ].map(([label, value]) => {
    const line = document.createElement("div");
    const number = document.createElement("b");
    number.textContent = value.toFixed(4);
    line.append(label, number);
    return line;
  }));
}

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

function clearHover() {
  clearTimeout(hoverTimer);
  previewedOutfit = undefined;
}

function cancelPreview() {
  clearHover();
  try {
    if (viewer?.preview()) draw();
  } catch (error) { report(error); }
}

function enterChoice(item, event) {
  if (event.pointerType === "touch" || event.buttons) return;
  clearTimeout(hoverTimer);
  if (item.value === previewedOutfit) return;
  hoverTimer = setTimeout(() => {
    if (!item.matches(":hover")) return cancelPreview();
    try {
      const changed = viewer.preview(item.value);
      previewedOutfit = item.dataset.kind === "outfit" ? item.value : undefined;
      if (changed) draw();
    } catch (error) {
      cancelPreview();
      report(error);
    }
  }, previewedOutfit ? outfitSwitchDelay : hoverDelay);
}

function leaveChoice() {
  // Crossing the gutter should not expose the committed outfit.
  clearTimeout(hoverTimer);
  if (previewedOutfit) hoverTimer = setTimeout(cancelPreview, outfitLeaveDelay);
  else cancelPreview();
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
      clearHover();
      try { action(); } catch (error) { cancelPreview(); report(error); }
    };
    return b;
  }
  for (const [kind, title] of [["expression","Faces"], ["motion","Moves"], ["outfit","Outfits"]]) {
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
    const reset = button("Reset", () => {
      viewer.clearChoice(kind);
      draw();
      syncChoices();
      inspect();
    });
    const hint = document.createElement("div");
    hint.className = "choice-hint";
    hint.append("Hover to preview · Click to apply", reset);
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
      item.onpointerenter = event => enterChoice(item, event);
      item.onpointerleave = leaveChoice;
      choices.push(item);
      grid.append(item);
    }
    group.append(hint, grid);
    container.append(group);
  }
  if (!commands.length) container.textContent = "This model has no motions, expressions, or outfits.";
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
  viewer.interactionPanel(!panel.hidden);
  if (panel.hidden) cancelPreview();
  else syncChoices();
  byId("studio").setAttribute("aria-expanded", String(!panel.hidden));
  inspect();
};

function setupInteractions() {
  press = undefined;
  const options = byId("behaviors");
  const activity = byId("activity");
  const event = byId("event");
  const response = byId("response");
  const bindings = new Map();
  const apply = () => {
    const settings = { activity: Number(activity.value) };
    for (const input of options.querySelectorAll("input")) settings[input.name] = input.checked;
    viewer.enableInteractions(settings, crypto.getRandomValues(new Uint32Array(1))[0]);
    wake();
  };
  if (!options.childElementCount) {
    for (const [key,title] of Object.entries({idle:"Idle animation",gaze:"Follow pointer",touch:"Tap reactions",stroke:"Head pats",drag:"Drag and bounce"})) {
      const label = document.createElement("label");
      const input = document.createElement("input");
      input.type = "checkbox";
      input.checked = true;
      input.name = key;
      label.append(title, input);
      options.append(label);
    }
  }
  options.onchange = activity.onchange = () => { try { apply(); } catch (e) { report(e); } };
  event.replaceChildren(...Object.entries({happy:"Head tap",shy:"Cheek tap",nod:"Body tap",stroke:"Head pat",curious:"Curiosity",surprise:"Surprise",annoyed:"Annoyance",greet:"Greeting",idle:"Idle",dizzy:"Circles"}).map(([k,v])=>new Option(v,k)));
  response.replaceChildren(new Option("Automatic",""), ...viewer.commands().filter(c=>c.kind!=="outfit").map(c=>new Option(c.label,c.id)));
  event.onchange = () => { response.value = bindings.get(event.value) ?? ""; };
  response.onchange = () => {
    try {
      viewer.bindReaction(event.value,response.value || undefined);
      bindings.set(event.value,response.value);
    } catch(e) { report(e); }
  };
  byId("recenter").onclick = () => { try { viewer.resetPosition(); draw(); } catch(e) { report(e); } };
  viewer.interactionPanel(!byId("panel").hidden);
  apply();
}
