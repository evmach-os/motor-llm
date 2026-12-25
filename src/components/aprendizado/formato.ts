// Formatação e textos compartilhados pelo menu Aprendizado e pelo modo Escolher da Conversa.
import { useEffect, useState } from 'react'
import type { EstadoDecisao, ModoExploracao, ParteRecompensa } from '@/api/tipos'
import { num } from '@/lib/formato'

/** O relógio da tela, para os "há 2 min" andarem sozinhos (sem depender de os dados mudarem). */
export function useAgora(intervaloMs = 5000): number {
  const [agora, setAgora] = useState(() => Date.now())
  useEffect(() => {
    const t = setInterval(() => setAgora(Date.now()), intervaloMs)
    return () => clearInterval(t)
  }, [intervaloMs])
  return agora
}

/** "agora", "há 40 s", "há 2 min", "há 3 h", "há 2 dias" (0 = nunca). */
export function haQuanto(unixMs: number, agora: number): string {
  if (!unixMs) return 'nunca'
  const s = Math.max(0, Math.floor((agora - unixMs) / 1000))
  if (s < 10) return 'agora'
  if (s < 60) return `há ${s} s`
  const m = Math.floor(s / 60)
  if (m < 60) return `há ${m} min`
  const h = Math.floor(m / 60)
  if (h < 24) return `há ${h} h`
  const d = Math.floor(h / 24)
  return d === 1 ? 'há 1 dia' : `há ${d} dias`
}

/** Data e hora completas (para o title do "há 2 min"). */
export function dataHora(unixMs: number): string {
  return unixMs ? new Date(unixMs).toLocaleString('pt-BR') : '—'
}

/** 0,62 → "62%"; abaixo de 10%, com uma casa ("3,5%"). */
export function pct(p: number): string {
  const v = p * 100
  return `${num(v, v > 0 && v < 10 ? 1 : 0)}%`
}

/** Recompensa com sinal: +3 · −1,5 · 0. */
export function comSinal(v: number, casas = 2): string {
  if (!Number.isFinite(v) || v === 0) return '0'
  return v > 0 ? `+${num(v, casas)}` : `−${num(-v, casas)}`
}

/** "matou_hostil +3 · creeper #77" (uma parte). */
export function textoParte(p: ParteRecompensa): string {
  return `${p.impacto} ${comSinal(p.valor)}${p.detalhe ? ` · ${p.detalhe}` : ''}`
}

/** O endereço de uma tarefa no menu Aprendizado. */
export function linkTarefa(modelo: string, tarefa: string): string {
  return `/aprendizado?modelo=${encodeURIComponent(modelo)}&tarefa=${encodeURIComponent(tarefa)}`
}

export const ESTADOS: Record<EstadoDecisao, { rotulo: string; explicacao: string; classe: string }> = {
  aberta: {
    rotulo: 'aberta',
    explicacao: 'esperando o resultado final do cliente (expira em 10 min sem ele)',
    classe: 'border-info/30 bg-info-muted text-info',
  },
  aprendida: {
    rotulo: 'aprendida',
    explicacao: 'voltou com o resultado final e virou experiência: já pesa nas próximas escolhas',
    classe: 'border-success/30 bg-success-muted text-success',
  },
  ignorada: {
    rotulo: 'ignorada',
    explicacao: 'o cliente disse que não executou a ação: fechou sem aprender',
    classe: 'border-border bg-muted text-muted-foreground',
  },
  expirada: {
    rotulo: 'expirada',
    explicacao: 'passou 10 min sem resultado final: fechou sem aprender',
    classe: 'border-warning/30 bg-warning-muted text-warning',
  },
}

export const MODOS_EXPLORACAO: { value: ModoExploracao; label: string; hint: string }[] = [
  { value: 'auto', label: 'automática', hint: 'explora de vez em quando, cada vez menos com a experiência' },
  { value: 'treino', label: 'treino', hint: 'explora 3× mais, até opções que o modelo subestima' },
  { value: 'desligada', label: 'desligada', hint: 'sempre a melhor opção (perigo crítico)' },
]
