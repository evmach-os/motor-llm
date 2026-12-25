// Pedaços que os cartões da tela Modelos dividem.
import type { ReactNode } from 'react'
import { Loader2, Power, PowerOff } from 'lucide-react'
import { CardTitle, cn, Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, Button } from '@evmach/ui'
import type { Placa } from '@/api/tipos'
import { bytes } from '@/lib/formato'

export function Barra({ valor, rotulo }: { valor: number; rotulo: string }) {
  const p = Math.max(0, Math.min(1, valor)) * 100
  return (
    <div className="h-1.5 w-full overflow-hidden rounded bg-muted" role="progressbar" aria-label={rotulo} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(p)}>
      <div className="h-1.5 rounded bg-primary transition-all" style={{ width: `${p}%` }} />
    </div>
  )
}

export function Memoria({ ramTotal, ramLivre, placas, disco }: { ramTotal: number; ramLivre: number; placas: Placa[]; disco: number }) {
  const itens = [
    { nome: 'RAM', total: ramTotal, livre: ramLivre },
    ...placas.map((p) => ({ nome: `GPU ${p.indice} · ${p.nome.replace('NVIDIA GeForce ', '')} (${p.arquitetura})`, total: p.vram_total, livre: p.vram_livre })),
  ]
  return (
    <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
      {itens.map((i) => (
        <div key={i.nome} className="rounded-md border border-border bg-card px-3 py-2">
          <p className="text-sm font-medium">{i.nome}</p>
          <Barra valor={i.total ? (i.total - i.livre) / i.total : 0} rotulo={`${i.nome} em uso`} />
          <p className="mt-1 text-xs text-muted-foreground">
            {bytes(i.livre)} livres de {bytes(i.total)}
          </p>
        </div>
      ))}
      {disco > 0 && (
        <div className="rounded-md border border-border bg-card px-3 py-2">
          <p className="text-sm font-medium">Disco dos modelos</p>
          <p className="mt-1 text-xs text-muted-foreground">{bytes(disco)} livres</p>
        </div>
      )}
    </div>
  )
}

/** O alto do cartão: o nome e, na mesma linha, o botão da memória; abaixo, à esquerda, onde o modelo está agora. */
export function Topo({ titulo, caminho, botao, selo, nota }: { titulo: ReactNode; caminho?: string; botao?: ReactNode; selo?: ReactNode; nota?: ReactNode }) {
  return (
    <div className="space-y-1.5">
      <div className="flex flex-wrap items-start justify-between gap-x-3 gap-y-1">
        <CardTitle className="flex min-h-9 min-w-0 flex-wrap items-center gap-2 text-base">{titulo}</CardTitle>
        {botao && <div className="shrink-0">{botao}</div>}
      </div>
      {(selo || nota) && (
        <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
          {selo}
          {nota && <span>{nota}</span>}
        </div>
      )}
      {caminho && <p className="break-all text-xs text-muted-foreground">{caminho}</p>}
    </div>
  )
}

/** Carregar já, sem esperar o primeiro pedido, ou devolver a memória. */
export function BotaoMemoria({ naMemoria, carregando, ocupado, aoCarregar, aoTirar }: { naMemoria: boolean; carregando: boolean; ocupado: boolean; aoCarregar: () => void; aoTirar: () => void }) {
  if (naMemoria)
    return (
      <Button variant="outline" size="sm" disabled={ocupado} onClick={aoTirar}>
        <PowerOff className="h-4 w-4" /> Tirar da memória
      </Button>
    )
  return (
    <Button size="sm" disabled={ocupado || carregando} onClick={aoCarregar}>
      {carregando ? <Loader2 className="h-4 w-4 animate-spin" /> : <Power className="h-4 w-4" />} {carregando ? 'Carregando…' : 'Carregar na memória'}
    </Button>
  )
}

/** `apontado`: os arquivos são da pessoa e ficam onde estão. */
export function DialogoRemover({ nome, apontado, detalhe, aberto, aoFechar, aoRemover }: { nome: string; apontado: boolean; detalhe: string; aberto: boolean; aoFechar: () => void; aoRemover: () => void }) {
  return (
    <Dialog open={aberto} onOpenChange={(o) => !o && aoFechar()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{apontado ? `Tirar o ${nome} da lista?` : `Remover o ${nome}?`}</DialogTitle>
          <DialogDescription>{apontado ? 'Os seus arquivos ficam onde estão, sem mudança. Para usar de novo, é só adicionar outra vez.' : detalhe}</DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button variant="outline" onClick={aoFechar}>
            Manter
          </Button>
          <Button variant="destructive" onClick={aoRemover}>
            {apontado ? 'Tirar da lista' : 'Remover'}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

/** Uma mensagem de erro que o leitor de tela anuncia. */
export function Erro({ children, className }: { children: string; className?: string }) {
  return children ? (
    <p role="alert" className={cn('text-sm text-destructive', className)}>
      {children}
    </p>
  ) : null
}
