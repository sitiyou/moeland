import { references } from "./pkg/moeland_web.js";

export async function readModel(files, signal) {
  const manifests = files.filter(f => f.name.endsWith(".model3.json"));
  if (manifests.length !== 1) throw Error("请选择只含一份 .model3.json 的模型目录");
  const manifest = manifests[0];
  const root = manifest.webkitRelativePath.slice(0, -manifest.name.length);
  const index = new Map(files.map(f => [f.webkitRelativePath, f]));
  signal?.throwIfAborted();
  const names = references(new Uint8Array(await manifest.arrayBuffer()));
  const sources=names.map(name => {
    const file = index.get(root + name);
    if (!file) throw Error("缺少文件 " + name);
    return file;
  });
  if (sources.reduce((sum, f) => sum + f.size, 0) > 512 * 1024 ** 2)
    throw Error("模型及贴图文件合计超过 512 MiB");
  const [moc, ...textures] = await Promise.all(sources.map(async file => {
    signal?.throwIfAborted();
    const bytes = new Uint8Array(await file.arrayBuffer());
    signal?.throwIfAborted();
    return bytes;
  }));

  return { name: manifest.name.replace(/\.model3\.json$/, ""), moc, textures };
}
