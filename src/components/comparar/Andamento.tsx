// O andamento da rodada (poll de 1 s enquanto roda): o modelo, o tipo e o cenário da vez, a barra
// feitos/total, o tempo decorrido e o que falta, os erros e o Cancelar (com confirmação).
import { useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { Loader2, OctagonX } from 'lucide-react'
import { Button, Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import type { AndamentoComparacao } from '@/api/tipos'
import { useAgora } from '@/components/aprendizado/formato'
import { num } from '@/lib/formato'
import { duracao, duracaoAproximada, tituloTipo } from './formato'

/** Quantos erros a caixa mostra (os mais recentes); o resto fica no resultado.json. */
const MAX_ERROS = 20

export function Andamento({ a, titulos }: { a: AndamentoComparacao; titulos?: Map<string, string> }) {
  const qc = useQueryClient()
  const agora = useAgora(1000)
  const [confirmar, setConfirmar] = useState(false)
  const [cancelando, setCancelando] = useState(false)
  const [erro, setErro] = useState('')

  const fracao = a.total > 0 ? Math.min(1, a.feitos / a.total) : 0
  const decorrido = a.inicio_unix_ms ? Math.max(0, agora - a.inicio_unix_ms) : 0
  const falta = a.feitos > 0 && a.total > a.feitos ? (decorrido / a.feitos) * (a.total - a.feitos) : null
  const erros = a.erros ?? []

  async function cancelar() {
    setConfirmar(false)
    setErro('')
    setCancelando(true)
    try {
      await api.cancelarComparacao()
      await qc.invalidateQueries({ queryKey: ['comparacao'] })
    } catch (e) {
      setErro(mensagemDeErro(e))
    } finally {
      setCancelando(false)
    }
  }

  return (
    <div className="space-y-3" aria-live="polite">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0 space-y-0.5 text-sm">
          <p className="flex flex-wrap items-center gap-x-2">
            <Loader2 className="h-4 w-4 animate-spin text-primary" aria-hidden="true" />
            <span>
              modelo <b className="break-all">{a.modelo || '—'}</b>
            </span>
            {a.tipo && (
              <span>
                · tipo <b>{tituloTipo(a.tipo, titulos)}</b>
              </span>
            )}
          </p>
          {a.cenario && (
            <p className="text-xs text-muted-foreground">
              cenário <code className="font-mono">{a.cenario}</code>
            </p>
          )}
          <p className="text-xs text-muted-foreground">
            rodada <code className="font-mono">{a.id}</code>
          </p>
        </div>
        <Button variant="outline" size="sm" className="text-destructive hover:bg-destructive hover:text-destructive-foreground" onClick={() => setConfirmar(true)} disabled={cancelando}>
          {cancelando ? <Loader2 className="h-4 w-4 animate-spin" /> : <OctagonX className="h-4 w-4" />} Cancelar
        </Button>
      </div>

      <div className="space-y-1">
        <div
          className="h-2 w-full overflow-hidden rounded-full bg-muted"
          role="progressbar"
          aria-label="Andamento da rodada"
          aria-valuemin={0}
          aria-valuemax={a.total}
          aria-valuenow={a.feitos}
        >
          <div className="h-full rounded-full bg-primary transition-[width] duration-500" style={{ width: `${fracao * 100}%` }} />
        </div>
        <div className="flex flex-wrap justify-between gap-2 text-xs tabular-nums text-muted-foreground">
          <span>
            <b className="text-foreground">
              {num(a.feitos, 0)} de {num(a.total, 0)}
            </b>{' '}
            respostas ({num(fracao * 100, 0)}%)
          </span>
          <span>
            {duracao(decorrido)} decorridos
            {falta !== null ? ` · falta ~${duracaoAproximada(falta)}` : a.feitos === 0 ? ' · carregando o 1º modelo…' : ''}
          </span>
        </div>
        <p className="text-xs text-muted-foreground">
          A estimativa é pelo ritmo até aqui e inclui as cargas dos modelos: muda quando entra um modelo mais lento ou mais rápido. Pode usar o app enquanto isso.
        </p>
      </div>

      {erros.length > 0 && (
        <div className="space-y-1">
          <p className="text-sm text-destructive">
            {erros.length} {erros.length === 1 ? 'erro' : 'erros'} até aqui (o cenário com erro conta como errado; a rodada continua):
          </p>
          <ul className="max-h-32 space-y-0.5 overflow-y-auto rounded-md border border-destructive/30 px-3 py-2 text-xs">
            {erros.slice(-MAX_ERROS).map((e, i) => (
              <li key={`${i}-${e}`} className="break-words">
                {e}
              </li>
            ))}
          </ul>
          {erros.length > MAX_ERROS && <p className="text-xs text-muted-foreground">mostrando os {MAX_ERROS} mais recentes; todos ficam no resultado.json</p>}
        </div>
      )}
      {erro && <p className="text-sm text-destructive">{erro}</p>}

      <Dialog open={confirmar} onOpenChange={setConfirmar}>
        <DialogContent className="w-[32rem] max-w-[calc(100vw-2rem)]">
          <DialogHeader>
            <DialogTitle>Cancelar a rodada?</DialogTitle>
            <DialogDescription>
              O modelo da vez para no cenário em que está. Os modelos que já terminaram ficam salvos no resultado.json e a rodada aparece como incompleta no histórico;
              o que faltava não roda.
            </DialogDescription>
          </DialogHeader>
          <DialogFooter className="gap-2">
            <Button variant="outline" onClick={() => setConfirmar(false)}>
              Continuar rodando
            </Button>
            <Button variant="destructive" onClick={() => void cancelar()}>
              <OctagonX className="h-4 w-4" /> Cancelar a rodada
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  )
}
