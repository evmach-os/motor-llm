// FILTROS de uma listagem.
//
// No desktop os filtros ficam à vista, como sempre (o `children` é renderizado no lugar, com a classe que a
// tela já usava). No MODO TOQUE eles ocupariam a primeira tela inteira antes da lista: viram um botão
// "Filtros (n)" que abre uma folha com os mesmos campos. Os campos são os MESMOS componentes — nada de
// segunda implementação de filtro para o celular; a folha só os mostra em coluna.
import * as React from 'react'
import { SlidersHorizontal } from 'lucide-react'
import { Button } from './primitives/button'
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from './primitives/dialog'
import { useModoToque } from './toque'
import { cn } from './cn'

export interface FiltrosProps {
  children: React.ReactNode
  /** Quantos filtros estão diferentes do padrão — aparece no botão do celular ("Filtros · 2"). */
  ativos?: number
  /** Classe do contêiner no desktop (a grade/linha que a tela já usava). */
  className?: string
  /** Limpar tudo (opcional): aparece no rodapé da folha. */
  aoLimpar?: () => void
  titulo?: string
}

export function Filtros({ children, ativos = 0, className, aoLimpar, titulo = 'Filtros' }: FiltrosProps) {
  const toque = useModoToque()
  const [aberto, setAberto] = React.useState(false)

  if (!toque) return <div className={className}>{children}</div>

  return (
    <>
      <Button
        type="button"
        variant="outline"
        data-filtros-botao=""
        onClick={() => setAberto(true)}
        className="w-full justify-center"
      >
        <SlidersHorizontal />
        {titulo}
        {ativos > 0 && (
          <span className="ml-1 inline-flex h-5 min-w-5 items-center justify-center rounded-full bg-primary px-1.5 text-xs font-semibold text-primary-foreground">
            {ativos}
          </span>
        )}
      </Button>
      <Dialog open={aberto} onOpenChange={setAberto}>
        <DialogContent data-filtros-folha="">
          <DialogHeader>
            <DialogTitle>{titulo}</DialogTitle>
          </DialogHeader>
          {/* Na folha os campos vão em COLUNA, cada um na largura da tela. */}
          {/* `!`: vence larguras fixas que a tela deu ao campo (`w-56`) — mesma especificidade, senão empatava. */}
          <div className={cn('flex flex-col gap-3 [&>*]:w-full! [&>*]:max-w-none!')}>{children}</div>
          <DialogFooter>
            {aoLimpar && (
              <Button type="button" variant="outline" onClick={aoLimpar}>
                Limpar
              </Button>
            )}
            <Button type="button" onClick={() => setAberto(false)}>
              Ver resultados
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  )
}
