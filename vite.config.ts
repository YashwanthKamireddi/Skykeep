import { defineConfig } from "vite";
import babel from "@rolldown/plugin-babel";
import react, { reactCompilerPreset } from "@vitejs/plugin-react";

export default defineConfig({
  // React Compiler memoizes every component and hook, so a screen redraws only what changed.
  // Through Babel, the compiler's stable 1.0 build: the plugin's Rust port is still marked
  // experimental. Every component compiles: one the compiler would skip (a ref read while
  // drawing, a mutated prop, syntax it can't lower yet) fails the build instead of quietly
  // drawing unmemoized.
  plugins: [react(), babel({ parallel: 3, presets: [reactCompilerPreset({ panicThreshold: "all_errors" })] })],
  clearScreen: false,
  server: {
    port: 5273,
    strictPort: true,
    // Only the page's own sources are watched. The Rust build folders (target*, hundreds of
    // thousands of files) and packaging output ran the system out of file watchers, and the
    // dev server would not start.
    watch: { ignored: ["**/target/**", "**/target-*/**", "**/packaging/**", "**/src-tauri/**", "**/crates/**", "**/.uiverify/**", "**/docs/**"] },
  },
  build: { target: "safari15", sourcemap: false },
});
