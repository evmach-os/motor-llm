// Config do modo DEV (`pnpm dev`): API_URL vazio = mesma origem, e o Vite repassa /api para o motor local
// (vite.config.ts → server.proxy). No executável, quem responde /config.js é o próprio motor.
window.__APP_CONFIG__ = {
  API_URL: "",
};
