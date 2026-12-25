// As gravações salvas de uma voz: ouvir, apagar e corrigir o texto. O texto precisa ser exatamente o que se ouve: se for
// maior que o áudio, o modelo local fala a sobra antes da frase pedida.
import { useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { Ear, Loader2, Pencil, Trash2 } from 'lucide-react'
import { Button, Textarea } from '@evmach/ui'
import { api, mensagemDeErro, urlReferencia } from '@/api/cliente'
import type { EstadoVoz, VozSalva } from '@/api/tipos'

export function Referencias({ v, estado }: { v: VozSalva; estado: EstadoVoz }) {
  const qc = useQueryClient()
  const [ouvidos, setOuvidos] = useState<Record<string, { ouvido: string; difere: boolean; repete: boolean }>>({})
  const [editando, setEditando] = useState<{ id: string; texto: string } | null>(null)
  const [ocupado, setOcupado] = useState(false)
  const [erro, setErro] = useState('')
  const fazer = async (f: () => Promise<unknown>) => {
    setErro('')
    setOcupado(true)
    try {
      await f()
      await qc.invalidateQueries({ queryKey: ['voz'] })
    } catch (e) {
      setErro(mensagemDeErro(e))
    } finally {
      setOcupado(false)
    }
  }
  const conferir = async () => setOuvidos(Object.fromEntries((await api.conferirReferencias(v.id)).map((o) => [o.id, o])))
  const corrigir = async (id: string, texto: string) => {
    await api.corrigirReferencia(v.id, id, texto)
    setEditando(null)
    setOuvidos((o) => Object.fromEntries(Object.entries(o).filter(([k]) => k !== id)))
  }
  const l = estado.emocoes.flatMap((e) => (v.referencias[e] ?? []).map((r) => ({ ...r, emocao: e })))
  if (l.length === 0) return null
  const conferidos = Object.values(ouvidos)
  return (
    <div className="space-y-2">
      {l.map((r) => (
        <div key={r.id} className="flex flex-wrap items-center gap-2 text-sm">
          <span className="w-20">{r.emocao}</span>
          <audio controls preload="none" src={urlReferencia(v.id, r.id)} className="h-8" />
          <Button variant="ghost" size="sm" aria-label={`Corrigir o texto da gravação ${r.emocao}`} title="Corrigir o texto" onClick={() => setEditando({ id: r.id, texto: r.transcricao })}>
            <Pencil className="h-4 w-4" />
          </Button>
          <Button variant="ghost" size="sm" aria-label={`Apagar a gravação ${r.emocao}: ${r.transcricao}`} disabled={ocupado} onClick={() => void fazer(() => api.apagarReferencia(v.id, r.id))}>
            <Trash2 className="h-4 w-4" />
          </Button>
          {editando?.id === r.id ? (
            <div className="w-full space-y-2">
              <Textarea rows={3} maxLength={1000} value={editando.texto} onChange={(e) => setEditando({ id: r.id, texto: e.target.value })} aria-label="O que é dito na gravação" />
              <p className="text-xs text-muted-foreground">Escreva só o que se ouve, até onde o áudio vai.</p>
              <Button size="sm" disabled={ocupado || !editando.texto.trim()} onClick={() => void fazer(() => corrigir(r.id, editando.texto))}>
                Gravar texto
              </Button>{' '}
              <Button size="sm" variant="outline" onClick={() => setEditando(null)}>
                Cancelar
              </Button>
            </div>
          ) : (
            <span className="w-full text-xs text-muted-foreground">
              “{r.transcricao}” · {r.origem} · {r.licenca}
            </span>
          )}
          {ouvidos[r.id]?.repete && (
            <p className="w-full text-xs text-warning">
              Esta gravação só repete a mesma frase, e a voz pode falar mais uma antes da sua. Importe de novo as gravações (o programa agora mistura frases diferentes) e apague esta.
            </p>
          )}
          {ouvidos[r.id]?.difere && (
            <div className="w-full space-y-1 text-xs text-warning">
              <p>O texto não bate com o áudio, e a voz pode falar a sobra antes da sua frase. O que se ouve: “{ouvidos[r.id].ouvido}”</p>
              <Button size="sm" variant="outline" disabled={ocupado || !ouvidos[r.id].ouvido} onClick={() => void fazer(() => corrigir(r.id, ouvidos[r.id].ouvido))}>
                Usar o que se ouve
              </Button>
            </div>
          )}
        </div>
      ))}
      <Button
        size="sm"
        variant="outline"
        disabled={ocupado || !estado.transcreve}
        title={estado.transcreve ? undefined : 'Baixe um modelo de fala para texto, na tela Modelos'}
        onClick={() => void fazer(conferir)}
      >
        {ocupado ? <Loader2 className="h-4 w-4 animate-spin" /> : <Ear className="h-4 w-4" />} Conferir os textos
      </Button>
      {conferidos.length > 0 && conferidos.every((o) => !o.difere && !o.repete) && <p className="text-xs text-success">Os textos batem com os áudios.</p>}
      {erro && <p className="text-sm text-destructive">{erro}</p>}
    </div>
  )
}
