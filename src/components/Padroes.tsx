// O ÚNICO lugar que escolhe os padrões: o principal e a reserva de cada função, e a personagem que fala. Cada linha grava
// na hora, sem mexer nas outras. As demais telas só mostram o padrão (`PadraoAtual`), com um link para cá.
import { useState } from 'react'
import { Link } from 'react-router-dom'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Card, CardContent, CardHeader, CardTitle, Field, SelectField, type SelectFieldOption } from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import { useEstado, usePadroes, useVoz } from '@/api/consultas'
import type { Funcao, PadraoFuncao, UsoLocal } from '@/api/tipos'
import { RotuloComAjuda, type AjudaProps } from '@/components/ajuda'
import { Sugestao } from '@/components/Conjuntos'
import { sugerido } from '@/components/modelos/abas'
import { useComConsentimento } from '@/components/useComConsentimento'
import { opcoesDeNivel } from '@/lib/niveis'

const AQUI = 'Neste computador'
const ONLINE = 'Online (os dados saem daqui)'
const NIVEL = 'Por nível de memória (neste computador)'

const TEXTOS: Record<Funcao, { nome: string; semModelo?: string; semReserva: string; ajuda: AjudaProps }> = {
  texto: {
    nome: 'Texto e imagem',
    semReserva: '(o de fábrica)',
    ajuda: {
      titulo: 'Padrão de texto e imagem',
      paraQueServe: 'O modelo de conversa usado quando o pedido não diz qual.',
      comoConfigurar: 'Escolha o que os programas mais usam e deixe-o pré-carregado (tela Modelos). A reserva é sempre local: assume quando o principal é online e o consentimento não vale.',
      exemplo: 'Principal anthropic:claude-sonnet-5-6 com reserva gemma-4-E2B-it: ao revogar, os pedidos sem modelo voltam na hora para o Gemma.',
    },
  },
  transcricao: {
    nome: 'Fala para texto',
    semModelo: '(o recomendado)',
    semReserva: '(nenhuma)',
    ajuda: {
      titulo: 'Padrão de fala para texto',
      paraQueServe: 'O modelo que transcreve o microfone e o som do jogo quando o programa não diz qual.',
      comoConfigurar: 'Baixe o modelo em Modelos › Locais › Audição. A reserva assume enquanto o principal não está baixado.',
      exemplo: 'Principal whisper-large-v3-turbo com reserva whisper-small: enquanto o grande não termina de baixar, o pequeno transcreve.',
    },
  },
  voz: {
    nome: 'Texto para voz',
    semModelo: '(o da voz, ou o deste computador)',
    semReserva: '(nenhuma)',
    ajuda: {
      titulo: 'Padrão de texto para voz',
      paraQueServe: 'O modelo que fala quando o programa não diz qual.',
      comoConfigurar: 'Vazio usa o modelo para o qual a voz padrão foi criada. A reserva só entra se o principal falhar antes de começar a falar, e só se a mesma voz existir nela.',
      exemplo: 'Principal azure:MAI-Voice-2.1-Flash com reserva gemini:gemini-3.8-flash-tts: se a Azure recusar, a frase inteira sai pelo Gemini.',
    },
  },
  '3d': {
    nome: 'Modelos 3D',
    semModelo: '(nenhum: o programa precisa dizer)',
    semReserva: '(nenhuma)',
    ajuda: {
      titulo: 'Padrão de modelos 3D',
      paraQueServe: 'Onde os modelos 3D são gerados quando o programa não diz o provedor.',
      comoConfigurar: 'Escolha um provedor com chave ou “neste computador”. A reserva assume quando o principal não está pronto (sem aceite, sem chave ou não instalado).',
      exemplo: 'Principal tripo com reserva local: sem a chave da Tripo, a imagem vira 3D neste computador.',
      atencao: 'Nos provedores, cada modelo 3D é cobrado na sua conta.',
    },
  },
  imagem: {
    nome: 'Gerar imagens',
    semModelo: '(o primeiro baixado)',
    semReserva: '(nenhuma)',
    ajuda: {
      titulo: 'Padrão de imagens',
      paraQueServe: 'O modelo que gera quando o programa não diz qual.',
      comoConfigurar: 'Escolha um modelo baixado em Modelos › Locais › Imagem. Se ele não fizer o modo pedido (editar, por exemplo), assume a reserva e, sem ela, o primeiro baixado que faz.',
      exemplo: 'Principal z-image-turbo com reserva qwen-image-edit-2511: o texto vira imagem no primeiro, e as edições vão para o segundo.',
    },
  },
  musica: {
    nome: 'Música',
    semModelo: '(o primeiro baixado)',
    semReserva: '(nenhuma)',
    ajuda: {
      titulo: 'Padrão de música',
      paraQueServe: 'O modelo que compõe quando o programa não diz qual.',
      comoConfigurar: 'Baixe o modelo em Modelos › Locais › Áudio. A reserva assume enquanto o principal não está baixado.',
      exemplo: 'Principal ace-step-1.5-turbo; numa placa pequena, o ace-step-1.5-turbo-leve.',
    },
  },
  efeito: {
    nome: 'Efeitos sonoros',
    semModelo: '(o primeiro baixado)',
    semReserva: '(nenhuma)',
    ajuda: {
      titulo: 'Padrão de efeitos sonoros',
      paraQueServe: 'O modelo que faz os efeitos quando o programa não diz qual.',
      comoConfigurar: 'Baixe o modelo em Modelos › Locais › Áudio.',
      exemplo: 'O jogo pede “rain on a tin roof” e recebe o WAV do moss-soundeffect-v2.',
    },
  },
  video: {
    nome: 'Vídeo',
    semModelo: '(o primeiro baixado)',
    semReserva: '(nenhuma)',
    ajuda: {
      titulo: 'Padrão de vídeo',
      paraQueServe: 'O modelo que cria ou muda vídeos quando o programa não diz qual.',
      comoConfigurar: 'Baixe o modelo em Modelos › Locais › Vídeo. A reserva assume enquanto o principal não está baixado.',
      exemplo: 'Principal um modelo grande, com um menor de reserva para quando ele não estiver baixado.',
    },
  },
  movimento: {
    nome: 'Vídeo para animação',
    semModelo: '(o primeiro baixado)',
    semReserva: '(nenhuma)',
    ajuda: {
      titulo: 'Padrão de vídeo para animação',
      paraQueServe: 'O modelo que tira o movimento de um vídeo quando o programa não diz qual.',
      comoConfigurar: 'Baixe o modelo em Modelos › Locais › Animação. A reserva assume enquanto o principal não está baixado.',
      exemplo: 'Principal gem-x com reserva gem-x-leve, que não corrige pés que escorregam.',
    },
  },
}

/** Primeiro os níveis, depois os modelos daqui e por fim os online: cada bloco seguido, como a lista pede. */
function emBlocos(niveis: SelectFieldOption[], modelos: (SelectFieldOption & { online: boolean })[]): SelectFieldOption[] {
  const bloco = (online: boolean) => modelos.filter((m) => m.online === online).map(({ value, label, hint }) => ({ value, label, hint, group: online ? ONLINE : AQUI }))
  return [...niveis.map((n) => ({ ...n, group: NIVEL })), ...bloco(false), ...bloco(true)]
}

/** Os locais das telas Imagens e Sons, com os níveis no formato comum. */
function locais(modelos: { id: string; nome: string; nivel: 'baixo' | 'medio' | 'alto' | null; vram: number; ram: number; medido: boolean; baixado: boolean }[]): SelectFieldOption[] {
  const uso = (m: (typeof modelos)[number]): UsoLocal => ({ nivel: m.nivel ?? '', bytes_vram: m.vram, bytes_ram: m.ram, medido: m.medido, cabe: 'agora' })
  return emBlocos(
    opcoesDeNivel(modelos.filter((m) => m.baixado).map((m) => ({ nome: m.nome, uso: uso(m) }))),
    modelos.map((m) => ({ value: m.id, label: m.nome, hint: m.baixado ? undefined : 'ainda não baixado', online: false })),
  )
}

function useOpcoes(funcao: Funcao): SelectFieldOption[] {
  const { data: estado } = useEstado()
  const { data: padroes } = usePadroes()
  const { data: fala } = useQuery({ queryKey: ['fala'], queryFn: api.fala, enabled: funcao === 'transcricao' })
  const { data: tresd } = useQuery({ queryKey: ['3d'], queryFn: api.tresd, enabled: funcao === '3d' })
  const { data: voz } = useVoz(funcao === 'voz')
  const { data: imagens } = useQuery({ queryKey: ['imagens'], queryFn: api.imagens, enabled: funcao === 'imagem' })
  const { data: som } = useQuery({ queryKey: ['som'], queryFn: api.som, enabled: funcao === 'musica' || funcao === 'efeito' })
  const { data: baixaveis } = useQuery({ queryKey: ['baixaveis'], queryFn: () => api.baixaveis(), enabled: funcao === 'video' })
  const { data: movimento } = useQuery({ queryKey: ['movimento'], queryFn: api.movimento, enabled: funcao === 'movimento' })
  switch (funcao) {
    case 'texto': {
      const modelos = (estado?.modelos ?? []).filter((m, i, a) => m.situacao !== 'ausente' && a.findIndex((x) => x.nome === m.nome) === i)
      return emBlocos(
        opcoesDeNivel(modelos.filter((m) => !m.online)),
        modelos.map((m) => ({ value: m.nome, label: m.nome, online: !!m.online })),
      )
    }
    case 'transcricao':
      return emBlocos(
        opcoesDeNivel((fala?.modelos ?? []).filter((m) => m.baixado)),
        (fala?.modelos ?? []).map((m) => ({ value: m.nome, label: m.nome, hint: m.baixado ? undefined : 'ainda não baixado', online: false })),
      )
    case 'voz':
      return emBlocos(
        opcoesDeNivel((voz?.modelos ?? []).filter((m) => !m.online && m.pronto)),
        (voz?.modelos ?? []).map((m) => ({ value: m.nome, label: m.nome, hint: m.pronto ? undefined : m.motivo, online: m.online })),
      )
    case 'imagem': {
      const p = padroes?.find((x) => x.funcao === 'imagem')
      return locais((imagens?.modelos ?? []).filter((m) => m.baixado || sugerido(m.id) || m.id === p?.modelo || m.id === p?.reserva))
    }
    case 'musica':
      return locais((som?.modelos ?? []).filter((m) => m.musica))
    case 'efeito':
      return locais((som?.modelos ?? []).filter((m) => m.efeito))
    case 'video':
      return emBlocos(
        [],
        (baixaveis?.modelos ?? []).filter((b) => b.funcao === 'video' && !b.habilidades.includes('video_quadros')).map((b) => ({ value: b.id, label: b.nome, hint: b.estado === 'pronto' ? undefined : 'ainda não baixado', online: false })),
      )
    case 'movimento':
      return locais(movimento?.modelos ?? [])
    case '3d':
      return emBlocos(
        [],
        [
          { value: 'local', label: 'neste computador', hint: tresd?.local.modelos.some((m) => m.baixado) ? 'o melhor modelo baixado' : 'nenhum modelo 3D baixado', online: false },
          ...(tresd?.provedores ?? []).flatMap((p) => [
            { value: p.id, label: p.nome, hint: p.chave ? undefined : 'sem chave', online: true },
            ...p.modelos.map((m) => ({ value: `${p.id}:${m.id}`, label: `${p.nome}: ${m.id}`, hint: m.descricao, online: true })),
          ]),
        ],
      )
  }
}

/** O que vale agora, e se é o principal ou outro no lugar dele. */
function emUso(p: PadraoFuncao): { texto: string; classe: string } {
  if (!p.em_uso && !p.modelo && !p.reserva && p.funcao === '3d') return { texto: 'nenhum escolhido', classe: 'text-muted-foreground' }
  if (!p.em_uso && !p.modelo && !p.reserva && ['imagem', 'musica', 'efeito', 'video', 'movimento'].includes(p.funcao)) return { texto: 'o primeiro baixado que faz o que se pede', classe: 'text-muted-foreground' }
  if (!p.em_uso) return { texto: 'nada disponível: nem o principal, nem a reserva', classe: 'text-warning' }
  // um nível ou "o recomendado" já escolhe o modelo sozinho: só um nome pode ter sido trocado
  const nome = p.modelo && !p.modelo.startsWith('@') ? p.modelo : ''
  if (nome && nome !== p.em_uso) return { texto: `${p.em_uso}, porque o principal não está disponível`, classe: 'text-warning' }
  return { texto: p.em_uso === 'local' ? 'neste computador' : p.em_uso, classe: 'text-success' }
}

/** O padrão de uma função, só para ler. É o que as outras telas mostram. */
export function PadraoAtual({ funcao }: { funcao: Funcao }) {
  const { data } = usePadroes()
  const p = data?.find((x) => x.funcao === funcao)
  if (!p) return null
  const uso = emUso(p)
  return (
    <p className="flex flex-wrap items-center gap-x-2 rounded-md border border-border px-3 py-2 text-sm">
      <span>
        Padrão de {funcao === '3d' ? 'modelos 3D' : TEXTOS[funcao].nome.toLowerCase()}: <b className={uso.classe}>{uso.texto}</b>
      </span>
      <Link to="/configuracoes" className="text-primary underline">
        Mudar em Configurações
      </Link>
    </p>
  )
}

function Personagem({ aoErrar }: { aoErrar: (e: string) => void }) {
  const qc = useQueryClient()
  const { data } = useVoz()
  const escolher = async (id: string) => {
    aoErrar('')
    try {
      await api.escolherVoz(id)
    } catch (e) {
      aoErrar(mensagemDeErro(e))
    }
    await Promise.all([['voz'], ['padroes']].map((queryKey) => qc.invalidateQueries({ queryKey })))
  }
  return (
    <Field label="personagem que fala">
      <SelectField
        className="w-full"
        value={data?.vozes.find((v) => v.padrao)?.id ?? ''}
        onChange={(id) => void escolher(id)}
        placeholder={data?.vozes.length ? 'Escolha uma voz' : 'crie uma voz na tela Voz'}
        disabled={!data?.vozes.length}
        options={(data?.vozes ?? []).map((v) => ({ value: v.id, label: v.nome, hint: [v.idioma, v.genero, v.faixa].filter(Boolean).join(' · ') }))}
        aria-label="Personagem que fala"
      />
    </Field>
  )
}

function LinhaPadrao({ funcao }: { funcao: Funcao }) {
  const qc = useQueryClient()
  const { data } = usePadroes()
  const opcoes = useOpcoes(funcao)
  const { rodar, dialogo } = useComConsentimento()
  const [erro, setErro] = useState('')
  const t = TEXTOS[funcao]
  const p = data?.find((x) => x.funcao === funcao)
  if (!p) return null
  const gravar = async (modelo: string, reserva: string) => {
    setErro('')
    try {
      await rodar(async () => {
        qc.setQueryData(['padroes'], await api.gravarPadrao(funcao, modelo, reserva))
        await Promise.all([['config'], ['estado'], ['online'], ['voz'], ['conjuntos']].map((queryKey) => qc.invalidateQueries({ queryKey })))
      })
    } catch (e) {
      setErro(mensagemDeErro(e))
    }
  }
  // um escolhido que sumiu da lista continua à vista
  const com = (v: string, l: SelectFieldOption[]) => (v && !l.some((o) => o.value === v) ? [...l, { value: v, label: v, hint: 'não está na lista agora' }] : l)
  // a reserva de texto é sempre local
  const reservas = opcoes.filter((o) => o.value !== p.modelo && !(funcao === 'texto' && o.group === ONLINE))
  const uso = emUso(p)
  return (
    <div className="space-y-2 border-b border-border pb-4 last:border-0 last:pb-0">
      <RotuloComAjuda {...t.ajuda}>
        <span className="text-sm font-medium">{t.nome}</span>
      </RotuloComAjuda>
      <div className={funcao === 'voz' ? 'grid gap-3 md:grid-cols-3' : 'grid gap-3 md:grid-cols-2'}>
        <Field label="principal">
          <SelectField
            className="w-full"
            value={p.modelo}
            onChange={(v) => void gravar(v, v === p.reserva ? '' : p.reserva)}
            emptyOption={t.semModelo}
            options={com(p.modelo, opcoes)}
            aria-label={`${t.nome}: principal`}
          />
        </Field>
        <Field label="reserva, se o principal não puder">
          <SelectField className="w-full" value={p.reserva} onChange={(v) => void gravar(p.modelo, v)} emptyOption={t.semReserva} options={com(p.reserva, reservas)} aria-label={`${t.nome}: reserva`} />
        </Field>
        {funcao === 'voz' && <Personagem aoErrar={setErro} />}
      </div>
      <p className="text-xs text-muted-foreground">
        Usando agora: <span className={uso.classe}>{uso.texto}</span>
      </p>
      {erro && <p className="text-sm text-destructive">{erro}</p>}
      {dialogo}
    </div>
  )
}

export function CartaoPadroes() {
  return (
    <Card>
      <CardHeader className="pb-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <CardTitle className="text-base">Modelos padrão</CardTitle>
          <Sugestao />
        </div>
        <p className="text-sm text-muted-foreground">
          O que o motor usa quando o programa não diz qual modelo quer. Só se escolhe aqui, e vale na hora. O modelo escolhido na Conversa, no teste de fala ou ao gerar um 3D vale só ali.
        </p>
      </CardHeader>
      <CardContent className="space-y-4">
        {(['texto', 'transcricao', 'voz', '3d', 'imagem', 'musica', 'efeito', 'video', 'movimento'] as const).map((f) => (
          <LinhaPadrao key={f} funcao={f} />
        ))}
      </CardContent>
    </Card>
  )
}
