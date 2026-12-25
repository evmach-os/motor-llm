// Importar gravações: arquivos, pasta, zip, a pasta das vozes ou o microfone. Confere emoção, pessoa e texto antes de salvar.
import { useEffect, useRef, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { ExternalLink, FileAudio, FolderOpen, Loader2, Mic, Square } from 'lucide-react'
import { Badge, Button, CheckboxField, Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, Field, FieldGrid, Input, SelectField, Textarea } from '@evmach/ui'
import { abrirNoNavegador, api, mensagemDeErro, urlImportacao } from '@/api/cliente'
import type { EstadoVoz, ImportacaoVoz, PerfilVoz, VozSalva } from '@/api/tipos'
import { CamposPerfil } from '@/components/voz/Perfil'
import { OuvirAntes } from '@/components/voz/OuvirAntes'
import { gravar, paraWav, type Gravador } from '@/lib/audio'
import { GUIA, LICENCAS, ORIGENS, PACOTES, ROTEIROS } from '@/lib/roteiros'

const NAO_USAR = '(não usar)'
const MOSTRAR = 60
const VAZIA: ImportacaoVoz = { gravacoes: [], recusados: [], mais_recusados: 0, montagens: [], pasta: '' }

interface Escolhido {
  nome: string
  arquivo: File
}

/** Os arquivos soltos na tela, entrando nas pastas. */
async function doArrasto(itens: DataTransferItemList): Promise<Escolhido[]> {
  const achados: Escolhido[] = []
  const abrir = async (e: FileSystemEntry): Promise<void> => {
    if (e.isFile) {
      const arquivo = await new Promise<File>((ok, falhou) => (e as FileSystemFileEntry).file(ok, falhou))
      achados.push({ nome: e.fullPath.replace(/^\//, ''), arquivo })
    } else if (e.isDirectory) {
      const leitor = (e as FileSystemDirectoryEntry).createReader()
      // o leitor entrega em levas de até 100
      for (;;) {
        const leva = await new Promise<FileSystemEntry[]>((ok, falhou) => leitor.readEntries(ok, falhou))
        if (leva.length === 0) break
        for (const x of leva) await abrir(x)
      }
    }
  }
  // as entradas precisam ser lidas já: a lista some no primeiro await
  const entradas = [...itens].map((i) => i.webkitGetAsEntry()).filter((e) => e !== null)
  for (const e of entradas) await abrir(e)
  return achados
}

function Microfone({ emocoes, ocupado, aoGravar, aoErrar }: { emocoes: string[]; ocupado: boolean; aoGravar: (wav: Blob, emocao: string, texto: string) => Promise<void>; aoErrar: (e: string) => void }) {
  const [emocao, setEmocao] = useState('neutra')
  const [textos, setTextos] = useState(ROTEIROS)
  const [segundos, setSegundos] = useState<number | null>(null)
  const gravador = useRef<Gravador | null>(null)
  const gravando = segundos !== null
  useEffect(() => () => gravador.current?.descartar(), [])
  useEffect(() => {
    if (!gravando) return
    const inicio = Date.now()
    const t = setInterval(() => setSegundos(Math.floor((Date.now() - inicio) / 1000)), 250)
    return () => clearInterval(t)
  }, [gravando])
  const alternar = async () => {
    aoErrar('')
    try {
      if (gravador.current) {
        const g = gravador.current
        gravador.current = null
        setSegundos(null)
        await aoGravar(await g.parar(), emocao, textos[emocao] ?? '')
      } else {
        gravador.current = await gravar()
        setSegundos(0)
      }
    } catch (e) {
      aoErrar(e instanceof DOMException ? 'Não deu para usar o microfone: confira se há um ligado e se o Windows permite o uso.' : mensagemDeErro(e))
    }
  }
  return (
    <div className="space-y-2 rounded-md border border-border p-3">
      <p className="text-sm font-medium">Gravar aqui</p>
      <div className="flex flex-wrap items-end gap-3">
        <Field label="emoção" className="w-40">
          <SelectField className="w-full" value={emocao} onChange={setEmocao} disabled={gravando} options={emocoes.map((e) => ({ value: e, label: e }))} aria-label="Emoção da gravação" />
        </Field>
        <Button variant={gravando ? 'destructive' : 'outline'} disabled={ocupado && !gravando} onClick={() => void alternar()}>
          {gravando ? <Square className="h-4 w-4" /> : <Mic className="h-4 w-4" />} {gravando ? 'Parar' : 'Gravar'}
        </Button>
        {gravando && (
          <Badge variant="destructive" role="status">
            microfone ligado · {segundos} s
          </Badge>
        )}
      </div>
      <Field label="leia em voz alta (mude se quiser: precisa ser igual ao que você falar)">
        <Textarea value={textos[emocao] ?? ''} rows={2} maxLength={1000} disabled={gravando} onChange={(e) => setTextos({ ...textos, [emocao]: e.target.value })} aria-label="Roteiro" />
      </Field>
      <p className="text-xs text-muted-foreground">O microfone só liga no botão. O áudio fica neste computador.</p>
    </div>
  )
}

export function ImportarGravacoes({ estado, voz, pasta, aoFechar }: { estado: EstadoVoz; voz: string; pasta: string; aoFechar: () => void }) {
  const qc = useQueryClient()
  const [imp, setImp] = useState(VAZIA)
  const [pessoa, setPessoa] = useState<string | null>(null)
  const [emocoes, setEmocoes] = useState<Record<number, string>>({})
  const [textos, setTextos] = useState<Record<string, string>>({})
  const [fora, setFora] = useState<string[]>([])
  const [destino, setDestino] = useState(voz)
  const [nome, setNome] = useState(voz ? '' : pasta)
  const [perfil, setPerfil] = useState<PerfilVoz>({ genero: null, faixa: null })
  const [origem, setOrigem] = useState('')
  const [licenca, setLicenca] = useState('')
  const [autorizada, setAutorizada] = useState(false)
  /** '' = não disse */
  const [deQuem, setDeQuem] = useState<'' | 'pessoa' | 'sintetica'>('')
  const [ocupado, setOcupado] = useState('')
  const [erro, setErro] = useState('')
  const [sobre, setSobre] = useState(false)
  const [versao, setVersao] = useState(0)
  /** já salva: falta ouvir cada emoção */
  const [salva, setSalva] = useState<VozSalva | null>(null)
  const escolherArquivos = useRef<HTMLInputElement>(null)
  const escolherPasta = useRef<HTMLInputElement>(null)

  const rodar = async (o: string, f: () => Promise<void>) => {
    setErro('')
    setOcupado(o)
    try {
      await f()
    } catch (e) {
      setErro(mensagemDeErro(e))
    } finally {
      setOcupado('')
    }
  }
  // começa do zero, ou pelo que foi colado na pasta
  useEffect(() => {
    let vivo = true
    const abrir = pasta ? api.importarPasta(pasta) : api.limparImportacao().then(() => VAZIA)
    abrir.then(
      (i) => vivo && setImp(i),
      (e: unknown) => vivo && setErro(mensagemDeErro(e)),
    )
    return () => {
      vivo = false
    }
  }, [pasta])

  const enviar = (lista: Escolhido[]) =>
    rodar('Lendo os áudios…', async () => {
      const locais: ImportacaoVoz['recusados'] = []
      for (const { nome: n, arquivo } of lista) {
        let corpo: Blob = arquivo
        let nomeWav = n
        if (/\.(flac|mp3|ogg|opus|m4a|aac)$/i.test(n)) {
          try {
            corpo = await paraWav(arquivo)
            nomeWav = `${n}.wav`
          } catch {
            locais.push({ nome: n, motivo: 'não deu para ler este formato: converta para WAV' })
            continue
          }
        } else if (!/\.(wav|zip)$/i.test(n)) {
          // numa pasta há de tudo: só avisa quando a pessoa escolheu o arquivo
          if (lista.length === 1) locais.push({ nome: n, motivo: 'use WAV, zip, FLAC, MP3, OGG ou M4A' })
          continue
        }
        setImp(await api.enviarGravacao(nomeWav, corpo))
      }
      // depois do último envio: a resposta do motor troca a lista
      if (locais.length > 0) setImp((i) => ({ ...i, recusados: [...i.recusados, ...locais] }))
    })

  const pessoas = [...new Set(imp.gravacoes.map((g) => g.pessoa))].sort()
  const daVez = pessoas.length === 1 ? pessoas[0] : pessoa
  const doPacote = imp.gravacoes.filter((g) => g.pessoa === daVez)
  // as sem emoção primeiro: são as que pedem uma escolha
  const lista = [...doPacote].sort((a, b) => Number(a.emocao !== null) - Number(b.emocao !== null))
  const semEmocao = doPacote.filter((g) => !g.emocao && !emocoes[g.id]).length

  const montar = () =>
    rodar('Montando e transcrevendo…', async () => {
      const i = await api.montarGravacoes({ pessoa: daVez ?? '', emocoes: Object.fromEntries(Object.entries(emocoes).map(([k, v]) => [k, v === NAO_USAR ? '' : v])) })
      setImp(i)
      setTextos(Object.fromEntries(i.montagens.map((m) => [m.emocao, m.texto])))
      setFora([])
      setVersao((v) => v + 1)
    })
  const usadas = imp.montagens.filter((m) => !fora.includes(m.emocao))
  const falta = [
    usadas.length === 0 && 'escolha uma gravação',
    usadas.some((m) => !textos[m.emocao]?.trim()) && 'escreva o que é dito em cada uma',
    !destino && !nome.trim() && 'dê um nome à voz',
    !origem.trim() && 'diga a origem',
    !licenca.trim() && 'diga a licença',
    !autorizada && 'confirme a autorização',
  ].filter((x) => x !== false)
  const salvar = () =>
    rodar('Salvando…', async () => {
      const v = await api.salvarGravacoes({ voz: destino, nome, ...perfil, textos: Object.fromEntries(usadas.map((m) => [m.emocao, textos[m.emocao]])), origem, licenca, autorizada, sintetica: deQuem ? deQuem === 'sintetica' : null })
      await qc.invalidateQueries({ queryKey: ['voz'] })
      setSalva(v)
    })
  const fechar = () => {
    void api.limparImportacao().catch(() => undefined)
    aoFechar()
  }

  if (salva)
    return (
      <Dialog open onOpenChange={(a) => !a && fechar()}>
        <DialogContent className="max-h-[90vh] max-w-4xl overflow-y-auto">
          <DialogHeader>
            <DialogTitle>Ouça cada emoção</DialogTitle>
            <DialogDescription>A tomada que você escolher aqui vale para todas as falas daquela emoção.</DialogDescription>
          </DialogHeader>
          <OuvirAntes voz={salva} estado={estado} aoFechar={fechar} />
        </DialogContent>
      </Dialog>
    )

  return (
    <Dialog open onOpenChange={(a) => !a && fechar()}>
      <DialogContent className="max-h-[90vh] max-w-4xl overflow-y-auto">
        <DialogHeader>
          <DialogTitle>Importar gravações</DialogTitle>
          <DialogDescription>O modelo local imita estas gravações, e a emoção da fala vem delas. Os seus arquivos não são alterados, e nada sai deste computador.</DialogDescription>
        </DialogHeader>

        <details className="rounded-md border border-border p-3 text-sm" open={imp.gravacoes.length === 0}>
          <summary className="cursor-pointer font-medium">Como gravar, e onde baixar gravações prontas</summary>
          <ul className="mt-2 list-disc space-y-1 pl-5 text-muted-foreground">
            {GUIA.map((g) => (
              <li key={g}>{g}</li>
            ))}
          </ul>
          {PACOTES.map((p) => (
            <div key={p.url} className="mt-3 space-y-1">
              <Button variant="outline" size="sm" onClick={() => abrirNoNavegador(p.url)}>
                <ExternalLink className="h-4 w-4" /> {p.nome} · {p.licenca}
              </Button>
              <p className="text-muted-foreground">
                {p.resumo} Baixe o zip pelo navegador e solte aqui. A licença cobre a gravação, não o direito da pessoa sobre a própria voz: use só para teste e uso pessoal.
              </p>
            </div>
          ))}
        </details>

        <div
          onDragOver={(e) => {
            e.preventDefault()
            setSobre(true)
          }}
          onDragLeave={() => setSobre(false)}
          onDrop={(e) => {
            e.preventDefault()
            setSobre(false)
            if (!ocupado) void doArrasto(e.dataTransfer.items).then(enviar)
          }}
          className={`space-y-2 rounded-md border-2 border-dashed p-4 text-center ${sobre ? 'border-primary' : 'border-border'}`}
        >
          <p className="text-sm">Solte aqui os áudios, uma pasta ou um .zip</p>
          <div className="flex flex-wrap justify-center gap-2">
            <Button variant="outline" size="sm" disabled={!!ocupado} onClick={() => escolherArquivos.current?.click()}>
              <FileAudio className="h-4 w-4" /> Escolher arquivos
            </Button>
            <Button variant="outline" size="sm" disabled={!!ocupado} onClick={() => escolherPasta.current?.click()}>
              <FolderOpen className="h-4 w-4" /> Escolher pasta
            </Button>
          </div>
          <p className="text-xs text-muted-foreground">WAV é o melhor. FLAC, MP3, OGG e M4A funcionam soltos aqui; dentro de um zip, só WAV. A emoção sai do nome: raiva.wav, medo/01.wav.</p>
          <input
            ref={escolherArquivos}
            type="file"
            multiple
            hidden
            accept=".wav,.zip,.flac,.mp3,.ogg,.opus,.m4a,.aac"
            aria-label="Arquivos de áudio"
            onChange={(e) => {
              const l = [...(e.target.files ?? [])].map((arquivo) => ({ nome: arquivo.name, arquivo }))
              e.target.value = ''
              void enviar(l)
            }}
          />
          <input
            ref={(el) => {
              escolherPasta.current = el
              el?.setAttribute('webkitdirectory', '')
            }}
            type="file"
            hidden
            aria-label="Pasta de áudios"
            onChange={(e) => {
              const l = [...(e.target.files ?? [])].map((arquivo) => ({ nome: arquivo.webkitRelativePath || arquivo.name, arquivo }))
              e.target.value = ''
              void enviar(l)
            }}
          />
        </div>
        <Microfone
          emocoes={estado.emocoes}
          ocupado={!!ocupado}
          aoErrar={setErro}
          aoGravar={(wav, emocao, texto) => rodar('Lendo a gravação…', async () => setImp(await api.enviarGravacao(`${emocao} gravada.wav`, wav, texto)))}
        />

        {imp.recusados.length > 0 && (
          <details className="rounded-md border border-warning/30 bg-warning-muted p-3 text-sm text-warning">
            <summary className="cursor-pointer">{imp.recusados.length + imp.mais_recusados} arquivos não entraram</summary>
            <ul className="mt-2 space-y-1">
              {imp.recusados.map((r, i) => (
                <li key={i} className="break-all">
                  {r.nome}: {r.motivo}
                </li>
              ))}
            </ul>
          </details>
        )}

        {pessoas.length > 1 && (
          <Field label={`Há gravações de ${pessoas.length} origens. De quem é a voz? (as outras ficam de fora)`}>
            <SelectField
              className="w-full"
              value={daVez === null ? '' : `p:${daVez}`}
              onChange={(v) => setPessoa(v ? v.slice(2) : null)}
              emptyOption="escolha uma pessoa"
              options={pessoas.map((p) => ({ value: `p:${p}`, label: p || 'sem identificação', hint: `${imp.gravacoes.filter((g) => g.pessoa === p).length} gravações` }))}
              aria-label="De quem é a voz"
            />
          </Field>
        )}

        {lista.length > 0 && (
          <div className="space-y-2">
            <p className="text-sm font-medium">
              Gravações ({lista.length}){semEmocao > 0 && <span className="font-normal text-warning"> · {semEmocao} sem emoção: escolha, ou elas ficam de fora</span>}
            </p>
            <div className="max-h-72 space-y-2 overflow-y-auto pr-1">
              {lista.slice(0, MOSTRAR).map((g) => (
                <div key={g.id} className="flex flex-wrap items-center gap-2 text-sm">
                  <SelectField
                    className="w-36"
                    value={emocoes[g.id] ?? g.emocao ?? ''}
                    onChange={(v) => setEmocoes({ ...emocoes, [g.id]: v })}
                    emptyOption="sem emoção"
                    options={[...estado.emocoes, NAO_USAR].map((e) => ({ value: e, label: e }))}
                    aria-label={`Emoção de ${g.nome}`}
                  />
                  <audio controls preload="none" src={urlImportacao(`gravacoes/${g.id}`)} className="h-8" />
                  <span className="min-w-0 flex-1 break-all">
                    {g.nome} <span className="text-muted-foreground">{g.segundos.toFixed(1).replace('.', ',')} s</span>
                    {g.avisos.length > 0 && <span className="block text-xs text-warning">{g.avisos.join('; ')}</span>}
                  </span>
                </div>
              ))}
            </div>
            {lista.length > MOSTRAR && <p className="text-xs text-muted-foreground">Mostrando {MOSTRAR}; as outras {lista.length - MOSTRAR} também contam.</p>}
            <Button variant="outline" disabled={!!ocupado} onClick={() => void montar()}>
              Montar uma referência por emoção
            </Button>
          </div>
        )}

        {imp.montagens.length > 0 && (
          <div className="space-y-3">
            <p className="text-sm font-medium">Confira</p>
            <p className="text-sm text-muted-foreground">Ouça cada uma e corrija o texto: se ele for diferente do que é dito, a voz piora. O programa não consegue garantir que só uma pessoa fala.</p>
            {imp.montagens.map((m) => (
              <div key={m.emocao} className="space-y-2 rounded-md border border-border p-3">
                <div className="flex flex-wrap items-center gap-3">
                  <CheckboxField label={m.emocao} checked={!fora.includes(m.emocao)} onChange={(v) => setFora(v ? fora.filter((x) => x !== m.emocao) : [...fora, m.emocao])} />
                  <audio controls preload="none" src={urlImportacao(`montagens/${m.emocao}?v=${versao}`)} className="h-8" />
                  <span className="text-sm text-muted-foreground">
                    {m.segundos.toFixed(1).replace('.', ',')} s, de {m.de.length} {m.de.length === 1 ? 'gravação' : 'gravações'}
                  </span>
                </div>
                {m.avisos.length > 0 && <p className="text-xs text-warning">{m.avisos.join('; ')}</p>}
                {m.ouvido && textos[m.emocao] !== m.ouvido && (
                  <div className="flex flex-wrap items-center gap-2 text-xs text-warning">
                    <span>O que se ouve: “{m.ouvido}”</span>
                    <Button size="sm" variant="outline" onClick={() => setTextos({ ...textos, [m.emocao]: m.ouvido })}>
                      Usar o que se ouve
                    </Button>
                  </div>
                )}
                <Textarea
                  value={textos[m.emocao] ?? ''}
                  rows={2}
                  maxLength={1000}
                  onChange={(e) => setTextos({ ...textos, [m.emocao]: e.target.value })}
                  placeholder={estado.transcreve ? 'não deu para entender: escreva o que é dito' : 'sem modelo de transcrição baixado: escreva o que é dito'}
                  aria-label={`O que é dito em ${m.emocao}`}
                />
              </div>
            ))}
            <FieldGrid columns={2}>
              <Field label="guardar em">
                <SelectField className="w-full" value={destino} onChange={setDestino} emptyOption="uma voz nova" options={estado.vozes.map((v) => ({ value: v.id, label: v.nome }))} aria-label="Voz de destino" />
              </Field>
              {!destino && (
                <Field label="nome da voz nova">
                  <Input value={nome} maxLength={60} onChange={(e) => setNome(e.target.value)} placeholder="ex.: Lucy" aria-label="Nome da voz nova" />
                </Field>
              )}
              {!destino && <CamposPerfil valor={perfil} aoMudar={setPerfil} />}
              <Field label="licença">
                <Input list="licencas-de-voz" value={licenca} maxLength={300} onChange={(e) => setLicenca(e.target.value)} placeholder="escolha ou digite" aria-label="Licença" />
              </Field>
              <Field label="origem e crédito">
                <Input list="origens-de-voz" value={origem} maxLength={300} onChange={(e) => setOrigem(e.target.value)} placeholder="quem gravou, ou o endereço" aria-label="Origem e crédito" />
              </Field>
              <Field label="de quem é a voz">
                <SelectField
                  className="w-full"
                  value={deQuem}
                  onChange={(v) => setDeQuem(v as typeof deQuem)}
                  emptyOption="(não dizer)"
                  options={[
                    { value: 'pessoa', label: 'de uma pessoa real' },
                    { value: 'sintetica', label: 'sintética ou inventada' },
                  ]}
                  aria-label="De quem é a voz"
                />
              </Field>
              <datalist id="licencas-de-voz">
                {LICENCAS.map((l) => (
                  <option key={l} value={l} />
                ))}
              </datalist>
              <datalist id="origens-de-voz">
                {ORIGENS.map((o) => (
                  <option key={o} value={o} />
                ))}
              </datalist>
            </FieldGrid>
            <CheckboxField label="É a minha voz, ou tenho a autorização da pessoa." checked={autorizada} onChange={setAutorizada} />
            <p className="text-xs text-warning">Não importe vozes de atores, dubladores, personagens de jogos ou pessoas conhecidas sem permissão.</p>
          </div>
        )}

        {ocupado && (
          <p className="flex items-center gap-2 text-sm" role="status">
            <Loader2 className="h-4 w-4 animate-spin" /> {ocupado}
          </p>
        )}
        {erro && <p className="text-sm text-destructive">{erro}</p>}
        <DialogFooter>
          {imp.montagens.length > 0 && falta.length > 0 && <p className="mr-auto self-center text-xs text-muted-foreground">Falta: {falta.join('; ')}.</p>}
          <Button variant="outline" onClick={fechar}>
            Cancelar
          </Button>
          <Button disabled={!!ocupado || imp.montagens.length === 0 || falta.length > 0} onClick={() => void salvar()}>
            Salvar na voz
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
