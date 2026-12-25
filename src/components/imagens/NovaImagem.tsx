// O formulário da imagem: modo, modelo, positivo, negativo, imagens de entrada e os ajustes. O estado mora na página, porque
// a galeria também o preenche ("usar como entrada", "repetir").
import { useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { ImagePlus, Loader2, Sparkles, X } from 'lucide-react'
import { Button, Card, CardContent, CardHeader, CardTitle, Field, FieldGrid, Input, SelectField, Tabs, TabsList, TabsTrigger, Textarea } from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import type { ModeloImagem, ModoImagem, PedidoImagem } from '@/api/tipos'
import { RotuloComAjuda } from '@/components/ajuda'
import { sugerido } from '@/components/modelos/abas'
import { MODOS, fazModo, lerImagem, tamanhoPara, type Entrada } from './pedido'

const TAMANHOS = [
  { nome: 'quadrada', l: 1024, a: 1024 },
  { nome: 'retrato', l: 832, a: 1216 },
  { nome: 'paisagem', l: 1216, a: 832 },
  { nome: 'larga', l: 1344, a: 768 },
  { nome: 'pequena (mais rápida)', l: 768, a: 768 },
]

function Imagens({ entradas, maximo, aoMudar }: { entradas: Entrada[]; maximo: number; aoMudar: (e: Entrada[]) => void }) {
  const [erro, setErro] = useState('')
  const pegar = async (arquivos: FileList | null) => {
    setErro('')
    const livres = [...(arquivos ?? [])].slice(0, maximo - entradas.length)
    if (livres.some((f) => f.size > 60 << 20)) return setErro('Cada imagem pode ter até 60 MB.')
    try {
      const novas = await Promise.all(livres.map((f) => lerImagem(f, f.name)))
      if (novas.length) aoMudar([...entradas, ...novas])
    } catch {
      setErro('Não deu para abrir a imagem. Use PNG, JPEG ou WebP.')
    }
  }
  return (
    <div className="space-y-1">
      <p className="text-sm font-medium">{maximo > 1 ? `Imagens de entrada (até ${maximo})` : 'Imagem de entrada'}</p>
      <div className="flex flex-wrap gap-3">
        {entradas.map((e, i) => (
          <div key={`${i}-${e.nome}`} className="relative rounded-md border border-border p-1">
            <img src={e.url} alt={e.nome} title={`${e.nome} · ${e.largura} × ${e.altura}`} className="h-28 w-28 rounded object-contain" />
            <p className="w-28 truncate text-center text-xs text-muted-foreground">{maximo > 1 ? `imagem ${i + 1}` : `${e.largura} × ${e.altura}`}</p>
            <Button size="sm" variant="secondary" className="absolute right-1 top-1 h-7 w-7 p-0" aria-label={`Tirar ${e.nome}`} onClick={() => aoMudar(entradas.filter((_, j) => j !== i))}>
              <X className="h-4 w-4" />
            </Button>
          </div>
        ))}
        {entradas.length < maximo && (
          <label
            className="flex min-h-28 min-w-52 flex-1 cursor-pointer flex-col items-center justify-center gap-1 rounded-md border border-dashed border-border p-4 text-sm text-muted-foreground focus-within:ring-2 focus-within:ring-ring hover:bg-muted/40"
            onDragOver={(e) => e.preventDefault()}
            onDrop={(e) => {
              e.preventDefault()
              void pegar(e.dataTransfer.files)
            }}
          >
            <ImagePlus className="h-5 w-5" /> clique ou solte aqui
            <span className="text-xs">PNG, JPEG ou WebP</span>
            <input
              type="file"
              multiple={maximo > 1}
              accept="image/png,image/jpeg,image/webp"
              className="sr-only"
              aria-label="Imagem de entrada"
              onChange={(e) => {
                void pegar(e.target.files)
                e.target.value = ''
              }}
            />
          </label>
        )}
      </div>
      {erro && <p className="text-sm text-destructive">{erro}</p>}
    </div>
  )
}

function Numero({ valor, min, max, passo = 1, aoMudar, ...resto }: { valor: number; min: number; max: number; passo?: number; aoMudar: (n: number) => void; disabled?: boolean; 'aria-label': string }) {
  // o texto solto deixa apagar o campo e digitar de novo; o valor só muda quando é um número que serve
  const [texto, setTexto] = useState<string | null>(null)
  return (
    <Input
      {...resto}
      type="number"
      min={min}
      max={max}
      step={passo}
      value={texto ?? valor}
      onChange={(e) => {
        setTexto(e.target.value)
        const n = Number(e.target.value)
        if (e.target.value !== '' && n >= min && n <= max) aoMudar(n)
      }}
      onBlur={() => setTexto(null)}
    />
  )
}

export function NovaImagem({
  modelos,
  pedido: p,
  aoMudar,
  entradas,
  aoMudarEntradas,
  aoCriar,
}: {
  modelos: ModeloImagem[]
  pedido: PedidoImagem
  aoMudar: (p: PedidoImagem) => void
  entradas: Entrada[]
  aoMudarEntradas: (e: Entrada[]) => void
  aoCriar: (id: string) => void
}) {
  const qc = useQueryClient()
  const [erro, setErro] = useState('')
  const [ocupado, setOcupado] = useState(false)
  const m = modelos.find((x) => x.id === p.modelo) ?? modelos[0]
  const servem = modelos.filter((x) => fazModo(x, p.modo) && (x.baixado || x.id === m.id || sugerido(x.id)))
  const maximo = p.modo === 'texto' ? 0 : p.modo === 'imagem' ? 1 : m.referencias
  const usadas = entradas.slice(0, maximo)

  const trocarModelo = (novo: ModeloImagem, modo: ModoImagem = p.modo) => {
    // o texto sugerido (Pony) entra e sai com o modelo, sem mexer no que a pessoa escreveu
    const sem = (t: string, sugerido: string) => (sugerido && t.startsWith(sugerido.trim()) ? t.slice(sugerido.trim().length).trimStart() : t)
    const positivo = sem(p.positivo, m.positivo_sugerido)
    const negativo = p.negativo === m.negativo_sugerido ? '' : p.negativo
    const e = modo === 'texto' ? undefined : entradas[0]
    aoMudar({
      ...p,
      modo,
      modelo: novo.id,
      positivo: novo.positivo_sugerido + positivo,
      negativo: negativo || novo.negativo_sugerido,
      passos: novo.passos,
      guia: novo.guia,
      forca: novo.forca_padrao || p.forca,
      ...(e ? tamanhoPara(e, novo) : { largura: novo.largura, altura: novo.altura }),
    })
  }
  const trocarModo = (modo: ModoImagem) => {
    const lista = modelos.filter((x) => fazModo(x, modo))
    if (lista.includes(m)) return aoMudar({ ...p, modo, ...(modo !== 'texto' && entradas[0] ? tamanhoPara(entradas[0], m) : {}) })
    const outro = lista.find((x) => x.baixado) ?? lista[0]
    if (outro) trocarModelo(outro, modo)
  }
  const mudarEntradas = (e: Entrada[]) => {
    aoMudarEntradas(e)
    // a imagem que sai acompanha a forma da que entra
    if (e[0] && e[0] !== entradas[0]) aoMudar({ ...p, ...tamanhoPara(e[0], m) })
  }

  const tamanho = TAMANHOS.find((t) => t.l === p.largura && t.a === p.altura)
  const falta = !p.positivo.trim() || p.positivo.trim() === m.positivo_sugerido.trim() ? 'Escreva o que você quer ver.' : maximo > 0 && !usadas.length ? 'Escolha a imagem de entrada.' : !m.baixado ? `O ${m.nome} ainda não foi baixado: use “Gerenciar modelos”.` : ''

  const gerar = async () => {
    setErro('')
    setOcupado(true)
    try {
      const t = await api.criarImagem({ ...p, modelo: m.id, negativo: m.negativo ? p.negativo : '' }, usadas.map((e) => e.url))
      await qc.invalidateQueries({ queryKey: ['imagens'] })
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
        <CardTitle className="text-base">Nova imagem</CardTitle>
      </CardHeader>
      <CardContent className="space-y-4">
        <Tabs value={p.modo} onValueChange={(v) => trocarModo(v as ModoImagem)}>
          <TabsList className="h-auto flex-wrap">
            {MODOS.map((x) => (
              <TabsTrigger key={x.value} value={x.value}>
                {x.label}
              </TabsTrigger>
            ))}
          </TabsList>
        </Tabs>
        <Field label="modelo" hint={`${m.descricao} Licença: ${m.resumo_licenca}.`}>
          <SelectField
            value={m.id}
            onChange={(v) => {
              const novo = modelos.find((x) => x.id === v)
              if (novo) trocarModelo(novo)
            }}
            options={servem.map((x) => ({ value: x.id, label: x.nome, hint: x.baixado ? 'baixado' : 'não baixado' }))}
            aria-label="Modelo"
          />
        </Field>
        {maximo > 0 && <Imagens entradas={usadas} maximo={maximo} aoMudar={mudarEntradas} />}
        {p.modo === 'imagem' && (
          <Field label={`força da mudança: ${Math.round(p.forca * 100)}%`} hint="Pouca força mantém a imagem e só retoca; muita força guarda só a composição.">
            <input type="range" min={0.05} max={1} step={0.05} value={p.forca} onChange={(e) => aoMudar({ ...p, forca: Number(e.target.value) })} className="w-full accent-primary" aria-label="Força da mudança" />
          </Field>
        )}
        <Field label={p.modo === 'referencia' ? 'o que mudar (prompt positivo)' : 'o que você quer ver (prompt positivo)'} hint={m.dica}>
          <Textarea
            value={p.positivo}
            onChange={(e) => aoMudar({ ...p, positivo: e.target.value })}
            rows={4}
            placeholder={p.modo === 'referencia' ? 'troque o fundo por uma praia ao entardecer e mantenha o resto igual' : 'um farol branco numa falésia ao entardecer, mar agitado, fotografia'}
            aria-label="Prompt positivo"
          />
        </Field>
        <Field
          label="o que evitar (prompt negativo)"
          hint={m.negativo ? 'Palavras soltas do que não deve aparecer.' : `O ${m.nome} não usa prompt negativo: ele foi treinado para poucos passos com a guia em 1. Diga no positivo o que você quer ver.`}
        >
          <Textarea value={m.negativo ? p.negativo : ''} disabled={!m.negativo} onChange={(e) => aoMudar({ ...p, negativo: e.target.value })} rows={2} placeholder={m.negativo ? 'borrado, texto, marca d’água' : 'desligado neste modelo'} aria-label="Prompt negativo" />
        </Field>
        <FieldGrid columns={2}>
          <Field label="tamanho">
            <SelectField
              value={tamanho?.nome ?? 'outro'}
              onChange={(v) => {
                const t = TAMANHOS.find((x) => x.nome === v)
                if (t) aoMudar({ ...p, largura: t.l, altura: t.a })
              }}
              options={[...TAMANHOS.map((t) => ({ value: t.nome, label: t.nome, hint: `${t.l} × ${t.a}` })), ...(tamanho ? [] : [{ value: 'outro', label: 'outro', hint: `${p.largura} × ${p.altura}` }])]}
              aria-label="Tamanho"
            />
          </Field>
          <Field label="largura × altura" hint={`de 256 a 2048, em múltiplos de ${m.multiplo}`}>
            <div className="flex items-center gap-2">
              <Numero valor={p.largura} min={256} max={2048} passo={m.multiplo} aoMudar={(largura) => aoMudar({ ...p, largura })} aria-label="Largura" />
              ×
              <Numero valor={p.altura} min={256} max={2048} passo={m.multiplo} aoMudar={(altura) => aoMudar({ ...p, altura })} aria-label="Altura" />
            </div>
          </Field>
          <Field
            label={
              <RotuloComAjuda titulo="Passos" paraQueServe="Quantas vezes o modelo melhora a imagem antes de entregar." comoConfigurar={`O padrão do ${m.nome} é ${m.passos}. Mais passos demoram mais e, depois de certo ponto, quase não mudam nada.`} exemplo="Metade dos passos serve para testar uma ideia depressa.">
                passos
              </RotuloComAjuda>
            }
            hint={m.passos_fixos ? 'fixos neste modelo' : undefined}
          >
            <Numero valor={m.passos_fixos ? m.passos : p.passos} min={1} max={100} disabled={m.passos_fixos} aoMudar={(v) => aoMudar({ ...p, passos: Math.round(v) })} aria-label="Passos" />
          </Field>
          <Field
            label={
              <RotuloComAjuda titulo="Guia" paraQueServe="O quanto a imagem obedece ao texto (em outros programas, CFG)." comoConfigurar={`O padrão do ${m.nome} é ${m.guia}. Alta demais, a imagem fica dura e saturada.`} exemplo="Se o modelo ignora parte do pedido, suba um ponto.">
                guia
              </RotuloComAjuda>
            }
            hint={m.negativo ? undefined : 'fixa neste modelo'}
          >
            <Numero valor={m.negativo ? p.guia : m.guia} min={1} max={20} passo={0.5} disabled={!m.negativo} aoMudar={(guia) => aoMudar({ ...p, guia })} aria-label="Guia" />
          </Field>
          <Field label="semente (opcional)" hint="a mesma semente repete a imagem; vazio = sorteada">
            <Input
              type="number"
              min={0}
              value={p.semente ?? ''}
              placeholder="sorteada"
              onChange={(e) => aoMudar({ ...p, semente: e.target.value === '' ? null : Math.min(2147483639, Math.max(0, Math.floor(Number(e.target.value)))) })}
              aria-label="Semente"
            />
          </Field>
          <Field label="quantas imagens" hint="de 1 a 8">
            <Numero valor={p.quantidade} min={1} max={8} aoMudar={(v) => aoMudar({ ...p, quantidade: Math.round(v) })} aria-label="Quantas imagens" />
          </Field>
        </FieldGrid>
        {erro && <p className="text-sm text-destructive">{erro}</p>}
        <div className="flex flex-wrap items-center gap-3">
          <Button onClick={() => void gerar()} disabled={ocupado || !!falta}>
            {ocupado ? <Loader2 className="h-4 w-4 animate-spin" /> : <Sparkles className="h-4 w-4" />} Gerar
          </Button>
          <span className="text-sm text-muted-foreground">{falta || 'Sem custo; nada sai do computador.'}</span>
        </div>
      </CardContent>
    </Card>
  )
}
