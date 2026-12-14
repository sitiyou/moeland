import { references } from "./pkg/moeland_web.js";

export async function readModel(files) {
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

  return { name: manifest.name.replace(/\.model3\.json$/, ""), moc, textures };
}
