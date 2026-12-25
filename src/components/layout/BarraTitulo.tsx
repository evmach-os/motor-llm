// A barra de título do app (a janela não tem a moldura do Windows): marca, selo Protótipo, o estado do
// modelo padrão e dos clientes do gRPC, e os botões da janela. Arrastar pela barra move a janela.
import { Copy, Minus, Square, X } from 'lucide-react'
import { cn } from '@evmach/ui'
import { dentroDoApp, janela } from '@/api/cliente'
import { useEstado } from '@/api/consultas'
import { NOME_SITUACAO, nomeDispositivo } from '@/lib/formato'

function Botao({ onClick, titulo, perigo, children }: { onClick: () => void; titulo: string; perigo?: boolean; children: React.ReactNode }) {
  return (
    <button
      type="button"
      title={titulo}
      aria-label={titulo}
      onClick={onClick}
      className={cn(
        'regiao-livre inline-flex h-10 w-12 items-center justify-center text-sidebar-foreground/80 transition-colors hover:bg-sidebar-foreground/10',
        perigo && 'hover:bg-destructive hover:text-destructive-foreground',
      )}
    >
      {children}
    </button>
  )
}

export function BarraTitulo() {
  const { data: estado } = useEstado()
  const padrao = estado?.modelos.find((m) => m.padrao)
  const pronto = padrao && (padrao.situacao === 'na_ram' || padrao.situacao === 'na_vram')
  const app = dentroDoApp()
  return (
    <header className="regiao-arrastavel relative flex h-10 shrink-0 select-none items-center justify-between border-b border-sidebar-foreground/10 bg-sidebar text-sidebar-foreground">
      {/* faixa fina no topo: redimensionar pela borda de cima */}
      {app && <div className="regiao-livre absolute inset-x-0 top-0 h-1 cursor-n-resize" onMouseDown={() => janela('redimensionar-topo')} />}
      <div className="flex min-w-0 items-center gap-3 pl-4">
        {/* fundo escuro ⇒ variante branca da marca */}
        <img src="/evmach-horizontal-branca.svg" alt="EvMach" className="h-5 w-auto" draggable={false} />
        <span className="text-sm font-semibold tracking-wide">Motor LLM</span>
        <span className="rounded-full border border-accent/60 px-2 py-0.5 text-[10px] font-semibold uppercase tracking-wider text-accent">Protótipo</span>
      </div>
      <div className="flex min-w-0 items-center gap-2 text-xs text-sidebar-foreground/80">
        {padrao && (
          <span className="inline-flex items-center gap-1.5 truncate">
            <span className={cn('h-2 w-2 rounded-full', pronto ? 'bg-success' : padrao.situacao === 'erro' ? 'bg-destructive' : 'bg-warning')} />
            {padrao.nome} · {nomeDispositivo(padrao.dispositivo, estado?.placas)} · {NOME_SITUACAO[padrao.situacao]}
            {padrao.situacao === 'carregando' && ` ${Math.round(padrao.progresso * 100)}%`}
          </span>
        )}
        {estado && (
          <span className="rounded-full bg-sidebar-foreground/10 px-2 py-0.5">
            gRPC: {estado.clientes} {estado.clientes === 1 ? 'cliente' : 'clientes'}
          </span>
        )}
      </div>
      <div className="flex items-center">
        {app ? (
          <>
            <Botao titulo="Minimizar" onClick={() => janela('minimizar')}>
              <Minus className="h-4 w-4" />
            </Botao>
            <Botao titulo="Maximizar / restaurar" onClick={() => janela('maximizar')}>
              <Square className="h-3.5 w-3.5" />
            </Botao>
            <Botao titulo="Fechar (o motor continua na bandeja; para sair, use a bandeja)" perigo onClick={() => janela('fechar')}>
              <X className="h-4 w-4" />
            </Botao>
          </>
        ) : (
          <span className="pr-4 text-xs text-sidebar-foreground/60" title="Aberto no navegador (desenvolvimento)">
            <Copy className="inline h-3 w-3" /> navegador
          </span>
        )}
      </div>
    </header>
  )
}
