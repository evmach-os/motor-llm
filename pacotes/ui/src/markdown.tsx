// Renderizador de Markdown da plataforma — o passo a passo com print do chamado, e o mural de
// novidades, saem daqui.
//
// ⛔ REGRA DURA: markdown vira ÁRVORE e a árvore vira React. NUNCA `dangerouslySetInnerHTML`, e nunca
// HTML do usuário guardado no banco. O produto já recusa servir SVG/HTML inline pelo mesmo motivo
// (`FilesOptions.InlineViewableContentTypes`), e o corpo de um chamado é texto que um estranho escreve
// e um atendente abre com a própria sessão.
//
// O parser é PROPOSITALMENTE pequeno. Não é um markdown completo: é a lista fechada do que faz sentido
// numa conversa de suporte. Ampliar a gramática é ampliar a superfície — cada nó novo precisa de uma
// razão, não de "o markdown tem".
import { createContext, Fragment, useContext, useEffect, useRef, useState, type ReactNode } from 'react'
import { cn } from './cn'
import { DiagramaMermaid } from './diagrama-mermaid'

/** A convenção de imagem inline: `![alt](anexo:{fileId})`. Ver `SuporteEndpoints.ReferenciaDeAnexo`. */
const ANEXO_PREFIXO = 'anexo:'

export interface MarkdownProps {
  /** Texto em markdown. Nunca HTML. */
  children: string
  /**
   * Baixa os BYTES do anexo `anexo:{id}` pela sessão de quem lê. O `<img>` daqui aponta para uma
   * object URL (`blob:`) criada com esse conteúdo — nunca para o endereço da API.
   *
   * ⛔ **Não troque isto por uma URL em `src`.** Uma CSP com `img-src 'self' data: blob:` barra outro
   * endereço em silêncio, e um `<img>` não manda os cabeçalhos da sessão.
   *
   * Ausente ⇒ a imagem não é renderizada e vira uma marca de texto. É o comportamento certo para quem
   * não tem como resolver o anexo (uma prévia sem chamado, por exemplo): melhor não mostrar do que
   * mostrar quebrado.
   */
  carregarAnexo?: (fileId: string) => Promise<Blob>
  className?: string
  /**
   * Modo de DOCUMENTO (opt-in — o chat comum não muda): além do básico, entende título (`#`..`###`) e citação (`>`), e
   * aceita HTML como ENTRADA convertendo uma lista FECHADA de tags para o mesmo markdown (`htmlParaMarkdown`). ⛔ Nunca
   * vira `innerHTML`: o HTML é lido por um parser inerte e só o que está na lista sobrevive, como texto da árvore.
   */
  rico?: boolean
  /**
   * As fontes que o texto cita como `[1]`, `[2]`… (a resposta de uma IA com fontes). Com a entrada do número, a marca vira
   * um botão/link que abre a fonte; sem ela, `[n]` continua sendo o texto `[n]`.
   */
  referencias?: Readonly<Record<number, ReferenciaDeFonte>>
}

/** Para onde uma marca `[n]` leva. */
export interface ReferenciaDeFonte {
  /** Nome da fonte (documento), mostrado ao passar o mouse e lido pelo leitor de tela. */
  titulo: string
  /** Abre a fonte na própria tela (rola até ela, expande o trecho…). */
  aoAbrir?: () => void
  /** Ou um endereço `http(s)` — um documento publicado. Só vale se for http(s). */
  href?: string
}

const ReferenciasContexto = createContext<Readonly<Record<number, ReferenciaDeFonte>> | undefined>(undefined)

/**
 * Uma imagem de anexo: baixa pela sessão, monta a object URL e a REVOGA ao desmontar.
 *
 * ⚠️ O que fica guardado é o `Blob` do fetch, e a URL é criada por MONTAGEM — guardar a URL em cache
 * junta duas vidas diferentes e o `<img>` acaba apontando para um blob já destruído.
 */
function ImagemDeAnexo({
  fileId,
  alt,
  carregar,
}: {
  fileId: string
  alt: string
  carregar: (fileId: string) => Promise<Blob>
}) {
  const [url, setUrl] = useState<string | null>(null)
  const [falhou, setFalhou] = useState(false)

  // ⚠️ A função vem do consumidor, quase sempre como arrow inline — identidade nova a cada render. Nas
  // dependências do efeito ela viraria um laço de download infinito, então mora numa ref e o efeito
  // depende só do `fileId`. Mesmo motivo do `valorRef` do EditorMarkdown.
  const carregarRef = useRef(carregar)
  useEffect(() => {
    carregarRef.current = carregar
  }, [carregar])

  useEffect(() => {
    let vivo = true
    let criada: string | null = null
    setUrl(null)
    setFalhou(false)

    carregarRef
      .current(fileId)
      .then((blob) => {
        if (!vivo) return
        criada = URL.createObjectURL(blob)
        setUrl(criada)
      })
      .catch(() => {
        if (vivo) setFalhou(true)
      })

    return () => {
      vivo = false
      if (criada) URL.revokeObjectURL(criada)
    }
  }, [fileId])

  // Falha vira TEXTO, não imagem quebrada: quem lê precisa saber que havia um print ali e que ele não
  // veio — o ícone de imagem quebrada do navegador não distingue "não tenho acesso" de "não existe".
  if (falhou) {
    return <span className="text-xs text-muted-foreground">[imagem indisponível: {alt || 'anexo'}]</span>
  }
  if (!url) {
    return <span className="text-xs text-muted-foreground">[carregando imagem…]</span>
  }

  return (
    <img
      // ⚠️ O MESMO gancho da imagem de anexo do app (`data-anexo-id`): é por ele que o cache, o
      // diagnóstico e a suíte de tela reconhecem uma imagem de anexo. A imagem INLINE não o tinha, e o
      // efeito era invisível no produto e fatal no teste — "a imagem existe" não dava para afirmar.
      data-anexo-id={fileId}
      src={url}
      alt={alt || 'anexo do chamado'}
      // `block` + largura máxima: print de tela inteira não pode empurrar o layout da conversa.
      className="my-2 block max-h-[28rem] max-w-full rounded-md border border-border object-contain"
    />
  )
}

/**
 * ⚠️ URL externa em imagem é RECUSADA de propósito.
 *
 * Um `![](https://…)` no corpo faria o navegador do atendente buscar aquele endereço ao abrir o
 * chamado — entregando o IP dele e um sinal de "foi lido" a quem escreveu. É rastreamento embutido
 * numa caixa de mensagem, e o único caso legítimo (mostrar uma imagem) já é resolvido pelo anexo.
 */
function fileIdDoAnexo(alvo: string): string | null {
  return alvo.startsWith(ANEXO_PREFIXO) ? alvo.slice(ANEXO_PREFIXO.length) : null
}

/** Só `http(s)`. `javascript:`, `data:` e afins nunca viram href. */
function linkSeguro(href: string): string | null {
  const limpo = href.trim()
  return /^https?:\/\//i.test(limpo) ? limpo : null
}

type Inline =
  | { tipo: 'texto'; valor: string }
  | { tipo: 'forte'; filhos: Inline[] }
  | { tipo: 'enfase'; filhos: Inline[] }
  | { tipo: 'codigo'; valor: string }
  | { tipo: 'link'; href: string; filhos: Inline[] }
  | { tipo: 'imagem'; alt: string; alvo: string }
  | { tipo: 'referencia'; n: number; texto: string }

// Ordem importa: `**` antes de `*`, senão o negrito vira duas ênfases vazias.
const REGRAS: Array<{ re: RegExp; monta: (m: RegExpExecArray) => Inline }> = [
  { re: /^!\[([^\]]*)\]\(([^)\s]+)\)/, monta: (m) => ({ tipo: 'imagem', alt: m[1], alvo: m[2] }) },
  { re: /^\[([^\]]+)\]\(([^)\s]+)\)/, monta: (m) => ({ tipo: 'link', href: m[2], filhos: parseInline(m[1]) }) },
  // `[1]` (e só ele: sem `(` logo depois, senão é link). Sem fonte para o número, volta a ser o texto `[1]`.
  { re: /^\[(\d{1,3})\](?!\()/, monta: (m) => ({ tipo: 'referencia', n: Number(m[1]), texto: m[0] }) },
  { re: /^`([^`]+)`/, monta: (m) => ({ tipo: 'codigo', valor: m[1] }) },
  { re: /^\*\*([^*]+)\*\*/, monta: (m) => ({ tipo: 'forte', filhos: parseInline(m[1]) }) },
  { re: /^__([^_]+)__/, monta: (m) => ({ tipo: 'forte', filhos: parseInline(m[1]) }) },
  { re: /^\*([^*]+)\*/, monta: (m) => ({ tipo: 'enfase', filhos: parseInline(m[1]) }) },
  { re: /^_([^_]+)_/, monta: (m) => ({ tipo: 'enfase', filhos: parseInline(m[1]) }) },
]

function parseInline(texto: string): Inline[] {
  const saida: Inline[] = []
  let resto = texto
  let acumulado = ''

  const descarrega = () => {
    if (acumulado) {
      saida.push({ tipo: 'texto', valor: acumulado })
      acumulado = ''
    }
  }

  while (resto.length > 0) {
    let casou = false
    for (const regra of REGRAS) {
      const m = regra.re.exec(resto)
      if (!m) continue
      descarrega()
      saida.push(regra.monta(m))
      resto = resto.slice(m[0].length)
      casou = true
      break
    }
    if (!casou) {
      acumulado += resto[0]
      resto = resto.slice(1)
    }
  }

  descarrega()
  return saida
}

/** A marca `[n]`: botão (abre a fonte na tela) ou link `http(s)`; sem fonte para o número, é só texto. */
function ReferenciaMarcada({ n, texto }: { n: number; texto: string }) {
  const fonte = useContext(ReferenciasContexto)?.[n]
  if (!fonte) return <>{texto}</>
  const classe = 'mx-0.5 inline-flex items-center rounded bg-primary/10 px-1 align-baseline text-[0.85em] font-medium text-primary no-underline hover:bg-primary/20 focus-visible:outline focus-visible:outline-2 focus-visible:outline-primary'
  const href = fonte.href ? linkSeguro(fonte.href) : null
  if (href) return <a href={href} target="_blank" rel="noopener noreferrer nofollow" title={fonte.titulo} aria-label={`Fonte ${n}: ${fonte.titulo}`} className={classe}>{texto}</a>
  return <button type="button" onClick={fonte.aoAbrir} title={fonte.titulo} aria-label={`Fonte ${n}: ${fonte.titulo}`} className={classe}>{texto}</button>
}

function RenderInline({
  nos,
  carregarAnexo,
}: {
  nos: Inline[]
  carregarAnexo?: (fileId: string) => Promise<Blob>
}): ReactNode {
  return nos.map((no, i) => {
    switch (no.tipo) {
      case 'forte':
        return <strong key={i} className="font-semibold"><RenderInline nos={no.filhos} carregarAnexo={carregarAnexo} /></strong>
      case 'enfase':
        return <em key={i}><RenderInline nos={no.filhos} carregarAnexo={carregarAnexo} /></em>
      case 'codigo':
        return <code key={i} className="rounded bg-muted px-1 py-0.5 font-mono text-[0.85em]">{no.valor}</code>
      case 'link': {
        const href = linkSeguro(no.href)
        // Link recusado vira TEXTO, não some: o leitor precisa ver que havia algo ali.
        if (!href) return <Fragment key={i}><RenderInline nos={no.filhos} carregarAnexo={carregarAnexo} /></Fragment>
        return (
          <a key={i} href={href} target="_blank" rel="noopener noreferrer nofollow" className="text-primary underline">
            <RenderInline nos={no.filhos} carregarAnexo={carregarAnexo} />
          </a>
        )
      }
      case 'referencia':
        return <ReferenciaMarcada key={i} n={no.n} texto={no.texto} />
      case 'imagem': {
        const fileId = fileIdDoAnexo(no.alvo)
        if (!fileId || !carregarAnexo) return <span key={i} className="text-xs text-muted-foreground">[imagem]</span>
        return <ImagemDeAnexo key={`${i}-${fileId}`} fileId={fileId} alt={no.alt} carregar={carregarAnexo} />
      }
      default:
        return <Fragment key={i}>{no.valor}</Fragment>
    }
  })
}

type Bloco =
  | { tipo: 'paragrafo'; linhas: string }
  | { tipo: 'lista'; ordenada: boolean; itens: string[] }
  // `linguagem`: o que vem depois da cerca (```mermaid); `fechado`: a cerca de fechamento chegou (na resposta em streaming o
  // bloco ainda está incompleto — um diagrama só é desenhado depois de fechado).
  | { tipo: 'codigo'; valor: string; linguagem: string; fechado: boolean }
  | { tipo: 'titulo'; nivel: 1 | 2 | 3; texto: string }
  | { tipo: 'citacao'; linhas: string }

const REGRA_TITULO = /^\s{0,3}(#{1,6})\s+(.*?)\s*#*\s*$/
const REGRA_CITACAO = /^\s{0,3}>\s?(.*)$/

/** O bloco é um diagrama mermaid COMPLETO (cerca de fechamento presente) e tem texto? Puro. */
export function ehMermaid(b: Extract<Bloco, { tipo: 'codigo' }>): boolean {
  return b.linguagem.toLowerCase() === 'mermaid' && b.fechado && b.valor.trim() !== ''
}

function parseBlocos(texto: string, rico = false): Bloco[] {
  const linhas = texto.replace(/\r\n/g, '\n').split('\n')
  const blocos: Bloco[] = []
  let i = 0

  while (i < linhas.length) {
    const linha = linhas[i]

    // Bloco de código cercado. Fica ANTES de tudo: dentro dele nada é interpretado, que é o ponto —
    // é onde se cola stack trace e JSON sem que `*` e `_` virem formatação.
    if (linha.trimStart().startsWith('```')) {
      const linguagem = linha.trimStart().slice(3).trim().split(/\s+/)[0] ?? ''
      const corpo: string[] = []
      i += 1
      while (i < linhas.length && !linhas[i].trimStart().startsWith('```')) {
        corpo.push(linhas[i])
        i += 1
      }
      const fechado = i < linhas.length
      i += 1
      blocos.push({ tipo: 'codigo', valor: corpo.join('\n'), linguagem, fechado })
      continue
    }

    if (rico) {
      const titulo = REGRA_TITULO.exec(linha)
      if (titulo) {
        blocos.push({ tipo: 'titulo', nivel: Math.min(titulo[1].length, 3) as 1 | 2 | 3, texto: titulo[2] })
        i += 1
        continue
      }
      if (REGRA_CITACAO.test(linha)) {
        const corpo: string[] = []
        while (i < linhas.length) {
          const m = REGRA_CITACAO.exec(linhas[i])
          if (!m) break
          corpo.push(m[1])
          i += 1
        }
        blocos.push({ tipo: 'citacao', linhas: corpo.join('\n') })
        continue
      }
    }

    const itemLista = /^\s*([-*+]|\d+[.)])\s+(.*)$/.exec(linha)
    if (itemLista) {
      const ordenada = /\d/.test(itemLista[1])
      const itens: string[] = []
      while (i < linhas.length) {
        const m = /^\s*([-*+]|\d+[.)])\s+(.*)$/.exec(linhas[i])
        if (!m) break
        if (/\d/.test(m[1]) !== ordenada) break
        itens.push(m[2])
        i += 1
      }
      blocos.push({ tipo: 'lista', ordenada, itens })
      continue
    }

    if (linha.trim() === '') {
      i += 1
      continue
    }

    // Parágrafo: junta até a linha em branco, o início de lista ou a cerca de código.
    const paragrafo: string[] = []
    while (i < linhas.length) {
      const atual = linhas[i]
      if (atual.trim() === '') break
      if (atual.trimStart().startsWith('```')) break
      if (/^\s*([-*+]|\d+[.)])\s+/.test(atual)) break
      if (rico && (REGRA_TITULO.test(atual) || REGRA_CITACAO.test(atual))) break
      paragrafo.push(atual)
      i += 1
    }
    blocos.push({ tipo: 'paragrafo', linhas: paragrafo.join('\n') })
  }

  return blocos
}

/**
 * Markdown seguro. Suporta: parágrafo, quebra de linha, lista (com e sem número), bloco de código,
 * código inline, negrito, itálico, link `http(s)` e **imagem de anexo**.
 *
 * O que NÃO suporta, e por quê: HTML embutido (é a porta de XSS), imagem por URL externa (vira
 * rastreador na caixa de quem lê), tabela e título (não aparecem numa conversa de suporte e cada um é
 * mais superfície).
 */
// ── Copiar para fora: o MESMO AST, emitido como HTML ───────────────────────────────────────────────
//
// ⭐ Existe para "copiar a mensagem e colar já formatada em outro app". Selecionar e dar Ctrl+C já leva
// negrito e lista (isto aqui é DOM de verdade), mas a IMAGEM não vai: o `src` é uma object URL
// (`blob:`), válida só nesta origem e enquanto a página vive — o destino recebe a referência e mostra
// um buraco. Por isso a imagem viaja embutida, como `data:` URI.
//
// ⛔ Não serializar o `outerHTML` do nó renderizado: viria com classe do Tailwind, `data-*` e a
//    estrutura do app, que no Word viram lixo de atributos — e a cópia passaria a depender do DOM da
//    tela, quebrando quando alguém mexesse num wrapper, sem nada acusar.
// ⛔ Escape obrigatório: o corpo é texto que outra pessoa escreveu, e o destino RENDERIZA o que
//    receber. É a mesma razão de este arquivo ser AST → React com zero `dangerouslySetInnerHTML`.

function escapar(texto: string): string {
  return texto.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')
}

export interface OpcoesMarkdownHtml {
  /** `fileId` → `data:` URI. Imagem sem entrada aqui vira o texto alternativo, não um `<img>` quebrado. */
  imagens?: ReadonlyMap<string, string>
}

function inlineParaHtml(nos: Inline[], imagens?: ReadonlyMap<string, string>): string {
  return nos
    .map((no) => {
      switch (no.tipo) {
        case 'forte':
          return `<strong>${inlineParaHtml(no.filhos, imagens)}</strong>`
        case 'enfase':
          return `<em>${inlineParaHtml(no.filhos, imagens)}</em>`
        case 'codigo':
          return `<code style="font-family:monospace">${escapar(no.valor)}</code>`
        case 'link': {
          const href = linkSeguro(no.href)
          const dentro = inlineParaHtml(no.filhos, imagens)
          return href ? `<a href="${escapar(href)}">${dentro}</a>` : dentro
        }
        case 'imagem': {
          const fileId = fileIdDoAnexo(no.alvo)
          const dataUri = fileId ? imagens?.get(fileId) : undefined
          // Sem os bytes (não coube no teto, ou é imagem que não sabemos resolver): o alt fica, para o
          // leitor saber que havia algo ali.
          if (!dataUri) return no.alt ? `[${escapar(no.alt)}]` : '[imagem]'
          return `<img src="${dataUri}" alt="${escapar(no.alt)}" style="max-width:100%;height:auto" />`
        }
        case 'referencia':
          return escapar(no.texto)
        default:
          return escapar(no.valor).replace(/\n/g, '<br />')
      }
    })
    .join('')
}

/**
 * O corpo em HTML autocontido, para a área de transferência.
 *
 * ⚠️ Estilo INLINE e mínimo: o destino não tem o nosso CSS. Nada de classe.
 */
export function markdownParaHtml(corpo: string, opcoes: OpcoesMarkdownHtml = {}): string {
  const blocos = parseBlocos(corpo ?? '')
  const partes = blocos.map((bloco) => {
    if (bloco.tipo === 'codigo') {
      return `<pre style="font-family:monospace;white-space:pre-wrap"><code>${escapar(bloco.valor)}</code></pre>`
    }
    if (bloco.tipo === 'lista') {
      const itens = bloco.itens.map((item) => `<li>${inlineParaHtml(parseInline(item), opcoes.imagens)}</li>`).join('')
      return bloco.ordenada ? `<ol>${itens}</ol>` : `<ul>${itens}</ul>`
    }
    if (bloco.tipo === 'titulo') return `<h${bloco.nivel + 2}>${inlineParaHtml(parseInline(bloco.texto), opcoes.imagens)}</h${bloco.nivel + 2}>`
    if (bloco.tipo === 'citacao') return `<blockquote>${inlineParaHtml(parseInline(bloco.linhas), opcoes.imagens)}</blockquote>`
    return `<p>${inlineParaHtml(parseInline(bloco.linhas), opcoes.imagens)}</p>`
  })
  return `<div>${partes.join('')}</div>`
}

export function Markdown({ children, carregarAnexo, className, rico = false, referencias }: MarkdownProps) {
  const blocos = parseBlocos(rico ? htmlParaMarkdown(children ?? '') : (children ?? ''), rico)

  return (
    <ReferenciasContexto.Provider value={referencias}>
    <div className={cn('text-sm leading-relaxed text-foreground', className)}>
      {blocos.map((bloco, i) => {
        if (bloco.tipo === 'titulo') {
          const classe = bloco.nivel === 1 ? 'mt-4 mb-2 text-base font-semibold' : bloco.nivel === 2 ? 'mt-3 mb-1.5 text-sm font-semibold' : 'mt-3 mb-1 text-sm font-medium'
          return <p key={i} role="heading" aria-level={bloco.nivel + 2} className={classe}><RenderInline nos={parseInline(bloco.texto)} carregarAnexo={carregarAnexo} /></p>
        }
        if (bloco.tipo === 'citacao') {
          return (
            <blockquote key={i} className="my-2 border-l-4 border-border pl-3 text-muted-foreground">
              <p className="whitespace-pre-wrap break-words"><RenderInline nos={parseInline(bloco.linhas)} carregarAnexo={carregarAnexo} /></p>
            </blockquote>
          )
        }
        if (bloco.tipo === 'codigo') {
          const codigo = (
            <pre className="my-2 overflow-x-auto rounded-md border border-border bg-muted p-3 font-mono text-xs">
              <code>{bloco.valor}</code>
            </pre>
          )
          // ⭐ ```mermaid FECHADO vira o desenho (sob demanda); aberto (streaming) ou de outra linguagem, é código.
          if (ehMermaid(bloco)) return <DiagramaMermaid key={i} codigo={bloco.valor} fallback={codigo} />
          return <Fragment key={i}>{codigo}</Fragment>
        }

        if (bloco.tipo === 'lista') {
          const Lista = bloco.ordenada ? 'ol' : 'ul'
          return (
            <Lista key={i} className={cn('my-2 ml-5 space-y-1', bloco.ordenada ? 'list-decimal' : 'list-disc')}>
              {bloco.itens.map((item, j) => (
                <li key={j}>
                  <RenderInline nos={parseInline(item)} carregarAnexo={carregarAnexo} />
                </li>
              ))}
            </Lista>
          )
        }

        // Quebra simples dentro do parágrafo vira <br>: numa conversa, quem aperta Enter espera a
        // linha quebrar — a regra do markdown de exigir duas quebras surpreende todo mundo aqui.
        return (
          <p key={i} className="my-2 whitespace-pre-wrap break-words">
            <RenderInline nos={parseInline(bloco.linhas)} carregarAnexo={carregarAnexo} />
          </p>
        )
      })}
    </div>
    </ReferenciasContexto.Provider>
  )
}

// ── HTML como ENTRADA: uma lista fechada de tags vira markdown, o resto vira texto ou some ──────────────────
//
// ⛔ Não é um sanitizador de `innerHTML`: o HTML é lido por um `DOMParser` (documento inerte — nada executa, nada
// baixa) e só o que está na lista abaixo sobrevive, reescrito como o MESMO markdown que o parser acima entende. O que
// sai daqui continua passando por AST → React; `<script>`, `<iframe>`, `<style>`, `on*=` e `style=` não chegam à tela.

const HTML_DESCARTADO = new Set([
  'script', 'style', 'iframe', 'object', 'embed', 'link', 'meta', 'noscript', 'template', 'svg', 'math',
  'form', 'input', 'button', 'textarea', 'select', 'head', 'title',
])
const HTML_BLOCO = new Set(['p', 'div', 'section', 'article', 'header', 'footer', 'aside', 'main', 'table', 'thead', 'tbody', 'tr', 'figure', 'figcaption'])

function filhosParaMarkdown(no: Node, dentroDePre: boolean): string {
  return Array.from(no.childNodes).map((f) => noParaMarkdown(f, dentroDePre)).join('')
}

function noParaMarkdown(no: Node, dentroDePre: boolean): string {
  if (no.nodeType === 3) {
    const texto = no.textContent ?? ''
    return dentroDePre ? texto : texto.replace(/\s+/g, ' ')
  }
  if (no.nodeType !== 1) return ''
  const el = no as Element
  const tag = el.tagName.toLowerCase()
  if (HTML_DESCARTADO.has(tag)) return ''
  const dentro = () => filhosParaMarkdown(el, dentroDePre)
  switch (tag) {
    case 'br':
      return '\n'
    case 'strong':
    case 'b': {
      const t = dentro().trim()
      return t ? `**${t}**` : ''
    }
    case 'em':
    case 'i': {
      const t = dentro().trim()
      return t ? `*${t}*` : ''
    }
    case 'code': {
      const t = (el.textContent ?? '').replace(/`/g, "'")
      return dentroDePre ? t : t.trim() ? `\`${t.trim()}\`` : ''
    }
    case 'pre':
      return `\n\n\`\`\`\n${(el.textContent ?? '').replace(/\n+$/, '')}\n\`\`\`\n\n`
    case 'a': {
      const t = dentro().trim()
      const href = linkSeguro(el.getAttribute('href') ?? '')
      if (!t) return ''
      return href ? `[${t.replace(/[[\]]/g, '')}](${href})` : t
    }
    case 'img': {
      // Imagem por URL nunca entra (rastreador): fica só o texto alternativo.
      const alt = (el.getAttribute('alt') ?? '').trim()
      return alt ? `[${alt.replace(/[[\]]/g, '')}]` : ''
    }
    case 'h1':
    case 'h2':
    case 'h3':
    case 'h4':
    case 'h5':
    case 'h6': {
      const t = dentro().replace(/\s+/g, ' ').trim()
      return t ? `\n\n${'#'.repeat(Math.min(Number(tag[1]), 3))} ${t}\n\n` : ''
    }
    case 'ul':
    case 'ol': {
      const ordenada = tag === 'ol'
      const itens = Array.from(el.children).filter((c) => c.tagName.toLowerCase() === 'li')
      const linhas = itens.map((li, k) => `${ordenada ? `${k + 1}.` : '-'} ${filhosParaMarkdown(li, false).replace(/\n+/g, ' ').replace(/\s+/g, ' ').trim()}`)
      return linhas.length ? `\n\n${linhas.join('\n')}\n\n` : ''
    }
    case 'blockquote': {
      const t = dentro().trim()
      return t ? `\n\n${t.split('\n').map((l) => `> ${l}`).join('\n')}\n\n` : ''
    }
    case 'li':
      return dentro()
    default:
      return HTML_BLOCO.has(tag) ? `\n\n${dentro()}\n\n` : dentro()
  }
}

/**
 * Converte HTML para o markdown do `Markdown` (lista fechada de tags; ver acima). Texto sem tag volta igual — então vale
 * para uma entrada que mistura markdown e HTML. Fora do navegador (sem `DOMParser`) as tags são apenas retiradas.
 */
export function htmlParaMarkdown(texto: string): string {
  if (!/<\/?[a-z][^>]*>/i.test(texto)) return texto
  if (typeof DOMParser === 'undefined') return texto.replace(/<[^>]*>/g, '')
  const doc = new DOMParser().parseFromString(texto, 'text/html')
  return filhosParaMarkdown(doc.body, false).replace(/[ \t]+\n/g, '\n').replace(/\n{3,}/g, '\n\n').trim()
}
