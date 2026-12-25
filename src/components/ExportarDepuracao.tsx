// Exportar a depuração de um ou mais pedidos, escolhendo as partes (as categorias do "mostrar" da linha do
// tempo, a conversa e as métricas) e o formato (JSON ou Markdown). O motor grava o arquivo em
// dados\exportacoes — dentro da janela do app, o download do navegador não é confiável.
import { useMemo, useState } from 'react'
import { ClipboardCopy, Download, FolderOpen, Loader2, Save } from 'lucide-react'
import {
  Button,
  CheckboxField,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Field,
  Input,
  SelectField,
  cn,
} from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import type { Pedido } from '@/api/registro'
import { RotuloComAjuda } from '@/components/ajuda'
import { CATEGORIAS, CATEGORIAS_PADRAO, exportarJson, exportarMarkdown } from '@/lib/depuracao'
import { bytes, hora } from '@/lib/formato'

const NOME_CATEGORIA: Record<string, string> = {
  pedido: 'pedido',
  template: 'template',
  tokenizacao: 'tokenização',
  estado: 'estado (KV)',
  prefill: 'prefill',
  camada: 'camadas',
  precisao: 'precisão',
  token: 'tokens',
  online: 'online (pedido ao provedor)',
  ferramenta: 'ferramentas',
  fim: 'fim',
  erro: 'erro',
}

function resumo(p: Pedido): string {
  const ultima = p.mensagens[p.mensagens.length - 1]?.texto ?? ''
  return `${p.id} · ${p.origem || '?'} · ${p.modelo || '?'}${p.t ? ` · ${hora(p.t)}` : ''}${p.fim ? ` · ${p.fim.motivo}` : ''} — ${ultima.slice(0, 70)}`
}

export function ExportarDepuracao({ pedidos, atual, versaoMotor }: { pedidos: Pedido[]; atual: string; versaoMotor: string }) {
  const [aberto, setAberto] = useState(false)
  const [escolhidos, setEscolhidos] = useState<Set<string>>(new Set())
  const [filtro, setFiltro] = useState('')
  const [categorias, setCategorias] = useState<Set<string>>(new Set(CATEGORIAS_PADRAO))
  const [conversa, setConversa] = useState(true)
  const [metricas, setMetricas] = useState(true)
  const [formato, setFormato] = useState<'json' | 'md'>('md')
  const [ocupado, setOcupado] = useState(false)
  const [salvo, setSalvo] = useState<{ caminho: string; bytes: number } | null>(null)
  const [msg, setMsg] = useState<{ ok: boolean; texto: string } | null>(null)

  const visiveis = useMemo(() => {
    const f = filtro.trim().toLowerCase()
    return f ? pedidos.filter((p) => resumo(p).toLowerCase().includes(f)) : pedidos
  }, [pedidos, filtro])

  const abrir = () => {
    setEscolhidos(new Set(atual ? [atual] : []))
    setSalvo(null)
    setMsg(null)
    setAberto(true)
  }

  const conteudo = () => {
    const lista = pedidos.filter((p) => escolhidos.has(p.id))
    const escolha = { categorias, conversa, metricas }
    return formato === 'json' ? exportarJson(lista, escolha, versaoMotor) : exportarMarkdown(lista, escolha, versaoMotor)
  }

  const salvar = async () => {
    setMsg(null)
    setSalvo(null)
    setOcupado(true)
    try {
      setSalvo(await api.exportarDepuracao(formato, conteudo()))
    } catch (e) {
      setMsg({ ok: false, texto: mensagemDeErro(e) })
    } finally {
      setOcupado(false)
    }
  }

  const copiar = async () => {
    setMsg(null)
    try {
      await navigator.clipboard.writeText(conteudo())
      setMsg({ ok: true, texto: 'Copiado para a área de transferência.' })
    } catch {
      setMsg({ ok: false, texto: 'Não deu para copiar: use "Salvar arquivo".' })
    }
  }

  const alternar = (conjunto: Set<string>, valor: string, ligar: boolean) => {
    const n = new Set(conjunto)
    if (ligar) n.add(valor)
    else n.delete(valor)
    return n
  }

  const nada = escolhidos.size === 0

  return (
    <>
      <Button variant="outline" onClick={abrir} disabled={pedidos.length === 0}>
        <Download className="h-4 w-4" /> Exportar…
      </Button>
      <Dialog open={aberto} onOpenChange={setAberto}>
        {/* tamanho fixo: o diálogo não cresce com a lista; ela rola por dentro */}
        <DialogContent className="flex max-h-[85vh] w-[46rem] max-w-[calc(100vw-2rem)] flex-col">
          <DialogHeader>
            <DialogTitle>Exportar depuração</DialogTitle>
            <DialogDescription>Escolha os pedidos, as partes e o formato. O arquivo fica em dados\exportacoes, ao lado dos outros dados do app.</DialogDescription>
          </DialogHeader>
          <div className="min-h-0 flex-1 space-y-4 overflow-y-auto pr-1">
            <Field
              label={
                <RotuloComAjuda
                  titulo="Pedidos"
                  paraQueServe="Quais pedidos vão para o arquivo: um, alguns ou vários de uma vez, para trazer exemplos do que aconteceu."
                  comoConfigurar="Marque os pedidos na lista; o filtro procura no id, na origem, no modelo e no texto da pergunta."
                  exemplo="Filtre por “gemma” e clique em “todos os listados” para comparar as respostas do mesmo modelo."
                  atencao="Os pedidos guardam o que foi perguntado e respondido: confira antes de mandar o arquivo para alguém."
                >
                  pedidos ({escolhidos.size} de {pedidos.length})
                </RotuloComAjuda>
              }
            >
              <div className="space-y-2">
                <Input value={filtro} onChange={(e) => setFiltro(e.target.value)} placeholder="filtrar por id, origem, modelo ou texto" aria-label="Filtrar pedidos" />
                <div className="flex flex-wrap gap-2">
                  <Button type="button" size="sm" variant="outline" onClick={() => setEscolhidos(new Set(atual ? [atual] : []))}>
                    só o atual
                  </Button>
                  <Button type="button" size="sm" variant="outline" onClick={() => setEscolhidos(new Set([...escolhidos, ...visiveis.map((p) => p.id)]))}>
                    todos os listados ({visiveis.length})
                  </Button>
                  <Button type="button" size="sm" variant="outline" onClick={() => setEscolhidos(new Set())}>
                    nenhum
                  </Button>
                </div>
                <div className="max-h-56 overflow-y-auto rounded-md border border-border">
                  {visiveis.length === 0 && <p className="px-3 py-2 text-sm text-muted-foreground">nenhum pedido com esse filtro</p>}
                  {visiveis.map((p) => (
                    <label key={p.id} className={cn('flex cursor-pointer items-center gap-2 border-b border-border px-3 py-1.5 text-xs last:border-b-0 hover:bg-muted/60', p.id === atual && 'bg-muted/40')}>
                      <input type="checkbox" checked={escolhidos.has(p.id)} onChange={(e) => setEscolhidos(alternar(escolhidos, p.id, e.target.checked))} />
                      <span className="truncate">{resumo(p)}</span>
                    </label>
                  ))}
                </div>
              </div>
            </Field>

            <Field
              label={
                <RotuloComAjuda
                  titulo="O que entra"
                  paraQueServe="As partes de cada pedido que vão para o arquivo — as mesmas categorias do “mostrar” da linha do tempo, mais a conversa e as métricas."
                  comoConfigurar="Para mostrar o que aconteceu, a conversa, o template, as ferramentas e o fim costumam bastar. Tokens (com os candidatos) e camadas deixam o arquivo grande."
                  exemplo="Para relatar uma resposta estranha: conversa + template + tokens; o Markdown mostra cada token com a probabilidade e os 3 candidatos."
                >
                  o que entra
                </RotuloComAjuda>
              }
            >
              <div className="space-y-2">
                <div className="flex flex-wrap gap-x-4 gap-y-1">
                  <CheckboxField label="conversa (mensagens e resposta)" checked={conversa} onChange={setConversa} />
                  <CheckboxField label="métricas" checked={metricas} onChange={setMetricas} />
                </div>
                <div className="flex flex-wrap gap-x-3 gap-y-1 text-xs">
                  {CATEGORIAS.map((c) => (
                    <label key={c} className="inline-flex items-center gap-1">
                      <input type="checkbox" checked={categorias.has(c)} onChange={(e) => setCategorias(alternar(categorias, c, e.target.checked))} />
                      {NOME_CATEGORIA[c] ?? c}
                    </label>
                  ))}
                  <button type="button" className="text-primary hover:underline" onClick={() => setCategorias(new Set(CATEGORIAS))}>
                    todas
                  </button>
                  <button type="button" className="text-primary hover:underline" onClick={() => setCategorias(new Set(CATEGORIAS_PADRAO))}>
                    as do padrão
                  </button>
                </div>
              </div>
            </Field>

            <Field
              label={
                <RotuloComAjuda
                  titulo="Formato"
                  paraQueServe="Como o arquivo é escrito."
                  comoConfigurar="Markdown para ler ou colar numa conversa (tabelas e blocos de código). JSON para guardar tudo exatamente como o motor registrou, para comparar ou reprocessar com outro programa."
                  exemplo="Dois pedidos com conversa, template e tokens: ~20 KB em Markdown, ~60 KB em JSON."
                >
                  formato
                </RotuloComAjuda>
              }
            >
              <SelectField
                value={formato}
                onChange={(v) => setFormato(v === 'json' ? 'json' : 'md')}
                options={[
                  { value: 'md', label: 'Markdown (.md)', hint: 'legível; para colar numa conversa ou relato' },
                  { value: 'json', label: 'JSON (.json)', hint: 'completo, como o motor registrou' },
                ]}
                aria-label="Formato"
              />
            </Field>

            {salvo && (
              <div className="rounded-md border border-success/30 bg-success-muted px-3 py-2 text-sm text-success">
                Salvo ({bytes(salvo.bytes)}): <code className="break-all">{salvo.caminho}</code>
              </div>
            )}
            {msg && <p className={msg.ok ? 'text-sm text-success' : 'text-sm text-destructive'}>{msg.texto}</p>}
          </div>
          <DialogFooter className="gap-2">
            <Button variant="outline" onClick={() => void api.abrirExportacoes().catch((e) => setMsg({ ok: false, texto: mensagemDeErro(e) }))}>
              <FolderOpen className="h-4 w-4" /> Abrir a pasta
            </Button>
            <Button variant="outline" onClick={() => void copiar()} disabled={nada}>
              <ClipboardCopy className="h-4 w-4" /> Copiar
            </Button>
            <Button onClick={() => void salvar()} disabled={nada || ocupado}>
              {ocupado ? <Loader2 className="h-4 w-4 animate-spin" /> : <Save className="h-4 w-4" />} Salvar arquivo
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  )
}
