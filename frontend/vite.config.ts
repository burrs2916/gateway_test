import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
// 编辑区=发布后运行时：相对路径，dist 由 Rust 网关 fallback 托管；SSG 保底已写 dist/index.html。
export default defineConfig({ plugins: [react()], base: './', build: { outDir: 'dist', emptyOutDir: false } });
