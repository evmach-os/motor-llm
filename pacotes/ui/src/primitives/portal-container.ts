import { createContext, useContext } from 'react'

/**
 * ONDE os balões (popover, menu, dica, diálogo, select) são montados. `null` = `document.body`, o padrão do
 * Radix.
 *
 * <p>⛔ Existe por causa da TELA CHEIA. O navegador só desenha o que está DENTRO do elemento em tela cheia (a
 * *top layer*), e o Radix monta todo balão num portal no `body` — fora dele. O seletor de qualidade do player
 * da live abria, e o menu existia, invisível, atrás da tela cheia: "tem o botão, mas quando clico não aparece".
 * Quem põe um elemento em tela cheia envolve o conteúdo com o provider apontando para o próprio elemento.</p>
 *
 * <p>⚠️ Só enquanto está EM tela cheia. Fora dela o portal volta ao `body`: dentro de um contêiner com
 * `overflow-hidden` (o quadro do player), um balão perto da borda seria cortado.</p>
 *
 * <p>Arquivo `.ts` (sem JSX) de propósito: um `.tsx` exportando componente e hook juntos quebra o *fast
 * refresh* e acende o aviso do `react-refresh`.</p>
 */
const PortalContainerContext = createContext<HTMLElement | null>(null)

/** `<PortalContainerProvider value={elementoEmTelaCheia}>` — `null` volta ao `body`. */
export const PortalContainerProvider = PortalContainerContext.Provider

/** O contêiner do portal para o primitivo usar; `undefined` = o `body`. */
export function usePortalContainer(): HTMLElement | undefined {
  return useContext(PortalContainerContext) ?? undefined
}
