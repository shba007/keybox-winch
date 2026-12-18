import { svelte } from "@sveltejs/vite-plugin-svelte";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig, lazyPlugins } from "vite-plus";

// `bun run dev` proxies /api to the board by its mDNS name; override with VITE_DEVICE_URL=http://<ip>
const device = process.env.VITE_DEVICE_URL ?? "http://keybox-winch.local";

// https://vite.dev/config/
export default defineConfig({
  fmt: {},
  lint: {
    jsPlugins: [{ name: "vite-plus", specifier: "vite-plus/oxlint-plugin" }],
    rules: { "vite-plus/prefer-vite-plus-imports": "error" },
    options: { typeAware: true, typeCheck: true },
  },
  plugins: lazyPlugins(() => [svelte(), tailwindcss()]),
  server: {
    proxy: {
      "/api": {
        target: device,
        // Cookies from other apps on localhost would overflow the board's small HTTP header buffer (431).
        configure: (proxy) => proxy.on("proxyReq", (req) => req.removeHeader("cookie")),
      },
    },
  },
});
