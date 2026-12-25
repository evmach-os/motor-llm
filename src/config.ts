// A config que o motor entrega em /config.js (no `pnpm dev`, public/config.js).
declare global {
  interface Window {
    __APP_CONFIG__?: { API_URL?: string }
  }
}

export const config = {
  /** Base da API; vazio = a mesma origem das telas. */
  get apiUrl(): string {
    return window.__APP_CONFIG__?.API_URL?.trim() ?? ''
  },
}
