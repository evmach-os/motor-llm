// Todos os modelos num lugar só. Em cima, Locais ou Online; abaixo, uma aba por função. Em Locais: o padrão, a memória, os
// recomendados para baixar, o que está baixando e os que já estão aqui, com os ajustes de cada um. "Adicionar modelo" traz
// qualquer outro das famílias que o motor roda, do Hugging Face ou deste computador. As últimas abas ficam lembradas.
import { useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { Globe, HardDrive, Plus, Trash2 } from 'lucide-react'
import { Button, Tabs, TabsContent, TabsList, TabsTrigger } from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import { useAba, useBaixaveis, useConfig, useEstado, usePadroes } from '@/api/consultas'
import type { Adicionado, Baixavel, Funcao, PedidoCadastro } from '@/api/tipos'
import { AbaOnline } from '@/components/Online'
import { PadraoAtual } from '@/components/Padroes'
import { ABAS, NOME_FUNCAO, TEXTO_ABA, andando, chaveDe, noMeio, sugerido, type Aba } from '@/components/modelos/abas'
import { DialogoAdicionar } from '@/components/modelos/Adicionar'
import { useAcaoDeModelo } from '@/components/modelos/atualizar'
import { CartaoBaixado } from '@/components/modelos/CartaoBaixado'
import { CartaoTexto } from '@/components/modelos/CartaoTexto'
import { CartaoParaBaixar } from '@/components/modelos/ParaBaixar'
import { Erro, Memoria } from '@/components/modelos/partes'
import { bytes } from '@/lib/formato'

const ONDE = ['locais', 'online'] as const

/** A instalação do TripoSR em Python, de versões anteriores: só ocupa disco. */
function AntigaDo3d() {
  const { data } = useQuery({ queryKey: ['3d'], queryFn: api.tresd })
  const { fazer, erro, ocupado } = useAcaoDeModelo()
  const antiga = data?.local.antiga
  if (!antiga) return null
  return (
    <div className="space-y-2 rounded-md border border-warning p-3 text-sm">
      <p>
        A instalação antiga do TripoSR (com Python) não é mais usada e ocupa {bytes(antiga.bytes)}, em <span className="break-all">{antiga.pasta}</span>. Os modelos 3D que você já gerou ficam.
      </p>
      <Button variant="outline" size="sm" disabled={ocupado} onClick={() => void fazer(api.removerAntiga3d)}>
        <Trash2 className="h-4 w-4" /> Remover a instalação antiga
      </Button>
      <Erro>{erro}</Erro>
    </div>
  )
}

function Locais({ aba, novo, aoTrocarFormato }: { aba: Aba; novo: string; aoTrocarFormato: (p: PedidoCadastro) => void }) {
  const { data: estado } = useEstado()
  const { data: config } = useConfig()
  const { data: padroes } = usePadroes()
  const { data, error } = useBaixaveis()
  const { data: cadastro } = useQuery({ queryKey: ['cadastro'], queryFn: api.cadastro })
  const { data: medidos } = useQuery({ queryKey: ['recomendados'], queryFn: api.recomendados, enabled: aba === 'texto' })
  const { data: fala } = useQuery({ queryKey: ['fala'], queryFn: api.fala, enabled: aba === 'audicao' })
  const [filtro, setFiltro] = useState<Funcao | ''>('')
  if (error) return <Erro>{mensagemDeErro(error)}</Erro>
  if (!estado || !config || !data) return <p className="text-sm text-muted-foreground">carregando…</p>
  const t = TEXTO_ABA[aba]
  const daAba = data.modelos.filter((b) => b.habilidades.some((h) => t.habilidades.includes(h)) && (aba !== 'audio' || !filtro || b.funcao === filtro))
  // o apontado que sumiu do disco continua entre os da pessoa, com o motivo
  const aqui = daAba.filter((b) => b.estado === 'pronto' || (b.origem === 'local' && !andando(b)))
  const baixando = daAba.filter((b) => !aqui.includes(b) && noMeio(b))
  const faltam = daAba.filter((b) => !aqui.includes(b) && !noMeio(b))
  const recomendados = faltam.filter((b) => b.origem === 'catalogo' && sugerido(b.id))
  const adicionados = faltam.filter((b) => b.origem !== 'catalogo')
  const doCadastro = (b: Baixavel) => cadastro?.find((a) => a.funcao === b.funcao && a.id === b.id)
  const paraBaixar = (l: Baixavel[]) => (
    <ul className="grid gap-3 xl:grid-cols-2">
      {l.map((b) => {
        const chave = chaveDe(b)
        return <CartaoParaBaixar key={chave === novo ? `${chave}!` : chave} b={b} livre={data.disco_livre} perguntar={chave === novo} medidas={aba === 'texto' ? medidos?.recomendados.find((r) => r.pasta === b.id) : undefined} />
      })}
    </ul>
  )
  return (
    <div className="space-y-6">
      <div className="space-y-3">
        <p className="text-sm text-muted-foreground">{t.explica} Rodam nesta máquina: nada sai do computador.</p>
        <div className="flex flex-wrap gap-2">
          {t.funcoes
            .filter((f) => !filtro || aba !== 'audio' || f === filtro)
            .map((f) => (
              <PadraoAtual key={f} funcao={f} />
            ))}
        </div>
        <Memoria ramTotal={estado.ram_total} ramLivre={estado.ram_livre} placas={estado.placas} disco={data.disco_livre} />
        {fala && !fala.disponivel && <p className="text-sm text-destructive">Este processador não tem AVX2, que a transcrição de fala exige.</p>}
        {aba === 'audio' && (
          <div role="group" aria-label="Mostrar" className="flex flex-wrap gap-2">
            {(['', 'voz', 'musica', 'efeito'] as const).map((f) => (
              <Button key={f} size="sm" variant={filtro === f ? 'default' : 'outline'} aria-pressed={filtro === f} onClick={() => setFiltro(f)}>
                {f ? NOME_FUNCAO[f] : 'Tudo'}
              </Button>
            ))}
          </div>
        )}
        {aba === '3d' && <AntigaDo3d />}
      </div>

      {recomendados.length > 0 && (
        <details className="rounded-md border border-border">
          <summary className="cursor-pointer px-4 py-3 text-base font-semibold focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">Modelos recomendados ({recomendados.length})</summary>
          <div className="space-y-3 border-t border-border p-4">
            {aba === 'texto' && (
              <p className="text-xs text-muted-foreground">
                As medidas são da máquina de referência (RTX 3080 Ti e um Xeon de 2016). Depois do download, o teste mostra os números da sua. Q6 e cache fora do f32 ainda não foram medidos.
              </p>
            )}
            {paraBaixar(recomendados)}
          </div>
        </details>
      )}

      {baixando.length > 0 && (
        <section className="space-y-3">
          <h2 className="text-lg font-semibold">Baixando agora</h2>
          {paraBaixar(baixando)}
        </section>
      )}

      {adicionados.length > 0 && (
        <section className="space-y-3">
          <h2 className="text-lg font-semibold">Adicionados, ainda não baixados</h2>
          {paraBaixar(adicionados)}
        </section>
      )}

      <section className="space-y-3">
        <h2 className="text-lg font-semibold">Modelos baixados</h2>
        {!aqui.length && (
          <p className="text-sm text-muted-foreground">
            {recomendados.length ? 'Nenhum ainda. Abra “Modelos recomendados” ou use “Adicionar modelo”.' : daAba.length ? 'Nenhum pronto ainda.' : 'Nenhum modelo para esta função neste motor ainda.'}
          </p>
        )}
        <div className="grid grid-cols-1 items-start gap-4 xl:grid-cols-2">
          {aqui.map((b) => {
            // um modelo pode ter várias instâncias (uma por placa): vale a do dispositivo escolhido
            const instancias = b.funcao === 'texto' && b.estado === 'pronto' ? estado.modelos.filter((m) => !m.online && m.nome === b.id) : []
            const m = instancias.find((x) => x.dispositivo === x.config.dispositivo) ?? instancias[0]
            return m ? (
              <CartaoTexto key={chaveDe(b)} m={m} b={b} meu={doCadastro(b)} config={config} placas={estado.placas} testando={estado.testes[m.nome]} />
            ) : (
              <CartaoBaixado key={chaveDe(b)} b={b} meu={doCadastro(b)} padroes={padroes ?? []} placas={estado.placas} aoTrocarFormato={aoTrocarFormato} />
            )
          })}
        </div>
      </section>
    </div>
  )
}

export default function ModelosPage() {
  const { data: estado } = useEstado()
  const [onde, setOnde] = useAba('aba_modelos', ONDE)
  const [aba, setAba] = useAba('aba_modelos_funcao', ABAS, 'funcao')
  const [adicionar, setAdicionar] = useState<{ inicial?: PedidoCadastro } | null>(null)
  const [novo, setNovo] = useState('')
  if (!estado || !onde || !aba) return <p className="text-sm text-muted-foreground">carregando…</p>
  const online = estado.modelos.filter((m, i, a) => m.online && a.findIndex((x) => x.nome === m.nome) === i)
  const salvou = (a: Aba, m: Adicionado) => {
    setAdicionar(null)
    setNovo(m.origem === 'huggingface' ? chaveDe(m) : '')
    // um de visão ou audição já aparece na aba aberta
    if (!m.habilidades.some((h) => TEXTO_ABA[aba].habilidades.includes(h))) setAba(a)
  }
  return (
    <div className="space-y-4">
      <h1 className="text-xl font-semibold">Modelos</h1>
      <Tabs value={onde} onValueChange={setOnde}>
        <div className="flex flex-wrap items-center justify-between gap-3">
          <TabsList aria-label="Onde os modelos rodam">
            <TabsTrigger value="locais">
              <HardDrive className="h-4 w-4" /> Locais
            </TabsTrigger>
            <TabsTrigger value="online">
              <Globe className="h-4 w-4" /> Online
            </TabsTrigger>
          </TabsList>
          {onde === 'locais' && (
            <Button onClick={() => setAdicionar({})}>
              <Plus className="h-4 w-4" /> Adicionar modelo
            </Button>
          )}
        </div>
        {ONDE.map((o) => (
          <TabsContent key={o} value={o}>
            <Tabs value={aba} onValueChange={setAba}>
              <TabsList className="h-auto flex-wrap justify-start" aria-label="Para que servem">
                {ABAS.map((a) => (
                  <TabsTrigger key={a} value={a}>
                    {TEXTO_ABA[a].nome}
                  </TabsTrigger>
                ))}
              </TabsList>
              {/* a chave fecha os recomendados ao trocar de aba */}
              <TabsContent key={aba} value={aba} className="space-y-4 pt-2">
                {o === 'locais' ? <Locais aba={aba} novo={novo} aoTrocarFormato={(inicial) => setAdicionar({ inicial })} /> : <AbaOnline modelos={online} aba={aba} />}
              </TabsContent>
            </Tabs>
          </TabsContent>
        ))}
      </Tabs>
      {adicionar && <DialogoAdicionar aba={aba} inicial={adicionar.inicial} aoFechar={() => setAdicionar(null)} aoSalvar={salvou} />}
    </div>
  )
}
