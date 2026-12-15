import react from "@vitejs/plugin-react";
import { defineConfig, searchForWorkspaceRoot } from "vite";

export default defineConfig({
  plugins: [react()],
  server: {
    host: "127.0.0.1",
    port: 1420,
    strictPort: true,
    fs: { allow: [searchForWorkspaceRoot("."), "../../fixtures"] },
  },
  build: { target: ["safari17", "edge111"] },
});
