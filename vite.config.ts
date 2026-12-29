import { fileURLToPath, URL } from 'node:url'
import vue from '@vitejs/plugin-vue'
import ui from '@nuxt/ui/vite'
import { defineConfig } from 'vitest/config'
import { nucleoUiIcons } from './src/theme/icons.ts'
import { fabulaUi } from './src/theme/ui.ts'

// Tauri reads the frontend from a fixed dev port and from `dist/` in builds.
// TAURI_ENV_* variables are set by the Tauri CLI during `tauri dev` / `tauri build`.
const tauriPlatform = process.env.TAURI_ENV_PLATFORM

export default defineConfig({
  plugins: [
    vue(),
    ui({
      ui: {
        // primary = the app's accent (src/theme/accent.css, `pnpm brand`). `neutral` only accepts
        // Tailwind's grays (type NeutralColor); the app's own greys (`ink`)
        // replace it via --ui-color-neutral-* in src/theme/fabula.css.
        colors: { primary: 'accent', neutral: 'stone' },
        icons: nucleoUiIcons,
        ...fabulaUi,
      },
      theme: {
        // 14 px text in 32 px controls, like the programs of Windows 11 and macOS.
        defaultVariants: { size: 'md' },
      },
      icon: {
        // Bundle every literal icon name found in the sources (offline, no Iconify API calls).
        clientBundle: { scan: { globInclude: ['src/**/*.{vue,ts}'] } },
      },
    }),
  ],
  resolve: {
    alias: { '@': fileURLToPath(new URL('./src', import.meta.url)) },
  },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ['**/src-tauri/**'] },
  },
  envPrefix: ['VITE_', 'TAURI_ENV_'],
  build: {
    // WebView2 (Chromium) on Windows, WKWebView on macOS 12+, WebKitGTK on Linux.
    target: tauriPlatform === 'windows' ? 'chrome120' : 'safari16',
    minify: process.env.TAURI_ENV_DEBUG ? false : 'oxc',
    sourcemap: !!process.env.TAURI_ENV_DEBUG,
  },
  test: {
    environment: 'happy-dom',
    include: ['src/**/*.test.ts', 'scripts/**/*.test.ts'],
    setupFiles: ['src/test/setup.ts'],
    restoreMocks: true,
  },
})
