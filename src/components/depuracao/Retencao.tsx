// O que a depuração guarda das chamadas online: ligar/desligar o conteúdo, por quanto tempo, e limpar.
import { useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { ShieldCheck, Trash2 } from 'lucide-react'
import { Button, CheckboxField, Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, Field, FieldGrid, Input } from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import { registro } from '@/api/registro'
import type { RetencaoOnline } from '@/api/tipos'
import { RotuloComAjuda } from '@/components/ajuda'
import { bytes } from '@/lib/formato'

export function BotaoRetencao() {
  const qc = useQueryClient()
  const { data } = useQuery({ queryKey: ['retencao-online'], queryFn: api.retencaoOnline })
  const [aberto, setAberto] = useState(false)
  const [r, setR] = useState<RetencaoOnline | null>(null)
  const [msg, setMsg] = useState<{ ok: boolean; texto: string } | null>(null)
  const atual = r ?? data?.retencao
  const fazer = async (f: () => Promise<string>) => {
    setMsg(null)
    try {
      const texto = await f()
      await registro.recarregar()
      await qc.invalidateQueries({ queryKey: ['retencao-online'] })
      await qc.invalidateQueries({ queryKey: ['chamadas-online'] })
      qc.removeQueries({ queryKey: ['chamada-online'] })
      setMsg({ ok: true, texto })
    } catch (e) {
      setMsg({ ok: false, texto: mensagemDeErro(e) })
    }
  }
  const n = (v: string) => Math.max(0, Math.floor(Number(v) || 0))
  return (
    <>
      <Button variant="outline" onClick={() => setAberto(true)}>
        <ShieldCheck className="h-4 w-4" /> O que fica guardado
      </Button>
      <Dialog open={aberto} onOpenChange={setAberto}>
        <DialogContent className="max-w-2xl">
          <DialogHeader>
            <DialogTitle>Chamadas online: o que fica guardado</DialogTitle>
            <DialogDescription>
              Em dados\online\chamadas, só neste computador. As chaves e os cabeçalhos de autorização nunca são gravados.
              {data && ` Agora: ${data.chamadas} ${data.chamadas === 1 ? 'chamada' : 'chamadas'}, ${bytes(data.bytes)}.`}
            </DialogDescription>
          </DialogHeader>
          {atual && (
            <div className="space-y-3">
              <CheckboxField
                label={
                  <RotuloComAjuda
                    titulo="Guardar o conteúdo"
                    paraQueServe="Guarda os prompts, as respostas, as imagens e os eventos do streaming de cada chamada online, para você ver o que aconteceu."
                    comoConfigurar="Desligue se não quer que nada do que foi dito fique no disco. Os tempos, tokens, códigos e cabeçalhos continuam guardados."
                    exemplo="Desligado, a Depuração mostra que a chamada levou 2,1 s e gastou 300 tokens, mas não mostra a pergunta."
                    atencao="Desligar apaga na hora o conteúdo que já estava guardado. Os arquivos dados\registros\*.jsonl gravados por versões anteriores do motor não são alterados: podem conter pedidos online antigos."
                  >
                    guardar prompts, respostas e eventos
                  </RotuloComAjuda>
                }
                checked={atual.conteudo}
                onChange={(v) => setR({ ...atual, conteudo: v })}
              />
              <FieldGrid columns={3}>
                <Field label="guardar por (dias)">
                  <Input type="number" min={1} max={90} value={atual.dias} onChange={(e) => setR({ ...atual, dias: n(e.target.value) })} />
                </Field>
                <Field label="no máximo (chamadas)">
                  <Input type="number" min={10} max={5000} value={atual.max_chamadas} onChange={(e) => setR({ ...atual, max_chamadas: n(e.target.value) })} />
                </Field>
                <Field label="no máximo (MB)">
                  <Input type="number" min={10} max={5000} value={atual.max_mb} onChange={(e) => setR({ ...atual, max_mb: n(e.target.value) })} />
                </Field>
              </FieldGrid>
              {msg && <p className={msg.ok ? 'text-sm text-success' : 'text-sm text-destructive'}>{msg.texto}</p>}
            </div>
          )}
          <DialogFooter className="gap-2">
            <Button variant="destructive" onClick={() => void fazer(async () => `${(await api.limparChamadas()).apagadas} chamadas apagadas.`)}>
              <Trash2 className="h-4 w-4" /> Apagar tudo agora
            </Button>
            <Button
              disabled={!r}
              onClick={() =>
                void fazer(async () => {
                  if (r) await api.gravarRetencaoOnline(r)
                  setR(null)
                  return 'Gravado.'
                })
              }
            >
              Gravar
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  )
}
