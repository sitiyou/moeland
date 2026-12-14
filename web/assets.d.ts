export function readModel(files: File[], signal?: AbortSignal): Promise<{
  name: string;
  moc: Uint8Array;
  textures: Uint8Array[];
  bundle: Uint8Array[];
}>;
