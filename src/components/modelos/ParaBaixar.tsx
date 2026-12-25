// Um modelo que ainda não está inteiro no disco: a licença, o tamanho, baixar, pausar, continuar e cancelar. O aceite é
// conferido no motor: sem a versão da licença que a pessoa leu aqui, ele não começa.
import { useState } from 'react'
import { Download, Pause, Play, Square, Trash2 } from 'lucide-react'
import { Badge, Button, CheckboxField, Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@evmach/ui'
import { abrirNoNavegador, api } from '@/api/cliente'
import type { Baixavel, Recomendado } from '@/api/tipos'
import { SeloNivel } from '@/components/Nivel'
import { MedidasNpc } from '@/components/Recomendados'
import { bytes } from '@/lib/formato'
import { NOME_FUNCAO, NOME_HABILIDADE, USO_COMERCIAL, andando } from './abas'
import { useAcaoDeModelo } from './atualizar'
import { Barra, DialogoRemover, Erro } from './partes'

export function Licenca({ b }: { b: Pick<Baixavel, 'licenca' | 'licenca_url' | 'restricao'> }) {
  return (
    <p className="text-xs text-muted-foreground">
      Licença:{' '}
      {b.licenca_url ? (
        <button type="button" className="underline" onClick={() => abrirNoNavegador(b.licenca_url)}>
          {b.licenca || 'ler'}
        </button>
      ) : (
        b.licenca || 'não informada'
      )}
      {b.restricao && (
        <>
          {' · '}
          <ComLinks texto={b.restricao} />
        </>
      )}
    </p>
  )
}

/** Um texto com os endereços clicáveis. */
function ComLinks({ texto }: { texto: string }) {
  return texto.split(/(https?:\/\/[^\s]*[^\s.,;:)])/).map((p, i) =>
    i % 2 ? (
      <button key={i} type="button" className="break-all text-left underline" onClick={() => abrirNoNavegador(p)}>
        {p}
      </button>
    ) : (
      p
    ),
  )
}

function DialogoBaixar({ b, livre, aoFechar, aoBaixar }: { b: Baixavel; livre: number; aoFechar: () => void; aoBaixar: () => void }) {
  const pede = !!b.versao_licenca && !b.licenca_ja_aceita
  const [aceito, setAceito] = useState(!pede)
  const falta = Math.max(0, b.bytes - b.bytes_baixados)
  return (
    <Dialog open onOpenChange={(o) => !o && aoFechar()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Baixar o {b.nome}?</DialogTitle>
          <DialogDescription>
            São {bytes(falta)}
            {livre > 0 && `, e há ${bytes(livre)} livres no disco`}. Os arquivos são conferidos antes de ser usados, e dá para pausar e continuar de onde parou. Nada seu é enviado.
          </DialogDescription>
        </DialogHeader>
        <div className="space-y-3 text-sm">
          {livre > 0 && falta > livre && <p className="text-warning">Não cabe no disco agora: libere {bytes(falta - livre)} antes.</p>}
          <p>
            Licença: {b.licenca || 'não informada'}{' '}
            {b.licenca_url && (
              <button type="button" className="underline" onClick={() => abrirNoNavegador(b.licenca_url)}>
                ler inteira
              </button>
            )}
          </p>
          {b.restricao && <p className="rounded-md border border-border bg-muted/40 p-3"><ComLinks texto={b.restricao} /></p>}
          {pede && <CheckboxField label={`Li e aceito a licença do ${b.nome}`} checked={aceito} onChange={setAceito} />}
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={aoFechar}>
            Agora não
          </Button>
          <Button disabled={!aceito} onClick={aoBaixar}>
            Baixar {bytes(falta)}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

const ESTADO: Partial<Record<Baixavel['estado'], string>> = { na_fila: 'na fila: começa quando o que está baixando terminar', baixando: 'baixando', conferindo: 'conferindo os arquivos' }

/** `perguntar`: acabou de ser adicionado, já abre a pergunta do download. */
export function CartaoParaBaixar({ b, livre, medidas, perguntar = false }: { b: Baixavel; livre: number; medidas?: Recomendado; perguntar?: boolean }) {
  const { fazer, erro, ocupado } = useAcaoDeModelo()
  const [pedir, setPedir] = useState(perguntar)
  const [tirar, setTirar] = useState(false)
  const uso = USO_COMERCIAL[b.uso_comercial]
  const parado = !andando(b) && b.estado !== 'ausente'
  const baixar = () => void fazer(() => api.baixarBaixavel(b.funcao, b.id, b.versao_licenca))
  return (
    <li className="space-y-2 rounded-md border border-border bg-card p-3">
      <div className="flex flex-wrap items-center gap-2">
        <h3 className="font-medium">{b.nome}</h3>
        {b.recomendado && <Badge>recomendado</Badge>}
        {b.habilidades.map((h) => (
          <Badge key={h} variant="outline">
            {NOME_HABILIDADE[h] ?? NOME_FUNCAO[b.funcao]}
          </Badge>
        ))}
        <Badge variant="outline" className={uso.classe}>
          {uso.texto}
        </Badge>
      </div>
      {b.descricao && <p className="text-sm text-muted-foreground">{b.descricao}</p>}
      <SeloNivel uso={b.uso} />
      {medidas && <MedidasNpc r={medidas} />}
      <Licenca b={b} />
      {b.estado !== 'ausente' && (
        <div className="space-y-1">
          <Barra valor={b.bytes ? b.bytes_baixados / b.bytes : 0} rotulo={`Download do ${b.nome}`} />
          <p className="text-xs text-muted-foreground">
            {b.pausado ? 'pausado' : (ESTADO[b.estado] ?? 'parado')} · {bytes(b.bytes_baixados)} de {bytes(b.bytes)}
          </p>
        </div>
      )}
      {b.erro && !b.pausado && <p className={b.estado === 'erro' ? 'text-sm text-destructive' : 'text-sm text-muted-foreground'}>{b.erro}</p>}
      <Erro>{erro}</Erro>
      <div className="flex flex-wrap gap-2">
        {andando(b) ? (
          <>
            <Button variant="outline" size="sm" disabled={ocupado} onClick={() => void fazer(() => api.pausarBaixavel(b.funcao, b.id))}>
              <Pause className="h-4 w-4" /> Pausar
            </Button>
            <Button variant="outline" size="sm" disabled={ocupado} onClick={() => void fazer(() => api.cancelarBaixavel(b.funcao, b.id))}>
              <Square className="h-4 w-4" /> Cancelar
            </Button>
          </>
        ) : (
          <Button variant="outline" size="sm" disabled={ocupado || b.motivo === 'pacote_ausente'} onClick={() => (parado && b.licenca_ja_aceita ? baixar() : setPedir(true))}>
            {parado ? <Play className="h-4 w-4" /> : <Download className="h-4 w-4" />} {parado ? 'Continuar' : 'Baixar'} {b.bytes > 0 && `(${bytes(Math.max(0, b.bytes - b.bytes_baixados))})`}
          </Button>
        )}
        {!andando(b) && (parado || b.origem !== 'catalogo') && (
          <Button variant="outline" size="sm" disabled={ocupado} onClick={() => setTirar(true)}>
            <Trash2 className="h-4 w-4" /> {b.origem === 'catalogo' ? 'Descartar' : 'Tirar da lista'}
          </Button>
        )}
      </div>
      {pedir && (
        <DialogoBaixar
          b={b}
          livre={livre}
          aoFechar={() => setPedir(false)}
          aoBaixar={() => {
            setPedir(false)
            baixar()
          }}
        />
      )}
      <DialogoRemover
        nome={b.nome}
        apontado={b.origem === 'local'}
        detalhe="O que já foi baixado deste modelo sai do disco."
        aberto={tirar}
        aoFechar={() => setTirar(false)}
        aoRemover={() => {
          setTirar(false)
          void fazer(() => api.removerBaixavel(b.funcao, b.id))
        }}
      />
    </li>
  )
}
