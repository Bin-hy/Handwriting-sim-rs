import type { PlatformApi } from "./types";
import { desktopApi } from "./desktop";

export const platform: PlatformApi = desktopApi;
export type { PlatformApi } from "./types";
