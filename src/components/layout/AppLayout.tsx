import { NavLink, Outlet } from 'react-router-dom'
import { Box, Boxes, Cable, Clapperboard, Gauge, GraduationCap, Image, MessageSquare, Microscope, Music, PersonStanding, Scale, Settings, TriangleAlert, Volume2, type LucideIcon } from 'lucide-react'
import { cn } from '@evmach/ui'
import { useEstado } from '@/api/consultas'
import { BarraTitulo } from './BarraTitulo'

interface Item { to: string; label: string; icon: LucideIcon; end?: boolean }

const GRUPOS: { titulo: string; itens: Item[] }[] = [
  {
    titulo: 'Criar',
    itens: [
      { to: '/', label: 'Conversa', icon: MessageSquare, end: true },
      { to: '/imagens', label: 'Imagens', icon: Image },
      { to: '/video', label: 'Vídeo', icon: Clapperboard },
      { to: '/3d', label: 'Modelos 3D', icon: Box },
      { to: '/animacao', label: 'Animação', icon: PersonStanding },
      { to: '/voz', label: 'Voz', icon: Volume2 },
      { to: '/sons', label: 'Sons', icon: Music },
    ],
  },
  {
    titulo: 'Modelos',
    itens: [
      { to: '/modelos', label: 'Modelos', icon: Boxes },
      { to: '/comparar', label: 'Comparar', icon: Scale },
      { to: '/aprendizado', label: 'Aprendizado', icon: GraduationCap },
    ],
  },
  {
    titulo: 'Acompanhar',
    itens: [
      { to: '/conexoes', label: 'Conexões', icon: Cable },
      { to: '/desempenho', label: 'Desempenho', icon: Gauge },
      { to: '/depuracao', label: 'Depuração', icon: Microscope },
    ],
  },
]

function ItemDoMenu({ to, label, icon: Icon, end }: Item) {
  return (
    <NavLink
      to={to}
      end={end}
      className={({ isActive }) =>
        cn(
          'flex items-center gap-2 rounded-md px-3 py-1.5 text-sm text-sidebar-foreground/80 hover:bg-sidebar-foreground/10',
          isActive && 'bg-sidebar-accent text-sidebar-accent-foreground',
        )
      }
    >
      <Icon className="h-4 w-4" />
      {label}
    </NavLink>
  )
}

function Avisos() {
  const { data } = useEstado()
  if (!data?.avisos.length) return null
  return (
    <div className="border-b border-warning/30 bg-warning-muted px-[var(--layout-gutter)] py-2 text-sm text-warning">
      {data.avisos.map((a) => (
        <p key={a} className="flex items-center gap-2">
          <TriangleAlert className="h-4 w-4 shrink-0" /> {a}
        </p>
      ))}
    </div>
  )
}

export function AppLayout() {
  return (
    <div className="flex h-screen w-full flex-col overflow-hidden">
      <BarraTitulo />
      <div className="flex min-h-0 flex-1">
        <aside className="flex w-52 shrink-0 flex-col border-r border-sidebar-foreground/10 bg-sidebar">
          <nav aria-label="Menu" className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto p-2">
            {GRUPOS.map((g) => (
              <div key={g.titulo} role="group" aria-label={g.titulo} className="flex flex-col gap-0.5">
                <p className="px-3 pb-0.5 text-xs font-medium text-sidebar-foreground/60">{g.titulo}</p>
                {g.itens.map((i) => (
                  <ItemDoMenu key={i.to} {...i} />
                ))}
              </div>
            ))}
          </nav>
          {/* fora da rolagem: sempre à mão */}
          <div className="border-t border-sidebar-foreground/10 p-2">
            <ItemDoMenu to="/configuracoes" label="Configurações" icon={Settings} />
          </div>
        </aside>
        {/* `relative`: a área rolável é o ancestral posicionado. Sem isso, o input nativo escondido dos checkboxes
            e selects (position: absolute) se posicionava pela janela, escapava da rolagem interna e fazia a
            JANELA inteira rolar (tela Modelos, com a lista de recomendados) */}
        <main className="relative flex min-h-0 min-w-0 flex-1 flex-col overflow-y-auto">
          <Avisos />
          <div className="flex min-h-0 flex-1 flex-col p-[var(--layout-gutter)]">
            <Outlet />
          </div>
        </main>
      </div>
    </div>
  )
}
