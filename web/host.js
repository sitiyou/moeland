import { Moeland } from "./pkg/moeland_web.js";
import { readModel } from "./assets.js";

// Keep the previous scene usable until the latest selection is ready. Only
// one adapter request at a time may configure a particular GPUCanvasContext.
export function modelHost(canvas, menu) {
  let active, pending, creating, selected;
  async function load(files) {
    pending?.abort();
    const request = new AbortController();
    pending = request;
    const { signal } = request;
    try {
      const { name, moc, textures, bundle } = await readModel(files, signal);
      if (creating) await Promise.allSettled([creating]);
      signal.throwIfAborted();
      if (active) {
        active.replace(moc, textures, bundle);
      } else {
        creating = Moeland.create(canvas, moc, textures, menu, bundle);
        let candidate;
        try { candidate = await creating; } finally { creating = undefined; }
        if (signal.aborted) {
          candidate.free();
          signal.throwIfAborted();
        }
        active = candidate;
      }
      selected = files;
      return { name, player: active };
    } finally {
      if (pending === request) pending = undefined;
    }
  }

  function dispose() {
    pending?.abort();
    active?.free();
    active = selected = undefined;
  }

  async function recover() {
    if (!selected) throw Error("Select the model folder again.");
    const files = selected;
    const pinned = active.parameters().filter(p => p.pinned);
    const paused = active.paused;
    dispose();
    const result = await load(files);
    for (const p of pinned) active.setParameter(p.id, p.value);
    active.paused = paused;
    return result;
  }
  return { load, recover, dispose, cancel: () => pending?.abort() };
}

// A monitor change can alter DPR without changing the CSS size.
export function observeViewport(canvas, resize) {
  let resolution;
  function watch() {
    resolution = matchMedia(`(resolution: ${devicePixelRatio}dppx)`);
    resolution.addEventListener("change", changed, { once: true });
  }
  function changed() { watch(); resize(); }
  const observer = new ResizeObserver(resize);
  observer.observe(canvas);
  watch();
  return () => {
    observer.disconnect();
    resolution.removeEventListener("change", changed);
  };
}
