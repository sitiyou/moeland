import { references, companions } from "./pkg/moeland_web.js";

export async function readModel(files, signal) {
  const manifests = files.filter(f => f.name.endsWith(".model3.json"));
  if (manifests.length !== 1) throw Error("Choose a folder containing exactly one .model3.json file.");
  const manifest = manifests[0];
  const root = manifest.webkitRelativePath.slice(0, -manifest.name.length);
  const index = new Map(files.map(f => [f.webkitRelativePath, f]));
  signal?.throwIfAborted();
  if (manifest.size > 8 * 1024 ** 2) throw Error("The manifest exceeds 8 MiB.");
  const json = new Uint8Array(await manifest.arrayBuffer());
  const graphics = references(json);
  const names = [...graphics, ...companions(json)];
  const sources=names.map(name => {
    const file = index.get(root + name);
    if (!file) throw Error("Missing file " + name);
    return file;
  });
  if (sources.reduce((sum, f) => sum + f.size, 0) > 512 * 1024 ** 2)
    throw Error("Model files and textures exceed 512 MiB.");
  const data = await Promise.all(sources.map(async file => {
    signal?.throwIfAborted();
    const bytes = new Uint8Array(await file.arrayBuffer());
    signal?.throwIfAborted();
    return bytes;
  }));

  return { name: manifest.name.replace(/\.model3\.json$/, ""), moc: data[0],
    textures: data.slice(1, graphics.length), bundle: [json, ...data.slice(graphics.length)] };
}
