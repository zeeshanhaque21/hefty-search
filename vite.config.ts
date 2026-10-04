import { defineConfig } from 'vitest/config';
import react from '@vitejs/plugin-react';

// Tauri drives this dev server, so the port is fixed and the host must be reachable.
export default defineConfig({
  plugins: [react()],
  server: {
    port: 1420,
    strictPort: true,
    host: '127.0.0.1',
    watch: { ignored: ['**/src-tauri/**', '**/crates/**', '**/scripts/**'] },
  },
  envPrefix: ['VITE_', 'TAURI_'],
  build: {
    target: 'es2022',
    sourcemap: true,
  },
  test: {
    environment: 'jsdom',
    globals: true,
    setupFiles: ['./tests/ui/setup.ts'],
    include: ['tests/ui/**/*.test.{ts,tsx}'],
    exclude: ['tests/ui/e2e/**', 'node_modules/**'],
    restoreMocks: true,
  },
});