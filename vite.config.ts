import { fileURLToPath, URL } from "node:url";
import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";

// 单前端双目标：
// - 默认（Tauri）：5173、dist、@api = api.desktop.ts
// - `--mode web`：5174、dist-web、@api = api.web.ts，/api 代理到本地渲染服务
export default defineConfig(({ mode }) => {
  const isWeb = mode === "web";
  return {
    plugins: [vue()],
    clearScreen: false,
    resolve: {
      alias: {
        "@api": fileURLToPath(
          new URL(isWeb ? "./src/api.web.ts" : "./src/api.desktop.ts", import.meta.url),
        ),
      },
    },
    optimizeDeps: {
      include: isWeb
        ? ["naive-ui", "@vueuse/core", "vue"]
        : [
            "naive-ui",
            "@vueuse/core",
            "vue",
            "@tauri-apps/api/core",
            "@tauri-apps/plugin-dialog",
          ],
    },
    server: isWeb
      ? {
          port: 5174,
          strictPort: true,
          proxy: {
            "/api": "http://127.0.0.1:8080",
            "/assets": "http://127.0.0.1:8080",
          },
        }
      : {
          port: 5173,
          strictPort: true,
        },
    envPrefix: ["VITE_", "TAURI_"],
    build: {
      target: "chrome110",
      sourcemap: false,
      outDir: isWeb ? "dist-web" : "dist",
    },
  };
});
