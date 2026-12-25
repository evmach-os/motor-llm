// A depuração de um pedido em partes: as categorias da linha do tempo (as mesmas do "mostrar") e a montagem
// da exportação — JSON (completo, para reprocessar) ou Markdown (legível, para colar numa conversa ou num
// relato do que aconteceu).
import { usosDoPedido, type MensagemPedido, type Pedido } from '@/api/registro'
import type { Camada, ChamadaFerramenta, Etapa, Evento, FimDepuracao, Metricas, Precisao, Token, UsoFerramenta } from '@/api/tipos'

export const CATEGORIAS = ['pedido', 'template', 'tokenizacao', 'estado', 'prefill', 'camada', 'precisao', 'token', 'online', 'ferramenta', 'fim', 'erro']

/** O que a linha do tempo mostra por padrão (camada e token são muitos eventos). */
export const CATEGORIAS_PADRAO = CATEGORIAS.filter((c) => c !== 'camada' && c !== 'token')

/** A categoria de um evento, como no filtro "mostrar" da linha do tempo. */
export function categoriaDoEvento(ev: Evento): string {
  const t = ev.tipo
  if ('Etapa' in t) return t.Etapa.categoria
  if ('Token' in t) return 'token'
  if ('Camada' in t) return 'camada'
  if ('Precisao' in t) return 'precisao'
  if ('Fim' in t) return 'fim'
  if ('Erro' in t) return 'erro'
  return ''
}

/** O que entra na exportação. */
export interface EscolhaExportacao {
  /** categorias da linha do tempo (inclui "ferramenta": os usos das ferramentas internas) */
  categorias: Set<string>
  /** as mensagens do pedido e a resposta */
  conversa: boolean
  metricas: boolean
}

interface RecortePedido {
  id: string
  origem: string
  sessao: string
  modelo: string
  quando: string | null
  sistema?: string | null
  mensagens?: MensagemPedido[]
  resposta?: { texto: string; pensamento: string; motivo: string | null; erro: string | null }
  metricas?: { geral: Metricas | null; depuracao: FimDepuracao | null }
  ferramentas?: { usos: UsoFerramenta[]; chamadas_do_cliente: ChamadaFerramenta[] }
  linha_do_tempo: Evento[]
  tokens?: Token[]
  camadas?: Camada[]
  precisao?: Precisao | null
}

export function recortar(p: Pedido, e: EscolhaExportacao): RecortePedido {
  const r: RecortePedido = {
    id: p.id,
    origem: p.origem,
    sessao: p.sessao,
    modelo: p.modelo,
    quando: p.t ? new Date(p.t).toISOString() : null,
    linha_do_tempo: p.eventos.filter((ev) => e.categorias.has(categoriaDoEvento(ev))),
  }
  if (e.conversa) {
    r.sistema = p.sistema
    r.mensagens = p.mensagens
    r.resposta = { texto: p.fim?.texto ?? p.resposta, pensamento: p.fim?.pensamento ?? p.pensamento, motivo: p.fim?.motivo ?? null, erro: p.erro }
  }
  if (e.metricas) r.metricas = { geral: p.fim?.metricas ?? null, depuracao: p.fimDepuracao }
  if (e.categorias.has('ferramenta')) r.ferramentas = { usos: usosDoPedido(p), chamadas_do_cliente: p.fim?.chamadas ?? [] }
  if (e.categorias.has('token')) r.tokens = p.tokens
  if (e.categorias.has('camada')) r.camadas = p.camadas
  if (e.categorias.has('precisao')) r.precisao = p.precisao
  return r
}

export function exportarJson(pedidos: Pedido[], e: EscolhaExportacao, versaoMotor: string): string {
  return JSON.stringify(
    {
      exportado_em: new Date().toISOString(),
      motor: versaoMotor,
      partes: { conversa: e.conversa, metricas: e.metricas, categorias: [...e.categorias] },
      pedidos: pedidos.map((p) => recortar(p, e)),
    },
    null,
    2,
  )
}

// ─── Markdown ────────────────────────────────────────────────────────────────────────────────────────

/** Bloco de código que aguenta qualquer texto dentro (cerca mais longa que qualquer sequência de crases). */
function bloco(texto: string, linguagem = 'text'): string {
  const maior = Math.max(2, ...(texto.match(/`+/g) ?? []).map((m) => m.length))
  const cerca = '`'.repeat(maior + 1)
  return `${cerca}${linguagem}\n${texto}\n${cerca}`
}

/** Célula de tabela: sem quebra de linha e sem barra vertical solta. */
function celula(t: string): string {
  return t.replace(/\|/g, '\\|').replace(/\r?\n/g, '⏎')
}

function n(x: number | undefined | null, casas = 1): string {
  return x === undefined || x === null || Number.isNaN(x) ? '—' : x.toLocaleString('pt-BR', { maximumFractionDigits: casas })
}

function etapaMd(e: Etapa): string {
  const cabeca = `- **[${e.categoria}] ${e.nome}**${e.duracao_ms > 0 ? ` · ${n(e.duracao_ms, 2)} ms` : ''}`
  if (!e.detalhe) return cabeca
  return e.detalhe.length > 120 || e.detalhe.includes('\n') ? `${cabeca}\n\n${bloco(e.detalhe)}\n` : `${cabeca} — ${e.detalhe}`
}

function tokensMd(tokens: Token[]): string {
  if (!tokens.length) return ''
  const linhas = tokens.map((t) => {
    const cand = t.candidatos
      .slice(0, 3)
      .map((c) => `${JSON.stringify(c.texto)} ${n(c.prob * 100, 1)}%`)
      .join(', ')
    return `| ${t.passo} | ${t.posicao} | ${celula(JSON.stringify(t.texto))}${t.pensamento ? ' (raciocínio)' : ''} | ${n(t.prob * 100, 1)}% | ${n(t.entropia, 2)} | ${t.rank} | ${celula(cand)} |`
  })
  return ['### Tokens gerados', '', '| passo | posição | texto | prob. | entropia | rank | candidatos |', '|---|---|---|---|---|---|---|', ...linhas, ''].join('\n')
}

function camadasMd(camadas: Camada[]): string {
  if (!camadas.length) return ''
  const linhas = camadas.map((c) => `| ${c.fase} | ${c.passo} | ${c.indice} | ${c.tipo} | ${n(c.ms, 2)} | ${n(c.norma, 2)} | ${n(c.desvio, 3)} | ${n(c.max_abs, 2)} |`)
  return ['### Camadas', '', '| fase | passo | camada | tipo | ms | norma | desvio | máx. abs |', '|---|---|---|---|---|---|---|---|', ...linhas, ''].join('\n')
}

function precisaoMd(p: Precisao): string {
  const linhas = p.camadas.map((c) => `| ${c.indice} | ${c.tipo} | ${c.erro_relativo.toExponential(2)} | ${n(c.cosseno, 6)} |`)
  return [
    `### Precisão (${p.modo})`,
    '',
    `KL ${p.kl.toExponential(2)} · erro dos logits ${p.erro_logits.toExponential(2)} · top-1 ${p.top1_igual ? 'igual' : 'DIFERENTE'} · top-5 em comum ${p.top5_comuns}`,
    '',
    '| camada | tipo | erro relativo | cosseno |',
    '|---|---|---|---|',
    ...linhas,
    '',
  ].join('\n')
}

function metricasMd(m: Metricas | null | undefined, d: FimDepuracao | null): string {
  if (m) {
    return `tokens do prompt ${m.tokens_prompt} (reaproveitados ${m.tokens_reusados}) · gerados ${m.tokens_gerados} · espera na fila ${n(m.espera_fila_ms, 1)} ms · 1º token ${n(m.ttft_ms, 1)} ms · resposta completa ${n(m.total_ms, 1)} ms · prefill ${n(m.prefill_tok_s, 0)} tok/s · decode ${n(m.decode_tok_s, 1)} tok/s · ${m.dispositivo}`
  }
  if (d) return `tokens do prompt ${d.tokens_prompt} · gerados ${d.tokens_gerados} · 1º token ${n(d.ttft_ms, 1)} ms · decode ${n(d.decode_tok_s, 1)} tok/s`
  return '—'
}

function pedidoMd(p: Pedido, e: EscolhaExportacao): string {
  const r = recortar(p, e)
  const partes: string[] = [`## Pedido ${p.id}`, '', `origem ${p.origem || '?'} · modelo ${p.modelo || '?'}${p.sessao ? ` · sessão ${p.sessao}` : ''}${r.quando ? ` · ${new Date(r.quando).toLocaleString('pt-BR')}` : ''}`, '']
  if (r.mensagens) {
    partes.push('### Conversa', '')
    if (r.sistema) partes.push('**system:**', '', bloco(r.sistema), '')
    for (const m of r.mensagens) {
      const imagens = m.imagens?.length ? ` (${m.imagens.length} ${m.imagens.length === 1 ? 'imagem' : 'imagens'})` : ''
      partes.push(`**${m.papel}${m.ferramenta ? ` ${m.ferramenta}` : ''}${imagens}:**`, '', bloco(m.texto ?? '(conteúdo não guardado)'), '')
    }
  }
  if (r.metricas) partes.push('### Métricas', '', metricasMd(r.metricas.geral, r.metricas.depuracao), '')
  if (r.ferramentas && (r.ferramentas.usos.length || r.ferramentas.chamadas_do_cliente.length)) {
    partes.push('### Ferramentas', '')
    for (const u of r.ferramentas.usos) partes.push(`- **${u.nome}** (interna${u.erro ? ', com erro' : ''}, ${n(u.ms, 1)} ms): \`${u.argumentos_json}\` → \`${(u.resultado ?? '(não guardado)').slice(0, 600)}\``)
    for (const c of r.ferramentas.chamadas_do_cliente) partes.push(`- **${c.nome}** (do cliente): \`${c.argumentos_json}\``)
    partes.push('')
  }
  const etapas = r.linha_do_tempo.flatMap((ev) => ('Etapa' in ev.tipo ? [etapaMd(ev.tipo.Etapa)] : 'Erro' in ev.tipo ? [`- **[erro]** ${ev.tipo.Erro.mensagem}`] : []))
  if (etapas.length) partes.push('### Linha do tempo', '', ...etapas, '')
  if (r.tokens) partes.push(tokensMd(r.tokens))
  if (r.camadas) partes.push(camadasMd(r.camadas))
  if (r.precisao) partes.push(precisaoMd(r.precisao))
  if (r.resposta) {
    partes.push('### Resposta', '')
    if (r.resposta.erro) partes.push(`**Erro:** ${r.resposta.erro}`, '')
    if (r.resposta.pensamento) partes.push('Raciocínio:', '', bloco(r.resposta.pensamento), '')
    partes.push(bloco(r.resposta.texto || '(vazia)'), '', `motivo do fim: ${r.resposta.motivo ?? '—'}`, '')
  }
  return partes.join('\n')
}

export function exportarMarkdown(pedidos: Pedido[], e: EscolhaExportacao, versaoMotor: string): string {
  const cabeca = [
    '# Depuração do Motor LLM',
    '',
    `Exportado em ${new Date().toLocaleString('pt-BR')} · motor ${versaoMotor} · ${pedidos.length} ${pedidos.length === 1 ? 'pedido' : 'pedidos'}`,
    `Partes: ${[e.conversa && 'conversa', e.metricas && 'métricas', ...e.categorias].filter(Boolean).join(', ')}`,
    '',
  ]
  return [...cabeca, ...pedidos.map((p) => pedidoMd(p, e))].join('\n')
}
