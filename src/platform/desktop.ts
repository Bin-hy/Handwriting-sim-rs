import type { AssetManifest } from "../generated";
import type { DocxImportOutput, UiParams } from "../types";
import { api, assetUrl, dialogs } from "../api";
import type {
  AssetFile,
  DocumentImportResult,
  ExportHandle,
  ImportHandle,
  ImportOptions,
  LoadedPreset,
  PlatformApi,
  PreviewResult,
} from "./types";

function fileName(path: string): string {
  return path.split(/[\\/]/).pop() || path;
}

export const desktopApi: PlatformApi = {
  async listAssets(): Promise<AssetManifest> {
    const presets = await api.listPresets();
    return {
      version: 1,
      fonts: [],
      backgrounds: [],
      presets: presets.map((p) => ({ id: p.path, name: p.name, url: p.path })),
    };
  },

  async renderPreview(params: UiParams): Promise<PreviewResult> {
    const pages = await api.renderPreview(params);
    return {
      pages: pages.map((p) => ({
        url: assetUrl(p.path),
        width: p.width,
        height: p.height,
      })),
      warnings: [],
    };
  },

  async exportPdf(params: UiParams): Promise<ExportHandle> {
    const path = await dialogs.savePdf();
    if (!path) {
      return { id: "cancelled", done: Promise.reject(new Error("已取消")) };
    }
    const done = api.exportPdf(params, path);
    return { id: path, done };
  },

  async exportPngZip(params: UiParams): Promise<ExportHandle> {
    const dir = await dialogs.pickFolder("选择导出目录");
    if (!dir) {
      return { id: "cancelled", done: Promise.reject(new Error("已取消")) };
    }
    const done = api.exportFiles(params, dir).then(() => undefined);
    return { id: dir, done };
  },

  async importDocx(fontSize: number): Promise<DocxImportOutput | null> {
    const path = await dialogs.pickDocx();
    if (!path) return null;
    return api.importDocx(path, fontSize);
  },

  async importDocument(opts: ImportOptions): Promise<ImportHandle | null> {
    const path = await dialogs.pickDocument();
    if (!path) return null;
    const done = api.importDocument(path, opts.extractRegions).then(
      (res): DocumentImportResult => ({
        pages: res.pages.map((p) => assetUrl(p)),
        regions: res.regions,
      }),
    );
    return { id: path, done };
  },

  async pickFont(): Promise<AssetFile | null> {
    const path = await dialogs.pickFont();
    if (!path) return null;
    return { name: fileName(path), path, url: assetUrl(path) };
  },

  async pickBackground(): Promise<AssetFile | null> {
    const path = await dialogs.pickImage();
    if (!path) return null;
    return { name: fileName(path), path, url: assetUrl(path) };
  },

  async loadPreset(): Promise<LoadedPreset | null> {
    const path = await dialogs.pickPreset();
    if (!path) return null;
    const params = await api.loadPreset(path);
    return { name: fileName(path).replace(/\.json$/i, ""), path, params };
  },

  async savePreset(params: UiParams): Promise<boolean> {
    const defaultDir = await api.defaultPresetDir().catch(() => ".");
    const path = await dialogs.savePresetAs(defaultDir);
    if (!path) return false;
    await api.savePreset(params, path);
    return true;
  },

  onExportProgress(): () => void {
    return () => {};
  },
};
