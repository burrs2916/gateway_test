import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.dirname(fileURLToPath(import.meta.url));
const GATEWAY = process.env.GATEWAY_ORIGIN ?? 'http://127.0.0.1:8084';

/**
 * 网关运行时控制台的构建配置（与编辑器仓 vite.console.config.ts 同款）：
 * 产物 = dist/console/console.js（IIFE）+ dist/console/console.css，网关按 /console/console.js 托管；
 * dist/index.html（含引导数据 window.__GATEWAY_CONSOLE__）与 dist/screens/ 由编辑器发布生成，这里不碰（emptyOutDir: false）。
 */
export default defineConfig({
  plugins: [react()],
  base: './',
  publicDir: false,
  define: { 'process.env.NODE_ENV': JSON.stringify('production') },
  build: {
    outDir: path.resolve(root, 'dist/console'),
    emptyOutDir: false,
    cssCodeSplit: false,
    minify: 'esbuild',
    lib: {
      entry: path.resolve(root, 'src/app/main.tsx'),
      name: 'GatewayConsole',
      formats: ['iife'],
      fileName: () => 'console.js',
    },
    rollupOptions: {
      output: {
        assetFileNames: (info) => (info.name && info.name.endsWith('.css') ? 'console.css' : 'console.[ext]'),
      },
    },
  },
  server: {
    port: 5174,
    proxy: { '/flows': GATEWAY, '/nodes': GATEWAY, '/manifest': GATEWAY, '/health': GATEWAY, '/screens': GATEWAY },
  },
});
