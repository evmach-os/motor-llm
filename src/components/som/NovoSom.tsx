// O formulário de música e efeitos: a descrição, a letra, a duração, o ritmo, o tom e a emenda para repetir.
import { useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { Music } from 'lucide-react'
import { Button, Card, CardContent, CardHeader, CardTitle, CheckboxField, Field, Input, SelectField, Tabs, TabsList, TabsTrigger, Textarea } from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import type { ModeloSom, PedidoSom, TipoSom } from '@/api/tipos'
import { falta, faz, inicial, maximo, TONS } from './pedido'

const EXEMPLO: Record<TipoSom, string> = {
  musica: 'trilha de taverna medieval, alaúde e flauta, alegre, ritmo de dança',
  efeito: 'heavy wooden door creaking open, then slamming shut, stone hall echo',
}

function Numero({ valor, min, max, passo = 1, vazio, aoMudar, rotulo }: { valor: number; min: number; max: number; passo?: number; vazio?: string; aoMudar: (n: number) => void; rotulo: string }) {
  // o texto solto deixa apagar o campo e digitar de novo; o valor só muda quando é um número que serve
  const [texto, setTexto] = useState<string | null>(null)
  return (
    <Input
      type="number"
      aria-label={rotulo}
      min={min}
      max={max}
      step={passo}
      placeholder={vazio}
      value={texto ?? (vazio && !valor ? '' : valor)}
      onChange={(e) => {
        setTexto(e.target.value)
        const n = Number(e.target.value)
        if (vazio && e.target.value === '') aoMudar(0)
        else if (e.target.value !== '' && n >= min && n <= max) aoMudar(n)
      }}
      onBlur={() => setTexto(null)}
    />
  )
}

export function NovoSom({ modelos, pedido: p, aoMudar, aoCriar }: { modelos: ModeloSom[]; pedido: PedidoSom; aoMudar: (p: PedidoSom) => void; aoCriar: (id: string) => void }) {
  const qc = useQueryClient()
  const [erro, setErro] = useState('')
  const [ocupado, setOcupado] = useState(false)
  const servem = modelos.filter((m) => faz(m, p.tipo))
  const m = servem.find((x) => x.id === p.modelo) ?? servem[0]
  const musica = p.tipo === 'musica'
  const naoPode = falta(p, m)

  const gerar = async () => {
    setErro('')
    setOcupado(true)
    try {
      const t = await api.criarSom({ ...p, modelo: m.id, letra: m.letra ? p.letra : '' })
      await qc.invalidateQueries({ queryKey: ['som'] })
      aoCriar(t.id)
    } catch (e) {
      setErro(mensagemDeErro(e))
    } finally {
      setOcupado(false)
    }
  }

  return (
    <Card>
      <CardHeader className="pb-2">
        <CardTitle className="text-base">Novo som</CardTitle>
      </CardHeader>
      <CardContent className="space-y-4">
        <Tabs value={p.tipo} onValueChange={(v) => aoMudar({ ...inicial(modelos, v as TipoSom), semente: p.semente })}>
          <TabsList className="h-auto flex-wrap justify-start">
            <TabsTrigger value="musica">Música</TabsTrigger>
            <TabsTrigger value="efeito">Efeito sonoro</TabsTrigger>
          </TabsList>
        </Tabs>
        <Field label="modelo">
          <SelectField
            className="w-full"
            value={m.id}
            onChange={(id) => {
              const novo = servem.find((x) => x.id === id) ?? m
              aoMudar({ ...p, modelo: novo.id, segundos: Math.min(p.segundos, maximo(novo, p.repetir)) })
            }}
            options={servem.map((x) => ({ value: x.id, label: x.nome, hint: x.baixado ? undefined : 'ainda não baixado' }))}
            aria-label="Modelo"
          />
        </Field>
        <Field label={musica ? 'como é a música' : 'como é o som'}>
          <Textarea rows={3} value={p.prompt} onChange={(e) => aoMudar({ ...p, prompt: e.target.value })} placeholder={EXEMPLO[p.tipo]} aria-label="Descrição" />
        </Field>
        <p className="text-xs text-muted-foreground">{m.dica}</p>
        {musica && m.letra && (
          <Field label="letra (vazia = instrumental)">
            <Textarea rows={5} value={p.letra} onChange={(e) => aoMudar({ ...p, letra: e.target.value })} placeholder={'[verse]\n…\n[chorus]\n…'} aria-label="Letra" />
          </Field>
        )}
        <div className="grid gap-3 md:grid-cols-3">
          <Field label="duração (segundos)">
            <Numero rotulo="Duração em segundos" valor={p.segundos} min={m.segundos_min} max={maximo(m, p.repetir)} passo={musica ? 1 : 0.5} aoMudar={(segundos) => aoMudar({ ...p, segundos })} />
          </Field>
          {musica && (
            <>
              <Field label="ritmo (bpm)">
                <Numero rotulo="Batidas por minuto" valor={p.bpm} min={30} max={300} vazio="livre" aoMudar={(bpm) => aoMudar({ ...p, bpm })} />
              </Field>
              <Field label="tom">
                <SelectField className="w-full" value={p.tom} onChange={(tom) => aoMudar({ ...p, tom })} emptyOption="livre" options={TONS} aria-label="Tom" />
              </Field>
            </>
          )}
          <Field label="quantos">
            <Numero rotulo="Quantos sons" valor={p.quantidade} min={1} max={8} aoMudar={(quantidade) => aoMudar({ ...p, quantidade })} />
          </Field>
          <Field label="semente (vazia = sorteada)">
            <Input
              type="number"
              min={0}
              value={p.semente ?? ''}
              onChange={(e) => {
                const n = Number(e.target.value)
                aoMudar({ ...p, semente: e.target.value === '' || !Number.isInteger(n) || n < 0 ? null : n })
              }}
              aria-label="Semente"
            />
          </Field>
        </div>
        <CheckboxField label="Emendar o fim no começo, para tocar sem parar" checked={p.repetir} onChange={(repetir) => aoMudar({ ...p, repetir, segundos: Math.min(p.segundos, maximo(m, repetir)) })} />
        {p.repetir && musica && (
          <p className="text-xs text-muted-foreground">{p.bpm > 0 ? 'A duração é acertada para compassos inteiros de 4 tempos.' : 'Dica: com o ritmo definido, o trecho fecha em compassos inteiros e a emenda não tropeça.'}</p>
        )}
        {erro && <p className="text-sm text-destructive">{erro}</p>}
        <div className="flex flex-wrap items-center gap-3">
          <Button disabled={!!naoPode || ocupado} onClick={() => void gerar()}>
            <Music className="h-4 w-4" /> Gerar
          </Button>
          {naoPode && <span className="text-sm text-muted-foreground">{naoPode}</span>}
        </div>
      </CardContent>
    </Card>
  )
}
