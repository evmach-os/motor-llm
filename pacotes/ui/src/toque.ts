// MODO TOQUE — celular e tablet (retrato), decidido pelo APARELHO e nunca pela largura da janela.
//
// O critério: ponteiro principal grosso (dedo), sem "passar por cima"
// e tela de celular/tablet. Uma janela estreita de computador continua desktop; um notebook com tela de toque
// também (o ponteiro principal dele é o mouse/touchpad). Tablet deitado (≥ 1024) fica desktop.
//
// ⚠️ O MESMO texto está na `@custom-variant toque` de styles/theme.css. CSS e JS nunca podem discordar: o
// JS decide gaveta × menu lateral e o resto da tela muda pelas classes `toque:`.
import { useSyncExternalStore } from 'react'

export const CONSULTA_TOQUE = '(pointer: coarse) and (hover: none) and (max-width: 1023px)'

function consulta(): MediaQueryList | null {
  return typeof window === 'undefined' || !window.matchMedia ? null : window.matchMedia(CONSULTA_TOQUE)
}

function assinar(aviso: () => void): () => void {
  const mql = consulta()
  if (!mql) return () => {}
  mql.addEventListener('change', aviso)
  return () => mql.removeEventListener('change', aviso)
}

/** `true` no celular/tablet. Recalcula ao girar o aparelho, sem recarregar. */
export function useModoToque(): boolean {
  return useSyncExternalStore(assinar, () => consulta()?.matches ?? false, () => false)
}

/** Leitura pontual, fora do React (ex.: decidir algo num `mount()`). */
export function emModoToque(): boolean {
  return consulta()?.matches ?? false
}
