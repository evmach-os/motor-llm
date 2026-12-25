// A tomada de cada emoção: a mesma frase com outra semente, até a pessoa gostar de uma.
import { useEffect, useRef, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { Check, Loader2, Shuffle, Volume2 } from 'lucide-react'
import { Badge, Button } from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import type { EstadoVoz, VozSalva } from '@/api/tipos'
import { RotuloComAjuda } from '@/components/ajuda'
import { useComConsentimento } from '@/components/useComConsentimento'
import { ROTEIROS } from '@/lib/roteiros'

/** semente null = a que está valendo */
type Tomada = { url: string; modelo: string; semente: number | null }

export function Tomadas({ voz, estado, aoOuvir }: { voz: VozSalva; estado: EstadoVoz; aoOuvir?: (emocao: string) => void }) {
  const qc = useQueryClient()
  const [tomadas, setTomadas] = useState<Record<string, Tomada>>({})
  const [gerando, setGerando] = useState('')
  const [erro, setErro] = useState('')
  const corte = useRef<AbortController | null>(null)
  const urls = useRef<string[]>([])
  const { rodar, dialogo } = useComConsentimento()
  useEffect(
    () => () => {
      corte.current?.abort()
      urls.current.forEach((u) => URL.revokeObjectURL(u))
    },
    [],
  )
  // as emoções com gravação; numa voz só de provedor, todas
  const gravadas = estado.emocoes.filter((e) => (voz.referencias[e] ?? []).length > 0)
  const emocoes = gravadas.length > 0 ? gravadas : estado.emocoes
  const ouvir = async (emocao: string, semente: number | null) => {
    setErro('')
    setGerando(emocao)
    const c = new AbortController()
    corte.current = c
    try {
      await rodar(async () => {
        const r = await api.testarVoz({ texto: ROTEIROS[emocao] ?? ROTEIROS.neutra, voz: voz.id, emocao, intensidade: estado.intensidade_padrao, modelo: '', semente: semente ?? undefined }, c.signal)
        const url = URL.createObjectURL(r.audio)
        urls.current.push(url)
        setTomadas((t) => ({ ...t, [emocao]: { url, modelo: r.modelo, semente } }))
        aoOuvir?.(emocao)
      })
    } catch (e) {
      if (!c.signal.aborted) setErro(mensagemDeErro(e))
    } finally {
      setGerando('')
    }
  }
  const usar = async (emocao: string, t: Tomada) => {
    if (t.semente === null) return
    setErro('')
    try {
      await api.escolherTomada(voz.id, t.modelo, emocao, t.semente)
      setTomadas((x) => ({ ...x, [emocao]: { ...t, semente: null } }))
      await qc.invalidateQueries({ queryKey: ['voz'] })
    } catch (e) {
      setErro(mensagemDeErro(e))
    }
  }
  return (
    <div className="space-y-2 rounded-md border border-border p-3">
      <RotuloComAjuda
        titulo="Tomadas"
        paraQueServe="O modelo interpreta a mesma frase de um jeito diferente a cada tomada. A escolhida vale para todas as falas dessa emoção com o mesmo modelo."
        comoConfigurar="Ouça cada emoção. Se sair picotada, aguda ou estranha, clique em “Outra tomada” até gostar e depois em “Usar esta”."
        exemplo="A neutra pode ficar com a tomada padrão e a alegre com outra."
        atencao="Num modelo online, cada tomada é cobrada na sua conta. A Azure ignora a tomada."
      >
        tomadas por emoção
      </RotuloComAjuda>
      <ul className="space-y-2">
        {emocoes.map((e) => {
          const t = tomadas[e]
          return (
            <li key={e} className="flex flex-wrap items-center gap-2 text-sm">
              <span className="w-24">{e}</span>
              <Button variant="outline" size="sm" disabled={gerando !== ''} onClick={() => void ouvir(e, null)} aria-label={`Ouvir a tomada atual: ${e}`}>
                {gerando === e ? <Loader2 className="h-4 w-4 animate-spin" /> : <Volume2 className="h-4 w-4" />} Ouvir
              </Button>
              <Button variant="outline" size="sm" disabled={gerando !== ''} onClick={() => void ouvir(e, 1 + Math.floor(Math.random() * 999_999))} aria-label={`Outra tomada: ${e}`}>
                <Shuffle className="h-4 w-4" /> Outra tomada
              </Button>
              {t && <audio key={t.url} src={t.url} controls autoPlay className="h-8" />}
              {t && t.semente !== null && (
                <Button size="sm" onClick={() => void usar(e, t)}>
                  <Check className="h-4 w-4" /> Usar esta
                </Button>
              )}
              {t && t.semente === null && <span className="text-muted-foreground">em uso ({t.modelo})</span>}
              {!t && Object.values(voz.sementes).some((s) => s[e] !== undefined) && <Badge variant="outline">escolhida</Badge>}
            </li>
          )
        })}
      </ul>
      {erro && <p className="text-sm text-destructive">{erro}</p>}
      {dialogo}
    </div>
  )
}
