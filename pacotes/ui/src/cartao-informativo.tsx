import * as React from 'react'

import { cn } from './cn'

export interface CartaoInformativoProps extends Omit<React.HTMLAttributes<HTMLElement>, 'title'> {
  /** Ícone do rótulo (já dimensionado pelo cartão: não passe `mr-*`/`ml-*`). */
  icone?: React.ReactNode
  /** Rótulo curto no cabeçalho, ex.: "Sugestão da IA". */
  rotulo: React.ReactNode
  /** Ação opcional à direita do cabeçalho (botão "Atualizar", badge…). */
  acao?: React.ReactNode
}

/**
 * Cartão azul-claro de conteúdo SUGERIDO ou NEUTRO (sugestão da IA, dica). Usa o token `info`, nunca o
 * `primary/5` (que é a cor da mensagem do atendente) nem o `accent` (cyan da marca, uso restrito).
 * O corpo é o `children`; o cabeçalho tem ícone + rótulo + ação opcional.
 */
const CartaoInformativo = React.forwardRef<HTMLElement, CartaoInformativoProps>(
  ({ icone, rotulo, acao, className, children, ...props }, ref) => (
    <section
      ref={ref}
      className={cn('rounded-lg border border-info/30 bg-info-muted text-foreground', className)}
      {...props}
    >
      <header className="flex items-center gap-2 px-3 pt-2.5">
        {icone ? <span className="text-info [&>svg]:size-4 [&>svg]:shrink-0">{icone}</span> : null}
        <span className="min-w-0 flex-1 truncate text-xs font-semibold uppercase tracking-wide text-info">
          {rotulo}
        </span>
        {acao ? <div className="flex shrink-0 items-center gap-1">{acao}</div> : null}
      </header>
      <div className="px-3 pb-3 pt-2">{children}</div>
    </section>
  ),
)
CartaoInformativo.displayName = 'CartaoInformativo'

export { CartaoInformativo }
