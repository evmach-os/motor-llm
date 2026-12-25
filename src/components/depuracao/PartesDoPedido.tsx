// O pedido em partes separadas: sistema, mensagens por papel, imagens (miniatura que amplia), ferramentas e resposta.
// O protocolo não distingue "contexto" de "pergunta": as duas chegam como mensagens, então a tela as mostra por papel,
// sem adivinhar qual é qual.
import { useState, type ReactNode } from 'react'
import { ImageOff } from 'lucide-react'
import { Badge, Dialog, DialogContent, DialogHeader, DialogTitle, cn } from '@evmach/ui'
import { urlImagemPedido } from '@/api/cliente'
import { usosDoPedido, type Pedido } from '@/api/registro'
import type { ConteudoChamada } from '@/api/tipos'
import { ms } from '@/lib/formato'

export function Bloco({ titulo, extra, children }: { titulo: ReactNode; extra?: ReactNode; children: ReactNode }) {
  return (
    <section className="space-y-1">
      <h3 className="flex flex-wrap items-center gap-2 text-xs font-semibold uppercase tracking-wide text-muted-foreground">
        {titulo} {extra}
      </h3>
      {children}
    </section>
  )
}

export function Texto({ children, className }: { children: string | null | undefined; className?: string }) {
  if (children === null || children === undefined) return <p className="text-sm text-muted-foreground">não registrado</p>
  if (children === '') return <p className="text-sm text-muted-foreground">(vazio)</p>
  return <pre className={cn('max-h-96 overflow-auto whitespace-pre-wrap rounded-md border border-border bg-muted/40 p-2 text-sm', className)}>{children}</pre>
}

/** Miniatura que amplia. A imagem dos pedidos comuns só existe enquanto está na memória do motor. */
export function Miniatura({ src, legenda }: { src: string; legenda: string }) {
  const [aberta, setAberta] = useState(false)
  const [falhou, setFalhou] = useState(false)
  if (falhou)
    return (
      <span className="inline-flex h-24 items-center gap-2 rounded-md border border-dashed border-border px-3 text-xs text-muted-foreground">
        <ImageOff className="h-4 w-4" /> {legenda}: não está mais guardada
      </span>
    )
  return (
    <>
      <button
        type="button"
        title={`${legenda} — clique para ampliar`}
        aria-label={`Ampliar ${legenda}`}
        className="rounded-md border border-border focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        onClick={() => setAberta(true)}
      >
        <img src={src} alt={legenda} className="h-24 rounded-md object-contain" onError={() => setFalhou(true)} />
      </button>
      <Dialog open={aberta} onOpenChange={setAberta}>
        <DialogContent className="max-w-[90vw]">
          <DialogHeader>
            <DialogTitle>{legenda}</DialogTitle>
          </DialogHeader>
          <img src={src} alt={legenda} className="max-h-[75vh] w-full object-contain" />
        </DialogContent>
      </Dialog>
    </>
  )
}

function Ferramenta({ nome, argumentos, resultado, extra, erro }: { nome: string; argumentos: string | null; resultado?: string | null; extra?: string; erro?: boolean }) {
  return (
    <div className="space-y-1 rounded-md border border-border p-2 text-sm">
      <p>
        <code className="font-mono font-medium">{nome}</code> {extra && <span className="text-xs text-muted-foreground">{extra}</span>} {erro && <Badge variant="destructive">erro</Badge>}
      </p>
      <p className="text-xs text-muted-foreground">argumentos</p>
      <Texto className="max-h-40 text-xs">{argumentos}</Texto>
      <p className="text-xs text-muted-foreground">resultado</p>
      {resultado === undefined ? (
        <p className="text-xs text-muted-foreground">quem executa é o programa: o resultado chega no pedido seguinte</p>
      ) : (
        <Texto className="max-h-40 text-xs">{resultado}</Texto>
      )}
    </div>
  )
}

const PAPEIS: Record<string, string> = {
  user: 'mensagem do usuário (user)',
  assistant: 'resposta anterior (assistant)',
  tool: 'resultado de ferramenta (tool)',
  system: 'sistema (system)',
}

export function PartesDoPedido({ p }: { p: Pedido }) {
  const usos = usosDoPedido(p)
  const chamadas = p.fim?.chamadas ?? []
  const raciocinio = p.fim?.pensamento || p.pensamento
  return (
    <div className="space-y-4">
      <Bloco titulo="sistema">
        <Texto>{p.sistema}</Texto>
      </Bloco>
      {(p.anteriores ?? 0) > 0 && (
        <p className="text-xs text-muted-foreground">
          A sessão já tinha {p.anteriores} {p.anteriores === 1 ? 'mensagem' : 'mensagens'} antes deste pedido: elas estão nos pedidos anteriores da sessão <code>{p.sessao}</code>. Abaixo, só
          as novas.
        </p>
      )}
      {p.mensagens.length === 0 && <p className="text-sm text-muted-foreground">Sem mensagem nova: o programa pediu para continuar a conversa, ou o pedido foi recusado antes de ser lido.</p>}
      {p.mensagens.map((m, i) => (
        <Bloco key={i} titulo={PAPEIS[m.papel] ?? m.papel} extra={m.ferramenta ? <code className="normal-case">{m.ferramenta}</code> : undefined}>
          {(m.texto || !m.imagens?.length) && <Texto>{m.texto}</Texto>}
          {!!m.imagens?.length && (
            <div className="flex flex-wrap gap-2 pt-1">
              {m.imagens.map((x, n) => (
                <Miniatura key={`${x.id}-${n}`} src={urlImagemPedido(x.id)} legenda={`imagem ${n + 1} (${x.largura} × ${x.altura})`} />
              ))}
            </div>
          )}
        </Bloco>
      ))}
      {(usos.length > 0 || chamadas.length > 0) && (
        <Bloco titulo="ferramentas">
          <div className="space-y-2">
            {usos.map((u, i) => (
              <Ferramenta key={`u${i}`} nome={u.nome} argumentos={u.argumentos_json} resultado={u.resultado} erro={u.erro} extra={`executada pelo motor · ${ms(u.ms)}`} />
            ))}
            {chamadas.map((c) => (
              <Ferramenta key={c.chamada_id} nome={c.nome} argumentos={c.argumentos_json} extra="pedida ao programa" />
            ))}
          </div>
        </Bloco>
      )}
      {raciocinio && (
        <Bloco titulo="raciocínio">
          <Texto>{raciocinio}</Texto>
        </Bloco>
      )}
      <Bloco titulo="resposta" extra={p.fim ? <span className="normal-case">fim: {p.fim.motivo}</span> : undefined}>
        {p.erro ? <p className="text-sm text-destructive">{p.erro}</p> : <Texto>{p.fim ? p.fim.texto : p.resposta || 'gerando…'}</Texto>}
      </Bloco>
    </div>
  )
}

interface BlocoCorpo {
  text?: string
  image_url?: { url?: string }
  source?: { data?: string }
}

/** As mensagens do corpo enviado ao provedor (as duas famílias de API), por papel. */
function mensagensDoCorpo(corpo: unknown): { sistema: string | null; mensagens: { papel: string; texto: string }[] } {
  const c = (corpo ?? {}) as { system?: unknown; messages?: { role?: string; content?: unknown; tool_calls?: unknown }[] }
  const texto = (v: unknown): string => {
    if (typeof v === 'string') return v
    if (!Array.isArray(v)) return v === null || v === undefined ? '' : JSON.stringify(v, null, 2)
    return (v as BlocoCorpo[]).map((b) => b.text ?? b.image_url?.url ?? b.source?.data ?? JSON.stringify(b, null, 2)).join('\n')
  }
  const mensagens = (c.messages ?? []).map((m) => ({
    papel: m.role ?? '?',
    texto: [texto(m.content), m.tool_calls ? JSON.stringify(m.tool_calls, null, 2) : ''].filter(Boolean).join('\n'),
  }))
  return { sistema: typeof c.system === 'string' ? c.system : null, mensagens }
}

/** O que foi enviado ao provedor (a conversa inteira) e o que voltou, em partes. */
export function PartesDaChamada({ k }: { k: ConteudoChamada }) {
  const { sistema, mensagens } = mensagensDoCorpo(k.pedido)
  return (
    <div className="space-y-4">
      {sistema !== null && (
        <Bloco titulo="sistema">
          <Texto>{sistema}</Texto>
        </Bloco>
      )}
      {mensagens.map((m, i) => (
        <Bloco key={i} titulo={PAPEIS[m.papel] ?? m.papel}>
          <Texto>{m.texto}</Texto>
        </Bloco>
      ))}
      {k.imagens.length > 0 && (
        <Bloco titulo="imagens enviadas">
          <div className="flex flex-wrap gap-2">
            {k.imagens.map((src, i) => (
              <Miniatura key={i} src={src} legenda={`imagem ${i + 1}`} />
            ))}
          </div>
        </Bloco>
      )}
      {k.ferramentas.length > 0 && (
        <Bloco titulo="ferramentas que o modelo chamou">
          <div className="space-y-2">
            {k.ferramentas.map((f, i) => (
              <Ferramenta key={i} nome={f.nome} argumentos={f.argumentos} extra={f.id} />
            ))}
          </div>
        </Bloco>
      )}
      {k.pensamento && (
        <Bloco titulo="raciocínio">
          <Texto>{k.pensamento}</Texto>
        </Bloco>
      )}
      <Bloco titulo="resposta">
        <Texto>{k.resposta}</Texto>
      </Bloco>
    </div>
  )
}
