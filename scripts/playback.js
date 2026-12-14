// Loaded as a function by smoke-playback.py in a real WebGPU page.
async filesInput => {
  const {modelHost} = await import("/host.js");
  const files = [...filesInput.files];
  const canvas = document.createElement("canvas");
  canvas.width = 420;
  canvas.height = 600;
  canvas.style.cssText = "position:fixed;top:0;left:0;width:420px;height:600px";
  document.body.append(canvas);
  const frame = () => new Promise(resolve => requestAnimationFrame(resolve));
  const reject = async (promise, name) => {
    try { await promise; } catch (e) {
      if (name && name !== e.name) throw e;
      return;
    }
    throw Error("Expected rejection");
  };
  const host = modelHost(canvas, false);
  const begin = performance.now();
  const cancelled = host.load(files);
  host.cancel();
  await reject(cancelled, "AbortError");
  let device;
  const request = GPUAdapter.prototype.requestDevice;
  GPUAdapter.prototype.requestDevice = async function(...args) {
    device = await request.apply(this, args);
    return device;
  };
  let player;
  try { ({player} = await host.load(files)); }
  finally { GPUAdapter.prototype.requestDevice = request; }
  player.draw();
  await frame(); await frame();
  const first = performance.now() - begin;
  const trace = [];
  for (let i = 0; i < 360; i++) {
    if (i === 0) player.lookAt(0.9,0.65);
    if (i === 30) player.lookAt(-0.9,-0.65);
    if (i === 60) player.lookAt(0,0);
    player.advance(1/60);
    trace.push(player.parameters().map(p => p.value));
  }
  const commands = player.commands();
  const play = kind => {
    const c = commands.find(c => c.kind === kind);
    if (c) player.play(c.id, 2);
  };
  play("motion");
  const intervals = [];
  let last = await frame();
  for (let i = 0; i < 90; i++) {
    player.advance(1/60);
    player.draw();
    const now = await frame();
    intervals.push(now-last);
    last = now;
  }
  play("expression");
  for (let i = 0; i < 20; i++) player.advance(1/60);
  const outfits = commands.filter(c => c.kind === "outfit");
  const params = player.parameters();
  for (const [i,cmd] of outfits.entries()) {
    player.play(cmd.id,2);
    player.draw();
    const current = player.parameters();
    for (const [j,p] of current.entries()) {
      if (p.id === "ParamOutfit" ? p.value !== i : p.value !== params[j].value)
        throw Error("outfit changed unrelated channel: " + p.id);
    }
  }
  const pinned = params.find(p => p.min < p.max);
  player.setParameter(pinned.id,pinned.max);
  player.paused = true;
  await reject(host.load([]));
  const corrupt = files.map(f => {
    if (!f.name.endsWith(".png")) return f;
    const invalid = new File(["invalid texture"], f.name);
    Object.defineProperty(invalid, "webkitRelativePath", {value:f.webkitRelativePath});
    return invalid;
  });
  if (corrupt.some((f,i) => f !== files[i])) await reject(host.load(corrupt));
  player.draw();
  await frame();
  device.destroy();
  await device.lost;
  await frame();
  let reported = false;
  try { player.checkDevice(); }
  catch (e) { if (!/GPU device lost/.test(e.message)) throw e; reported = true; }
  if (!reported) throw Error("device loss did not reach the host");
  ({player} = await host.recover());
  if (!player.paused || !player.parameters().some(p => p.id===pinned.id && p.pinned && p.value===pinned.max))
    throw Error("lost player state");
  const switches = [];
  for (let i = 0; i < 4; i++) {
    const t = performance.now();
    const stale = host.load(files);
    const chosen = host.load(files);
    await reject(stale,"AbortError");
    player = (await chosen).player;
    player.draw();
    await frame(); await frame();
    switches.push(performance.now()-t);
  }
  host.dispose();
  for (let i = 0; i < 3; i++) {
    const mount = modelHost(canvas,false);
    const current = await mount.load(files);
    current.player.draw();
    await frame();
    current.player.checkDevice();
    mount.dispose();
  }
  canvas.remove();
  return {first,trace,intervals,switches,commands:commands.length,outfits:outfits.length};
}
