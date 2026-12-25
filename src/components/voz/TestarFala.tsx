// Testar uma frase: a voz, a emoção e a intensidade. O áudio só existe nesta tela; nada é gravado.
import { useEffect, useRef, useState } from 'react'
import { Loader2, Square, Volume2 } from 'lucide-react'
import { Button, Card, CardContent, CardHeader, CardTitle, Field, SelectField, Slider, Textarea } from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import type { EstadoVoz } from '@/api/tipos'
import { RotuloComAjuda } from '@/components/ajuda'
import { useComConsentimento } from '@/components/useComConsentimento'
import { ms } from '@/lib/formato'

export function TestarFala({ estado }: { estado: EstadoVoz }) {
  const [texto, setTexto] = useState('Que bom que você voltou. Achei que ia ter que resolver tudo sozinha.')
  const [voz, setVoz] = useState('')
  const [modelo, setModelo] = useState('')
  const [emocao, setEmocao] = useState('neutra')
  const [intensidade, setIntensidade] = useState(estado.intensidade_padrao)
  const [erro, setErro] = useState('')
  const [falando, setFalando] = useState(false)
  const [fala, setFala] = useState<{ url: string; modelo: string; doCache: boolean; primeiroMs: number } | null>(null)
  const parar = useRef<AbortController | null>(null)
  const { rodar, dialogo } = useComConsentimento()
  // o endereço do áudio segura a memória até ser solto
  useEffect(() => () => void (fala && URL.revokeObjectURL(fala.url)), [fala])
  useEffect(() => () => parar.current?.abort(), [])

  const falar = async () => {
    setErro('')
    setFalando(true)
    const corte = new AbortController()
    parar.current = corte
    try {
      await rodar(async () => {
        const r = await api.testarVoz({ texto, voz, emocao, intensidade, modelo }, corte.signal)
        setFala({ url: URL.createObjectURL(r.audio), modelo: r.modelo, doCache: r.doCache, primeiroMs: r.primeiroMs })
      })
    } catch (e) {
      if (!corte.signal.aborted) setErro(mensagemDeErro(e))
    } finally {
      setFalando(false)
    }
  }
  const padrao = estado.vozes.find((v) => v.padrao)
  const usado = estado.modelos.find((m) => m.nome === (modelo || estado.em_uso))
  return (
    <Card>
      <CardHeader className="pb-2">
        <CardTitle className="text-base">Testar uma frase</CardTitle>
      </CardHeader>
      <CardContent className="space-y-3">
        <Textarea value={texto} onChange={(e) => setTexto(e.target.value)} rows={2} maxLength={estado.max_caracteres} aria-label="Frase" />
        <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-4">
          <Field label="voz (só neste teste)">
            <SelectField className="w-full" value={voz} onChange={setVoz} emptyOption={padrao ? `a padrão (${padrao.nome})` : '(nenhuma ainda)'} options={estado.vozes.map((v) => ({ value: v.id, label: v.nome }))} aria-label="Voz" />
          </Field>
          <Field label="modelo (só neste teste)">
            <SelectField
              className="w-full"
              value={modelo}
              onChange={setModelo}
              emptyOption="o padrão"
              options={estado.modelos.map((m) => ({ value: m.nome, label: m.nome, hint: m.pronto ? undefined : m.motivo }))}
              aria-label="Modelo"
            />
          </Field>
          <Field label="emoção">
            <SelectField className="w-full" value={emocao} onChange={setEmocao} options={estado.emocoes.map((e) => ({ value: e, label: e }))} aria-label="Emoção" />
          </Field>
          <Field
            label={
              <RotuloComAjuda
                titulo="Intensidade"
                paraQueServe="Quanto a emoção aparece na fala."
                comoConfigurar="Comece no padrão (40%), que é contido. Suba só em momentos fortes: interpretação exagerada soa falsa."
                exemplo="“Raiva” a 20% é irritação; a 90%, um grito."
                atencao="Os provedores entendem palavras, não números: abaixo de 34% vira “levemente” e a partir de 75%, “muito”. A Azure ignora a intensidade."
              >
                intensidade: {Math.round(intensidade * 100)}%
              </RotuloComAjuda>
            }
          >
            <Slider value={Math.round(intensidade * 100)} min={5} max={100} step={5} onChange={(v) => setIntensidade(v / 100)} disabled={emocao === 'neutra'} aria-label="Intensidade" />
          </Field>
        </div>
        {usado && !usado.emocoes && emocao !== 'neutra' && <p className="text-xs text-warning">O {usado.nome} não interpreta emoções: a fala sai neutra.</p>}
        <div className="flex flex-wrap items-center gap-3">
          {falando ? (
            <Button variant="outline" onClick={() => parar.current?.abort()}>
              <Loader2 className="h-4 w-4 animate-spin" /> <Square className="h-4 w-4" /> Parar
            </Button>
          ) : (
            <Button onClick={() => void falar()} disabled={texto.trim() === ''}>
              <Volume2 className="h-4 w-4" /> Falar
            </Button>
          )}
          {fala && (
            <>
              <audio key={fala.url} src={fala.url} controls autoPlay />
              <span className="text-xs text-muted-foreground">
                {fala.modelo} · {fala.doCache ? 'repetida da memória' : `1º áudio em ${ms(fala.primeiroMs)}`}
              </span>
            </>
          )}
        </div>
        {erro && <p className="text-sm text-destructive">{erro}</p>}
      </CardContent>
      {dialogo}
    </Card>
  )
}
