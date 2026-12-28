import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vitest/config';
import { demoMedia } from './dev/media.ts';

export default defineConfig({
  plugins: [svelte(), demoMedia()],
  server: { host: '127.0.0.1', port: 5173, strictPort: true, fs: { allow: ['.', '../crates/effects/assets'] } },
  // The window is always WebView2, which is current Chromium.
  build: { target: 'chrome130', assetsInlineLimit: 0 },
  test: { include: ['src/**/*.test.ts'] },
});
