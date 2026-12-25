import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'
import { resolve } from 'path'

// As telas do EvMach Motor LLM, embutidas no executável.
export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: {
      '@': resolve(import.meta.dirname, './src'),
    },
  },
  server: {
    // Dev: as telas falam com o motor local pela mesma origem (sem CORS). Suba o motor com
    // .\rodar.ps1 -Acao motor (porta fixa 7879 do painel).
    proxy: { '/api': { target: 'http://127.0.0.1:7879', changeOrigin: true } },
  },
  build: {
    target: 'esnext',
    sourcemap: false,
  },
})
