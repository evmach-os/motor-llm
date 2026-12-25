// Os pontos de restauração de uma tarefa: criar, listar, voltar e apagar. O motor cria um sozinho antes de zerar,
// importar, reprocessar, do primeiro ajuste manual e de voltar (voltar também dá para desfazer).
import { useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { History, Save, Trash2 } from 'lucide-react'
import { Badge, Button, Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, Field, Input, Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import type { PontoRestauracao } from '@/api/tipos'
import { bytes } from '@/lib/formato'
import { dataHora } from './formato'

export function Pontos({ modelo, tarefa }: { modelo: string; tarefa: string }) {
  const qc = useQueryClient()
  const { data } = useQuery({ queryKey: ['aprendizado', 'pontos', modelo, tarefa], queryFn: () => api.aprendizadoPontos(modelo, tarefa) })
  const [nome, setNome] = useState('')
  const [confirmar, setConfirmar] = useState<{ p: PontoRestauracao; acao: 'voltar' | 'apagar' } | null>(null)
  const [msg, setMsg] = useState<{ ok: boolean; texto: string } | null>(null)
  const fazer = async (f: () => Promise<unknown>, ok: string) => {
    setMsg(null)
    setConfirmar(null)
    try {
      await f()
      setMsg({ ok: true, texto: ok })
      await qc.invalidateQueries({ queryKey: ['aprendizado'] })
    } catch (e) {
      setMsg({ ok: false, texto: mensagemDeErro(e) })
    }
  }
  return (
    <div className="space-y-3">
      <form
        className="flex flex-wrap items-end gap-3"
        onSubmit={(e) => {
          e.preventDefault()
          void fazer(() => api.criarPonto(modelo, tarefa, nome), 'Ponto criado.').then(() => setNome(''))
        }}
      >
        <Field label="nome (opcional)" className="min-w-56 flex-1">
          <Input value={nome} onChange={(e) => setNome(e.target.value)} maxLength={80} placeholder="ex.: antes de treinar com água" />
        </Field>
        <Button type="submit">
          <Save className="h-4 w-4" /> Criar ponto agora
        </Button>
      </form>
      <p className="text-xs text-muted-foreground">
        Guardam as experiências, o registro e os ajustes manuais. O motor cria um sozinho antes de zerar, importar, reprocessar, do primeiro ajuste e de voltar; dos automáticos ficam os 10 mais novos.
      </p>
      {msg && <p className={msg.ok ? 'text-sm text-success' : 'text-sm text-destructive'}>{msg.texto}</p>}
      {data?.length === 0 && <p className="text-sm text-muted-foreground">Nenhum ponto ainda.</p>}
      {!!data?.length && (
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>quando</TableHead>
              <TableHead>ponto</TableHead>
              <TableHead className="text-right">experiências</TableHead>
              <TableHead className="text-right">ajustes</TableHead>
              <TableHead className="text-right">tamanho</TableHead>
              <TableHead />
            </TableRow>
          </TableHeader>
          <TableBody>
            {data.map((p) => (
              <TableRow key={p.id}>
                <TableCell className="text-xs tabular-nums">{dataHora(p.instante_ms)}</TableCell>
                <TableCell>{p.motivo === 'manual' ? p.nome || 'criado por você' : <Badge variant="outline">automático: {p.motivo}</Badge>}</TableCell>
                <TableCell className="text-right tabular-nums">{p.experiencias}</TableCell>
                <TableCell className="text-right tabular-nums">{p.ajustes}</TableCell>
                <TableCell className="text-right text-xs tabular-nums">{bytes(p.bytes)}</TableCell>
                <TableCell className="text-right">
                  <Button size="sm" variant="outline" onClick={() => setConfirmar({ p, acao: 'voltar' })}>
                    <History className="h-4 w-4" /> Voltar
                  </Button>{' '}
                  <Button size="sm" variant="ghost" aria-label="Apagar o ponto" onClick={() => setConfirmar({ p, acao: 'apagar' })}>
                    <Trash2 className="h-4 w-4" />
                  </Button>
                </TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      )}
      <Dialog open={confirmar !== null} onOpenChange={(v) => !v && setConfirmar(null)}>
        <DialogContent>
          {confirmar && (
            <>
              <DialogHeader>
                <DialogTitle>{confirmar.acao === 'voltar' ? 'Voltar a este ponto?' : 'Apagar este ponto?'}</DialogTitle>
                <DialogDescription>
                  {confirmar.acao === 'voltar'
                    ? `A tarefa volta a ter as ${confirmar.p.experiencias} experiências e os ajustes de ${dataHora(confirmar.p.instante_ms)}. O estado de agora vira um ponto antes, para você poder desfazer. As decisões em aberto são descartadas.`
                    : 'O ponto some e não dá para voltar a ele. O aprendizado de agora não muda.'}
                </DialogDescription>
              </DialogHeader>
              <DialogFooter>
                <Button variant="outline" onClick={() => setConfirmar(null)}>
                  Cancelar
                </Button>
                {confirmar.acao === 'voltar' ? (
                  <Button onClick={() => void fazer(() => api.voltarPonto(modelo, tarefa, confirmar.p.id), 'A tarefa voltou ao ponto.')}>Voltar</Button>
                ) : (
                  <Button variant="destructive" onClick={() => void fazer(() => api.apagarPonto(modelo, tarefa, confirmar.p.id), 'Ponto apagado.')}>
                    Apagar
                  </Button>
                )}
              </DialogFooter>
            </>
          )}
        </DialogContent>
      </Dialog>
    </div>
  )
}
