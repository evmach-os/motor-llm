// O visualizador do .glb: girar (arrastar), aproximar (roda) e mover (botão direito). Carregado só quando se abre um
// modelo (o three.js é grande): quem importa usa `lazy`.
import { useEffect, useRef, useState } from 'react'
import * as THREE from 'three'
import { OrbitControls } from 'three/examples/jsm/controls/OrbitControls.js'
import { RoomEnvironment } from 'three/examples/jsm/environments/RoomEnvironment.js'
import { GLTFLoader } from 'three/examples/jsm/loaders/GLTFLoader.js'

/** Libera a memória da placa: geometrias, materiais e as texturas deles. */
function soltar(raiz: THREE.Object3D) {
  raiz.traverse((o) => {
    if (!(o instanceof THREE.Mesh)) return
    ;(o.geometry as THREE.BufferGeometry).dispose()
    for (const m of (Array.isArray(o.material) ? o.material : [o.material]) as THREE.Material[]) {
      for (const v of Object.values(m)) if (v instanceof THREE.Texture) v.dispose()
      m.dispose()
    }
  })
}

type Material = THREE.Material | THREE.Material[]
const lista = (m: Material) => (Array.isArray(m) ? m : [m])

/** Argila com luz de lado e sombra nas dobras: é o que mostra o relevo quando não há cor. */
const argila = () => new THREE.MeshStandardMaterial({ color: 0x9c8f84, roughness: 0.62, metalness: 0, side: THREE.DoubleSide })

/** Cor por vértice que muda de um ponto para outro: toda igual não ajuda a ver nada. */
function pintada(o: THREE.Mesh) {
  const c = (o.geometry as THREE.BufferGeometry).attributes.color
  if (!c) return false
  const passo = Math.max(1, Math.floor(c.count / 500))
  for (let i = passo; i < c.count; i += passo) if (Math.abs(c.getX(i) - c.getX(0)) + Math.abs(c.getY(i) - c.getY(0)) + Math.abs(c.getZ(i) - c.getZ(0)) > 0.05) return true
  return false
}

const temCor = (o: THREE.Mesh) => pintada(o) || lista(o.material).some((m) => m instanceof THREE.MeshStandardMaterial && !!m.map)

/** Devolve os materiais do arquivo e joga fora a argila. */
function devolver(guardados: Map<THREE.Mesh, Material>) {
  for (const [o, m] of guardados) {
    lista(o.material).forEach((x) => x.dispose())
    o.material = m
  }
  guardados.clear()
}

function porArgila(pecas: THREE.Mesh[], guardados: Map<THREE.Mesh, Material>) {
  for (const o of pecas) {
    guardados.set(o, o.material)
    o.material = argila()
  }
}

/** `grupo`: os visualizadores com o mesmo grupo giram juntos. `formas`: argila no lugar das cores; sem dizer, só nas peças sem cor. */
export default function Visualizador({ url, aramado, formas, grupo }: { url: string; aramado: boolean; formas?: boolean; grupo?: EventTarget }) {
  const caixa = useRef<HTMLDivElement>(null)
  const cena = useRef<THREE.Scene | null>(null)
  const luzes = useRef<THREE.Group | null>(null)
  const originais = useRef(new Map<THREE.Mesh, Material>())
  const [estado, setEstado] = useState<'carregando' | 'pronto' | string>('carregando')

  useEffect(() => {
    const div = caixa.current
    if (!div) return
    let render: THREE.WebGLRenderer
    try {
      render = new THREE.WebGLRenderer({ antialias: true, alpha: true })
    } catch {
      setEstado('Esta máquina não abriu o WebGL: não dá para mostrar o modelo aqui (o arquivo .glb está certo e pode ser aberto em outro programa).')
      return
    }
    let vivo = true
    const s = new THREE.Scene()
    cena.current = s
    const camera = new THREE.PerspectiveCamera(40, 1, 0.01, 100)
    const controles = new OrbitControls(camera, render.domElement)
    render.setPixelRatio(Math.min(window.devicePixelRatio, 2))
    div.appendChild(render.domElement)
    const pmrem = new THREE.PMREMGenerator(render)
    const ambiente = pmrem.fromScene(new RoomEnvironment(), 0.04)
    s.environment = ambiente.texture
    // presas à câmera: ao girar, a luz continua vindo do alto, de um lado, e o relevo aparece de qualquer ângulo
    const doRelevo = new THREE.Group()
    for (const [cor, forca, x, y, z] of [[0xfff4e6, 3.2, -3, 4, 3], [0xb8ccff, 0.5, 4, 0, 2], [0xffffff, 1.6, 2, 3, -5]] as const) {
      const l = new THREE.DirectionalLight(cor, forca)
      l.position.set(x, y, z)
      doRelevo.add(l, l.target)
    }
    doRelevo.visible = false
    camera.add(doRelevo)
    s.add(camera)
    luzes.current = doRelevo
    const guardados = originais.current
    // desenha só quando algo muda: parado, não gasta a placa (o jogo pode estar usando)
    const desenhar = () => render.render(s, camera)
    let seguindo = false
    controles.addEventListener('change', () => {
      desenhar()
      if (!seguindo) grupo?.dispatchEvent(new CustomEvent('girou', { detail: { controles, camera } }))
    })
    const seguir = (e: Event) => {
      const outro = (e as CustomEvent<{ controles: OrbitControls; camera: THREE.Camera }>).detail
      if (outro.controles === controles) return
      seguindo = true
      camera.position.copy(outro.camera.position)
      controles.target.copy(outro.controles.target)
      controles.update()
      seguindo = false
    }
    grupo?.addEventListener('girou', seguir)
    const medir = () => {
      const { clientWidth: w, clientHeight: h } = div
      if (!w || !h) return
      render.setSize(w, h)
      camera.aspect = w / h
      camera.updateProjectionMatrix()
      desenhar()
    }
    const observador = new ResizeObserver(medir)
    observador.observe(div)
    div.addEventListener('redesenhar', desenhar)

    new GLTFLoader().load(
      url,
      (g) => {
        if (!vivo) return soltar(g.scene)
        // centraliza e põe a câmera à distância em que o objeto cabe
        const limites = new THREE.Box3().setFromObject(g.scene)
        const raio = limites.getBoundingSphere(new THREE.Sphere()).radius || 1
        g.scene.position.sub(limites.getCenter(new THREE.Vector3()))
        s.add(g.scene)
        camera.near = raio / 100
        camera.far = raio * 100
        camera.position.set(raio * 1.6, raio * 1.1, raio * 2.6)
        controles.target.set(0, 0, 0)
        controles.update()
        medir()
        setEstado('pronto')
      },
      undefined,
      () => vivo && setEstado('O arquivo não abriu no visualizador.'),
    )
    return () => {
      vivo = false
      observador.disconnect()
      grupo?.removeEventListener('girou', seguir)
      div.removeEventListener('redesenhar', desenhar)
      controles.dispose()
      // com a argila no lugar, os materiais do arquivo estão guardados aqui
      devolver(guardados)
      luzes.current = null
      soltar(s)
      ambiente.dispose()
      pmrem.dispose()
      render.dispose()
      render.domElement.remove()
      cena.current = null
    }
  }, [url, grupo])

  useEffect(() => {
    const s = cena.current
    if (!s || estado !== 'pronto') return
    const pecas: THREE.Mesh[] = []
    s.traverse((o) => o instanceof THREE.Mesh && pecas.push(o))
    devolver(originais.current)
    // sem cor nenhuma, o branco esconderia tudo
    const relevo = formas ?? !pecas.some(temCor)
    if (relevo) porArgila(pecas, originais.current)
    if (luzes.current) luzes.current.visible = relevo
    s.environmentIntensity = relevo ? 0.18 : 1
    for (const o of pecas) for (const m of lista(o.material)) if ('wireframe' in m) m.wireframe = aramado
    caixa.current?.dispatchEvent(new Event('redesenhar'))
  }, [aramado, formas, estado])

  return (
    <div className="relative h-[26rem] w-full overflow-hidden rounded-md border border-border bg-muted/40">
      <div ref={caixa} className="h-full w-full" role="img" aria-label="Modelo 3D: arraste para girar, roda do mouse para aproximar" />
      {estado !== 'pronto' && <p className="absolute inset-0 flex items-center justify-center p-6 text-center text-sm text-muted-foreground">{estado === 'carregando' ? 'abrindo o modelo…' : estado}</p>}
    </div>
  )
}
