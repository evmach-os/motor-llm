// Diagrama ```mermaid dentro do `Markdown` (08/10/2026, pedido do dono): o chat que consome as bases devolve fluxos e gráficos
// em mermaid; antes eles saíam como código.
//
// ⛔ REGRA DURA, a mesma do `markdown.tsx`: o texto do usuário/da IA NUNCA vira HTML cru. A biblioteca roda com
// `securityLevel: 'strict'` e rótulos em SVG puro (`htmlLabels: false`); o SVG que ela devolve é lido por um `DOMParser`
// (documento inerte) e, ANTES de entrar na tela, perde `script`, `foreignObject`, `iframe`, `object`, `embed`, `on*=` e todo
// `href` que não seja âncora interna (`svgSeguro`). Sem `dangerouslySetInnerHTML`.
//
// Carga SOB DEMANDA (`import()`): o `mermaid` (pesado) só é baixado quando aparece um bloco mermaid FECHADO — o bundle
// comum não cresce. Falha segura: sintaxe inválida, texto grande demais ou a biblioteca que não carrega mostram o CÓDIGO e
// o motivo; a resposta nunca quebra. Os desenhos são feitos UM POR VEZ (a configuração da biblioteca é global e muda com o
// tema). Com CSP, a página precisa admitir o que o mermaid usa: `script-src 'self'` (o pedaço baixado é do
// próprio host) e `style-src 'unsafe-inline'` (o estilo do SVG).
import { useEffect, useRef, useState, type ReactNode } from 'react'
import { Button } from './primitives/button'

/** O maior texto de diagrama aceito (caracteres). Acima disso o código fica visível, sem tentar desenhar. */
export const MAXIMO_DO_DIAGRAMA = 20_000

type Mermaid = typeof import('mermaid').default

let carregando: Promise<Mermaid> | null = null
function carregar(): Promise<Mermaid> {
  carregando ??= import('mermaid').then((m) => m.default)
  // Falhou o download: da próxima vez tenta de novo.
  carregando.catch(() => {
    carregando = null
  })
  return carregando
}

let fila: Promise<unknown> = Promise.resolve()
let contador = 0

/** Desenha o diagrama (um por vez) e devolve o SVG como texto — AINDA não confiável: passe por {@link svgSeguro}. */
export function desenhar(codigo: string, escuro: boolean): Promise<string> {
  const tarefa = fila.then(async () => {
    const mermaid = await carregar()
    mermaid.initialize({
      startOnLoad: false,
      securityLevel: 'strict',
      theme: escuro ? 'dark' : 'default',
      htmlLabels: false,
      flowchart: { htmlLabels: false },
      maxTextSize: MAXIMO_DO_DIAGRAMA,
      suppressErrorRendering: true,
      fontFamily: 'inherit',
    })
    await mermaid.parse(codigo)
    contador += 1
    const { svg } = await mermaid.render(`diagrama-mermaid-${contador}`, codigo)
    return svg
  })
  fila = tarefa.catch(() => undefined)
  return tarefa
}

const ELEMENTOS_PROIBIDOS = 'script, foreignObject, iframe, object, embed, audio, video, canvas, animate, set'

/**
 * ⛔ O SVG que a biblioteca devolveu, sem o que executa ou busca (usa o `DOMParser` do navegador). `null` = não é um SVG
 * legível. Tira os elementos de `ELEMENTOS_PROIBIDOS`, todo atributo `on*`, todo `href`/`xlink:href` que não seja âncora
 * interna (`#…`) e o `@import` de dentro de `<style>`.
 */
export function svgSeguro(svg: string): Element | null {
  const documento = new DOMParser().parseFromString(svg, 'image/svg+xml')
  const raiz = documento.documentElement
  if (!raiz || raiz.localName !== 'svg' || documento.querySelector('parsererror')) return null
  for (const el of Array.from(raiz.querySelectorAll(ELEMENTOS_PROIBIDOS))) el.remove()
  for (const el of [raiz, ...Array.from(raiz.querySelectorAll('*'))]) {
    for (const atributo of Array.from(el.attributes)) {
      const nome = atributo.name.toLowerCase()
      const href = nome === 'href' || nome === 'xlink:href'
      if (nome.startsWith('on') || (href && !atributo.value.trim().startsWith('#'))) el.removeAttribute(atributo.name)
    }
  }
  for (const estilo of Array.from(raiz.querySelectorAll('style'))) {
    estilo.textContent = (estilo.textContent ?? '').replace(/@import[^;]*;?/gi, '')
  }
  return raiz
}

function temaEscuro(): boolean {
  return document.documentElement.classList.contains('dark')
}

/** O tema do `<html>` (`.dark`, do next-themes), acompanhado: trocar de tema redesenha o diagrama. */
function useTemaEscuro(): boolean {
  const [escuro, setEscuro] = useState(temaEscuro)
  useEffect(() => {
    const observador = new MutationObserver(() => setEscuro(temaEscuro()))
    observador.observe(document.documentElement, { attributes: true, attributeFilter: ['class'] })
    return () => observador.disconnect()
  }, [])
  return escuro
}

type Estado = { fase: 'desenhando' } | { fase: 'pronto' } | { fase: 'falhou'; motivo: string }

/** A primeira linha do erro da biblioteca (a mensagem dela é longa, com o trecho do código). */
function motivoCurto(e: unknown): string {
  const texto = e instanceof Error ? e.message : String(e)
  return texto.split('\n').find((l) => l.trim() !== '')?.trim().slice(0, 240) ?? 'erro desconhecido'
}

/**
 * O diagrama de um bloco mermaid FECHADO. `fallback` é o bloco de código (o mesmo de qualquer outro código), mostrado em
 * "Ver o código" e, sozinho, quando o desenho falha.
 */
export function DiagramaMermaid({ codigo, fallback }: { codigo: string; fallback: ReactNode }) {
  const escuro = useTemaEscuro()
  const alvo = useRef<HTMLDivElement>(null)
  const [estado, setEstado] = useState<Estado>({ fase: 'desenhando' })
  const [verCodigo, setVerCodigo] = useState(false)

  useEffect(() => {
    let atual = true
    if (codigo.length > MAXIMO_DO_DIAGRAMA) {
      setEstado({ fase: 'falhou', motivo: `o diagrama passa de ${MAXIMO_DO_DIAGRAMA.toLocaleString('pt-BR')} caracteres` })
      return
    }
    setEstado({ fase: 'desenhando' })
    desenhar(codigo, escuro)
      .then((svg) => {
        if (!atual) return
        const seguro = svgSeguro(svg)
        if (!seguro || !alvo.current) {
          setEstado({ fase: 'falhou', motivo: 'o desenho devolvido não pôde ser lido' })
          return
        }
        alvo.current.replaceChildren(document.importNode(seguro, true))
        setEstado({ fase: 'pronto' })
      })
      .catch((e: unknown) => {
        if (atual) setEstado({ fase: 'falhou', motivo: motivoCurto(e) })
      })
    return () => {
      atual = false
    }
  }, [codigo, escuro])

  if (estado.fase === 'falhou') {
    return (
      <div className="my-2" data-diagrama-mermaid="falhou">
        <p className="text-xs text-muted-foreground">Não foi possível desenhar o diagrama ({estado.motivo}). O código está abaixo.</p>
        {fallback}
      </div>
    )
  }
  return (
    <div className="my-2" data-diagrama-mermaid={estado.fase}>
      {estado.fase === 'desenhando' && <p className="text-xs text-muted-foreground">Desenhando o diagrama…</p>}
      <div
        ref={alvo}
        role="img"
        aria-label="Diagrama"
        className="overflow-x-auto rounded-md border border-border bg-card p-3 [&_svg]:mx-auto [&_svg]:h-auto [&_svg]:max-w-full"
        hidden={estado.fase !== 'pronto'}
        data-diagrama-desenho
      />
      {estado.fase === 'pronto' && (
        <div className="mt-1">
          <Button type="button" variant="outline" size="sm" data-acao="ver-codigo-do-diagrama" onClick={() => setVerCodigo((v) => !v)}>
            {verCodigo ? 'Ocultar o código' : 'Ver o código'}
          </Button>
          {verCodigo && fallback}
        </div>
      )}
    </div>
  )
}
