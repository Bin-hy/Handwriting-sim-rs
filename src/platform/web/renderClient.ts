import type { DocxImportOutput, UiParams } from "../../types";
import type { WorkerRequest, WorkerResponse, WorkerPage } from "./renderProtocol";

interface Pending {
  resolve: (value: WorkerResponse) => void;
  reject: (error: Error) => void;
  timer: number;
}

export class RenderClient {
  private worker: Worker;
  private seq = 0;
  private pending = new Map<number, Pending>();

  constructor() {
    this.worker = new Worker(new URL("../../workers/render.worker.ts", import.meta.url), {
      type: "module",
    });
    this.worker.onmessage = (event: MessageEvent<WorkerResponse>) => {
      const msg = event.data;
      const pending = this.pending.get(msg.id);
      if (!pending) return;
      this.pending.delete(msg.id);
      window.clearTimeout(pending.timer);
      if (msg.ok) pending.resolve(msg);
      else pending.reject(new Error(`${msg.error.code}: ${msg.error.message}`));
    };
  }

  putAsset(uri: string, bytes: Uint8Array): Promise<void> {
    const buffer = bytes.slice().buffer;
    return this.call<void>({ type: "putAsset", uri, bytes: buffer }, [buffer]);
  }

  clearAssets(): Promise<void> {
    return this.call<void>({ type: "clearAssets" });
  }

  pageCount(params: UiParams, seed: number): Promise<number> {
    return this.call<number>({ type: "pageCount", params, seed }).then((n) => n ?? 0);
  }

  renderPreview(params: UiParams, seed: number): Promise<{ pageCount: number; pages: WorkerPage[] }> {
    return this.call<{ pageCount: number; pages: WorkerPage[] }>({ type: "renderPreview", params, seed });
  }

  renderPage(params: UiParams, page: number, seed: number): Promise<ArrayBuffer> {
    return this.call<ArrayBuffer>({ type: "renderPage", params, page, seed });
  }

  parseDocx(bytes: Uint8Array, fontSize: number): Promise<DocxImportOutput> {
    const buffer = bytes.slice().buffer;
    return this.call<DocxImportOutput>({ type: "parseDocx", bytes: buffer, fontSize }, [buffer]);
  }

  dispose(): void {
    this.worker.terminate();
    for (const pending of this.pending.values()) {
      window.clearTimeout(pending.timer);
      pending.reject(new Error("渲染器已关闭"));
    }
    this.pending.clear();
  }

  private call<T>(
    req: { type: WorkerRequest["type"]; [key: string]: unknown },
    transfer: Transferable[] = [],
  ): Promise<T> {
    const id = ++this.seq;
    const message = { ...req, id } as unknown as WorkerRequest;
    return new Promise<T>((resolve, reject) => {
      const timer = window.setTimeout(() => {
        this.pending.delete(id);
        reject(new Error("渲染超时"));
      }, 60_000);
      this.pending.set(id, {
        resolve: (value) => resolve(extract<T>(value)),
        reject,
        timer,
      });
      this.worker.postMessage(message, transfer);
    });
  }
}

function extract<T>(msg: WorkerResponse): T {
  if (!msg.ok) throw new Error("渲染失败");
  if (msg.pages) return msg.pages as T;
  if (msg.png) return msg.png as T;
  if (msg.pageCount !== undefined) return msg.pageCount as T;
  if (msg.docx) return msg.docx as T;
  return undefined as T;
}
