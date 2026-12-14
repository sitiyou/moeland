import type { Moeland } from "./pkg/moeland_web.js";

export interface LoadedModel {
  name: string;
  player: Moeland;
}

export interface ModelHost {
  load(files: File[]): Promise<LoadedModel>;
  recover(): Promise<LoadedModel>;
  cancel(): void;
  dispose(): void;
}

export function modelHost(canvas: HTMLCanvasElement, menu: boolean): ModelHost;
export function observeViewport(canvas: HTMLCanvasElement, resize: () => void): () => void;
