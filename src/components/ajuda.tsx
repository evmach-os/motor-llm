// Ícone de ajuda de uma configuração: abre um balão com as três coisas que a pessoa precisa saber —
// para que serve, como configurar e um exemplo do que acontece. Toda configuração do programa tem um.
import type { ReactNode } from 'react'
import { CircleHelp } from 'lucide-react'
import { Popover, PopoverContent, PopoverTrigger } from '@evmach/ui'

export interface AjudaProps {
  /** Nome da configuração (título do balão e rótulo acessível do botão). */
  titulo: string
  paraQueServe: ReactNode
  comoConfigurar: ReactNode
  exemplo: ReactNode
  /** Cuidado ou limitação que a pessoa precisa conhecer antes de usar. */
  atencao?: ReactNode
}

function Bloco({ rotulo, children }: { rotulo: string; children: ReactNode }) {
  return (
    <div className="space-y-1">
      <p className="text-xs font-semibold uppercase tracking-wide text-muted-foreground">{rotulo}</p>
      <div className="space-y-1 text-sm leading-relaxed">{children}</div>
    </div>
  )
}

export function Ajuda({ titulo, paraQueServe, comoConfigurar, exemplo, atencao }: AjudaProps) {
  return (
    <Popover>
      <PopoverTrigger asChild>
        <button
          type="button"
          aria-label={`Ajuda: ${titulo}`}
          className="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-full text-muted-foreground transition-colors hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          <CircleHelp className="h-4 w-4" />
        </button>
      </PopoverTrigger>
      {/* Largura fixa e altura limitada: o balão não cresce com o texto, rola por dentro. */}
      <PopoverContent align="start" className="max-h-[70vh] w-96 max-w-[calc(100vw-2rem)] space-y-3 overflow-y-auto">
        <p className="text-sm font-semibold">{titulo}</p>
        <Bloco rotulo="Para que serve">{paraQueServe}</Bloco>
        <Bloco rotulo="Como configurar">{comoConfigurar}</Bloco>
        <Bloco rotulo="Exemplo">{exemplo}</Bloco>
        {atencao !== undefined && (
          <div className="rounded-md border border-warning/30 bg-warning-muted px-3 py-2 text-sm leading-relaxed text-warning">
            <span className="font-semibold">Atenção: </span>
            {atencao}
          </div>
        )}
      </PopoverContent>
    </Popover>
  )
}

/** Rótulo de campo com o ícone de ajuda ao lado. */
export function RotuloComAjuda({ children, ...ajuda }: AjudaProps & { children: ReactNode }) {
  return (
    <span className="inline-flex items-center gap-1.5">
      {children}
      <Ajuda {...ajuda} />
    </span>
  )
}
