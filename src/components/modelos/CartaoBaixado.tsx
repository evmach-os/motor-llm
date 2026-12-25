// Um modelo pronto das funções que não são de texto: os ajustes dele, o formato, editar e remover.
import { useState, type ReactNode } from 'react'
import { useQuery } from '@tanstack/react-query'
import { FlaskConical, Pencil, Square, Trash2 } from 'lucide-react'
import { Badge, Button, Card, CardContent, CardHeader, Field, SelectField } from '@evmach/ui'
import { api } from '@/api/cliente'
import { useConfig, useTestes, useVoz } from '@/api/consultas'
import type { Adicionado, AjusteModelo, Baixavel, Carregado, Funcao, PadraoFuncao, PedidoCadastro, Placa, VozLocal } from '@/api/tipos'
import { RotuloComAjuda } from '@/components/ajuda'
import { SeloNivel } from '@/components/Nivel'
import { bytes } from '@/lib/formato'
import { NOME_HABILIDADE, USO_COMERCIAL, nomeDoFormato } from './abas'
import { AjustesDeCarga, ResultadoDoTeste } from './Ajustes'
import { useAcaoDeModelo } from './atualizar'
import { DialogoEditar } from './Editar'
import { Licenca } from './ParaBaixar'
import { BotaoMemoria, DialogoRemover, Erro, Topo } from './partes'

type Fazer = (f: () => Promise<unknown>) => Promise<boolean>

const QUALIDADE = { rapido: 'Rápido', qualidade: 'Qualidade' }

function AjustesDaVoz({ id, fazer }: { id: string; fazer: Fazer }) {
  const { data } = useVoz()
  const l = data?.locais.find((x) => x.nome === id)
  if (!l) return null
  return (
    <div className="space-y-2">
      {/* a qualidade é uma só para o motor de voz */}
      <Field
        className="max-w-sm"
        label={
          <RotuloComAjuda
            titulo="Qualidade da voz"
            paraQueServe="Quantos passos o modelo dá em cada som: Rápido são 10; Qualidade são 25, com som bem melhor e cerca do dobro do tempo."
            comoConfigurar="Deixe no Automático: ao abrir, ele mede uma fala curta e usa Qualidade se a placa gerar com folga (até 0,6 s por segundo de áudio)."
            exemplo="Numa placa que leva 0,4 s por segundo de áudio, o Automático fica em Qualidade."
            atencao="Vale para todos os modelos de voz deste computador. Mudar fecha o programa de voz: a escolha vale a partir da próxima fala."
          >
            qualidade
          </RotuloComAjuda>
        }
      >
        <SelectField
          className="w-full"
          value={l.qualidade}
          onChange={(q) => void fazer(() => api.qualidadeDaVoz(q as VozLocal['qualidade']))}
          options={[
            { value: 'automatico', label: 'Automático', hint: 'mede a placa ao abrir' },
            { value: 'rapido', label: 'Rápido' },
            { value: 'qualidade', label: 'Qualidade' },
          ]}
          aria-label="Qualidade da voz"
        />
      </Field>
      {l.abrindo && <p className="text-sm text-muted-foreground">abrindo e medindo a placa…</p>}
      {l.em_uso && (
        <p className="text-sm">
          Na memória, em {QUALIDADE[l.em_uso]}
          {l.s_por_s !== null && `: ${l.s_por_s.toFixed(2).replace('.', ',')} s para cada segundo de áudio`}.
        </p>
      )}
      {l.devagar && <p className="text-sm text-warning">Esta placa não acompanha a fala: o começo demora mais, porque o motor junta áudio antes para o som não picotar.</p>}
      <Erro>{l.erro}</Erro>
    </div>
  )
}

const FABRICA: AjusteModelo = { pre_carregar: false, fica: 'auto' }

/** `fixo`: pré-carregado, não sai por ficar parado. */
type Nome = { titulo: ReactNode; caminho?: string; fixo: boolean }

const FICA_ATE = 'fica até você tirar, ou outro modelo precisar da memória'

/** A transcrição e a voz ficam na memória entre um uso e outro: dá para deixá-las prontas antes. */
function NaMemoria({ b, fazer, ocupado, titulo, caminho, fixo }: { b: Baixavel; fazer: Fazer; ocupado: boolean } & Nome) {
  const [pedindo, setPedindo] = useState(false)
  const { data: voz } = useVoz(b.funcao === 'voz')
  const { data: fala } = useQuery({ queryKey: ['fala'], queryFn: api.fala, enabled: b.funcao === 'transcricao', refetchInterval: 5000 })
  const l = voz?.locais.find((x) => x.nome === b.id)
  const m = fala?.modelos.find((x) => x.nome === b.id)
  const daVoz = b.funcao === 'voz'
  if (daVoz ? !l : !m || !fala?.disponivel) return <Topo titulo={titulo} caminho={caminho} />
  const naMemoria = daVoz ? !!l?.aberto : !!m?.carregado
  const carregar = async () => {
    setPedindo(true)
    await fazer(() => (daVoz ? api.vozLocal(b.id, 'carregar') : api.carregarFala(b.id)))
    setPedindo(false)
  }
  return (
    <Topo
      titulo={titulo}
      caminho={caminho}
      botao={
        <BotaoMemoria
          naMemoria={naMemoria}
          carregando={pedindo || !!l?.abrindo}
          ocupado={ocupado}
          aoCarregar={() => void carregar()}
          aoTirar={() => void fazer(() => (daVoz ? api.vozLocal(b.id, 'fechar') : api.descarregarFala(b.id)))}
        />
      }
      selo={<Badge variant={naMemoria ? 'default' : 'outline'}>{naMemoria ? 'na memória' : 'no disco'}</Badge>}
      nota={naMemoria && (fixo ? FICA_ATE : `sai sozinho depois de ${daVoz ? 10 : 5} minutos sem uso`)}
    />
  )
}

/** Imagem e vídeo: um modelo por vez fica na memória, e os pedidos seguintes não precisam lê-lo de novo. */
function MidiaNaMemoria({ b, c, fazer, ocupado, titulo, caminho, fixo }: { b: Baixavel; c: Carregado; fazer: Fazer; ocupado: boolean } & Nome) {
  const [pedindo, setPedindo] = useState(false)
  const este = c.atual.funcao === b.funcao && c.atual.id === b.id
  const outro = !este && c.atual.funcao !== ''
  const naMemoria = este && !c.atual.abrindo
  const carregando = pedindo || (este && c.atual.abrindo)
  const carregar = async () => {
    setPedindo(true)
    await fazer(() => api.carregarMidia(b.funcao, b.id))
    setPedindo(false)
  }
  return (
    <Topo
      titulo={titulo}
      caminho={caminho}
      botao={<BotaoMemoria naMemoria={naMemoria} carregando={carregando} ocupado={ocupado || (outro && c.atual.abrindo)} aoCarregar={() => void carregar()} aoTirar={() => void fazer(api.descarregarMidia)} />}
      selo={<Badge variant={naMemoria ? 'default' : 'outline'}>{naMemoria ? (c.atual.na_placa ? 'na memória da placa' : 'na memória RAM') : 'no disco'}</Badge>}
      nota={
        carregando
          ? este && c.atual.etapa
          : naMemoria
            ? fixo
              ? FICA_ATE
              : `sai sozinho depois de ${c.minutos} minutos sem uso, ou quando outro modelo precisa da memória`
            : outro && 'carregar este tira o de imagem ou vídeo que está na memória'
      }
    />
  )
}

/** Os programas destes leem o modelo a cada pedido e devolvem a memória no fim. */
const POR_PEDIDO: Funcao[] = ['imagem', 'musica', 'efeito', '3d', 'video', 'movimento']

function Ajustes3d({ id, fazer }: { id: string; fazer: Fazer }) {
  const { data } = useQuery({ queryKey: ['3d'], queryFn: api.tresd })
  if (!data?.local.modelos.find((m) => m.id === id)?.cpu) return null
  return (
    <Field label="onde roda" className="max-w-sm">
      <SelectField
        className="w-full"
        value={data.local.dispositivo}
        onChange={(v) => void fazer(() => api.dispositivo3d(v))}
        options={[
          { value: 'cuda', label: 'placa de vídeo (NVIDIA)', hint: 'segundos por modelo' },
          { value: 'cpu', label: 'CPU', hint: 'demora mais' },
        ]}
        aria-label="Onde roda"
      />
    </Field>
  )
}

/** Trocar de formato é outro download: abre o formulário já com a versão escolhida. */
function Formato({ b, meu, aoTrocar }: { b: Baixavel; meu?: Adicionado; aoTrocar: (p: PedidoCadastro) => void }) {
  const outros = meu?.origem === 'huggingface' ? meu.variantes : []
  if (!b.formato && !outros.length) return null
  if (!outros.length) return <p className="text-sm">Formato do modelo: {nomeDoFormato(b.formato)}</p>
  return (
    <Field label="formato do modelo" className="max-w-sm">
      <SelectField
        className="w-full"
        value=""
        placeholder={`${nomeDoFormato(b.formato) || 'este'} (em uso)`}
        onChange={(arquivo) => meu && aoTrocar({ origem: 'huggingface', endereco: meu.repositorio, arquivo })}
        options={outros.map((v) => ({ value: v.nome, label: nomeDoFormato(v.formato) || v.nome, hint: `${bytes(v.bytes)} para baixar` }))}
        aria-label="Baixar em outro formato"
      />
    </Field>
  )
}

export function CartaoBaixado({ b, meu, padroes, placas, aoTrocarFormato }: { b: Baixavel; meu?: Adicionado; padroes: PadraoFuncao[]; placas: Placa[]; aoTrocarFormato: (p: PedidoCadastro) => void }) {
  const { fazer, erro, ocupado } = useAcaoDeModelo()
  const [remover, setRemover] = useState(false)
  const [editar, setEditar] = useState(false)
  const apontado = b.origem === 'local'
  const quebrado = b.estado !== 'pronto'
  const midia = b.funcao === 'imagem' || b.funcao === 'video' ? b.funcao : null
  const { data: carregado } = useQuery({ queryKey: ['carregado'], queryFn: api.carregado, enabled: !!midia && !quebrado, refetchInterval: 2000 })
  const fica = !!midia && !!carregado?.podem[midia].includes(b.id)
  const { data: config } = useConfig()
  const { data: testes } = useTestes()
  const chave = `${b.funcao}:${b.id}`
  const ajuste = config?.outros[chave] ?? FABRICA
  const etapa = testes?.andando[chave]
  const uso = USO_COMERCIAL[b.uso_comercial]
  const padrao = padroes.some((p) => p.funcao === b.funcao && p.em_uso === b.id)
  const nome: Nome = {
    titulo: (
      <>
        {b.nome}
        {padrao && <Badge variant="info">padrão</Badge>}
        {quebrado && <Badge variant="destructive">não encontrado</Badge>}
      </>
    ),
    caminho: meu?.caminho,
    fixo: ajuste.pre_carregar,
  }
  return (
    <Card>
      <CardHeader className="pb-2">
        {!quebrado && ['voz', 'transcricao'].includes(b.funcao) ? (
          <NaMemoria b={b} fazer={fazer} ocupado={ocupado} {...nome} />
        ) : !quebrado && fica && carregado ? (
          <MidiaNaMemoria b={b} c={carregado} fazer={fazer} ocupado={ocupado} {...nome} />
        ) : (
          <Topo titulo={nome.titulo} caminho={nome.caminho} selo={!quebrado && <Badge variant="outline">no disco</Badge>} />
        )}
      </CardHeader>
      <CardContent className="space-y-3">
        {quebrado && <Erro>{b.erro}</Erro>}
        {!quebrado && POR_PEDIDO.includes(b.funcao) && (!midia || (carregado && !fica)) && <p className="text-xs text-muted-foreground">O programa deste modelo não o mantém carregado: ele é lido a cada pedido, e a memória volta no fim.</p>}
        {b.descricao && <p className="text-sm text-muted-foreground">{b.descricao}</p>}
        <SeloNivel uso={b.uso} />
        <div className="flex flex-wrap items-center gap-1.5">
          {b.habilidades.map((h) => (
            <Badge key={h} variant="outline">
              {NOME_HABILIDADE[h]}
            </Badge>
          ))}
          <Badge variant="outline" className={uso.classe}>
            {uso.texto}
          </Badge>
          {b.bytes > 0 && <span className="text-xs text-muted-foreground">{bytes(b.bytes)} no disco</span>}
        </div>
        <Formato b={b} meu={meu} aoTrocar={aoTrocarFormato} />
        {b.funcao === 'voz' && <AjustesDaVoz id={b.id} fazer={fazer} />}
        {b.funcao === '3d' && <Ajustes3d id={b.id} fazer={fazer} />}
        {!quebrado && config && (fica || b.funcao === 'voz' || b.funcao === 'transcricao') && (
          <AjustesDeCarga b={b} ajuste={ajuste} escolhe={!!midia && !!carregado?.escolhem[midia].includes(b.id)} ocupado={ocupado} aoMudar={(a) => void fazer(() => api.ajustarModelo(b.funcao, b.id, a))} />
        )}
        <div className="flex flex-wrap gap-2">
          {etapa !== undefined ? (
            <Button variant="outline" onClick={() => void fazer(() => api.pararTeste(b.funcao, b.id))} disabled={ocupado}>
              <Square className="h-4 w-4" /> Parar o teste
            </Button>
          ) : (
            !quebrado && (
              <Button variant="outline" onClick={() => void fazer(() => api.testarOutro(b.funcao, b.id))} disabled={ocupado}>
                <FlaskConical className="h-4 w-4" /> Testar
              </Button>
            )
          )}
          {meu && (
            <Button variant="outline" disabled={ocupado} onClick={() => setEditar(true)}>
              <Pencil className="h-4 w-4" /> Editar
            </Button>
          )}
          <Button variant="outline" disabled={ocupado || etapa !== undefined} onClick={() => setRemover(true)}>
            <Trash2 className="h-4 w-4" /> {apontado ? 'Tirar da lista' : 'Remover'}
          </Button>
        </div>
        <Licenca b={b} />
        <ResultadoDoTeste b={b} etapa={etapa} teste={testes?.feitos[chave]} placas={placas} />
        <Erro>{erro}</Erro>
      </CardContent>
      <DialogoRemover
        nome={b.nome}
        apontado={apontado}
        detalhe="Apaga do disco os arquivos que só este modelo usa. O que você já gerou fica. Dois modelos que dividem o mesmo arquivo saem juntos."
        aberto={remover}
        aoFechar={() => setRemover(false)}
        aoRemover={() => {
          setRemover(false)
          void fazer(() => api.removerBaixavel(b.funcao, b.id))
        }}
      />
      {meu && editar && <DialogoEditar a={meu} aoFechar={() => setEditar(false)} />}
    </Card>
  )
}
