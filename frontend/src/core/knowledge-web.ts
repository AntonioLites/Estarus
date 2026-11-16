/**
 * Layout organizado del mapa 2D de la Biblioteca (KnowledgeWeb). Mismos
 * principios que la Constelación 3D: cada tipo de nota es una constelación
 * con territorio propio en un disco (espiral solar), y dentro de cada una
 * los hubs —las notas más enlazadas— quedan en el corazón y las satélites
 * fuera, para que el mapa se lea de un vistazo y no sea una nube al azar.
 * La relajación es local a cada constelación (muestreada en las enormes):
 * nada de la repulsión global O(n²) que revolvía todo y congelaba la búsqueda.
 * Determinista: el mismo grafo produce siempre el mismo mapa.
 */

import { colorForKind, hashValue } from '../views/libraryShared'
import type { KnowledgeGraph, KnowledgeNode } from '../views/libraryShared'
import { mulberry32 } from './stellar3d'

const GOLDEN = 2.399963229728653

export type WebNode = KnowledgeNode & {
  x: number
  y: number
  radius: number
  color: string
  degree: number
  cluster: string
}

export type WebCluster = { kind: string; x: number; y: number; count: number; radius: number }

export type WebLayout = {
  nodes: WebNode[]
  edges: Array<[number, number]>
  clusters: WebCluster[]
}

export function buildWebLayout(graph: KnowledgeGraph): WebLayout {
  const degrees = new Map<string, number>()
  graph.edges.forEach((edge) => {
    degrees.set(edge.source, (degrees.get(edge.source) || 0) + 1)
    degrees.set(edge.target, (degrees.get(edge.target) || 0) + 1)
  })

  // Constelaciones: el núcleo primero y luego por tamaño (empate por nombre,
  // para que el orden no baile entre refrescos).
  const groups = new Map<string, KnowledgeNode[]>()
  graph.nodes.forEach((node) => groups.set(node.kind, [...(groups.get(node.kind) || []), node]))
  const order = [...groups.entries()].sort((a, b) => {
    if (a[0] === 'core') return -1
    if (b[0] === 'core') return 1
    if (b[1].length !== a[1].length) return b[1].length - a[1].length
    return a[0].localeCompare(b[0])
  })

  const nonCoreTotal = Math.max(1, order.filter(([kind]) => kind !== 'core').length)
  // El disco crece con el número de constelaciones para que cada una tenga
  // aire: la separación típica entre centros del girasol es ~1.77·R/√k.
  const ringR = Math.min(1600, Math.max(480, 330 * Math.sqrt(nonCoreTotal)))

  const nodes: WebNode[] = []
  const clusters: WebCluster[] = []
  const centerByKind = new Map<string, [number, number]>()
  const ballByKind = new Map<string, number>()
  let nonCoreIndex = 0

  order.forEach(([kind, kindNodes]) => {
    let cx = 0
    let cy = 0
    if (kind !== 'core') {
      // Espiral solar (girasol): reparte los centros por el disco sin
      // carriles ni huecos, y siempre igual para el mismo grafo.
      const r = ringR * Math.sqrt((nonCoreIndex + 0.5) / nonCoreTotal)
      const theta = nonCoreIndex * GOLDEN + 0.9
      cx = Math.cos(theta) * r
      cy = Math.sin(theta) * r
      nonCoreIndex++
    }
    centerByKind.set(kind, [cx, cy])
    const ballR = kind === 'core' && kindNodes.length === 1 ? 0 : Math.min(190, Math.max(80, 55 + 18 * Math.sqrt(kindNodes.length)))
    ballByKind.set(kind, ballR)
    clusters.push({ kind, x: cx, y: cy, count: kindNodes.length, radius: ballR })

    // Hubs al corazón: por grado descendente (empate por título) la espiral
    // deja las notas más enlazadas cerca del centro de la constelación.
    const ordered = kind === 'core' ? kindNodes : [...kindNodes].sort((a, b) => {
      const da = degrees.get(a.id) || 0
      const db = degrees.get(b.id) || 0
      if (db !== da) return db - da
      return a.title.localeCompare(b.title)
    })

    ordered.forEach((node, index) => {
      const seed = hashValue(node.id)
      const rnd = mulberry32(seed)
      let x = cx
      let y = cy
      if (ballR > 0) {
        const rr = ballR * Math.sqrt((index + 0.5) / ordered.length) * (0.88 + 0.24 * rnd())
        const theta = index * GOLDEN + (seed % 360) * 0.01745
        x = cx + Math.cos(theta) * rr
        y = cy + Math.sin(theta) * rr
      }
      const degree = degrees.get(node.id) || 0
      nodes.push({
        ...node,
        x, y,
        radius: 5.5 + Math.min(9, degree * 1.7) + (kind === 'core' ? 7 : 0),
        color: colorForKind(kind),
        degree,
        cluster: kind,
      })
    })
  })

  const indexOf = new Map(nodes.map((node, i) => [node.id, i]))
  const edges: Array<[number, number]> = []
  for (const edge of graph.edges) {
    const a = indexOf.get(edge.source)
    const b = indexOf.get(edge.target)
    if (a != null && b != null && a !== b) edges.push([a, b])
  }

  // Asentado local: repulsión dentro de cada constelación, contención en su
  // bola y muelles en los hilos (los que cruzan entre constelaciones apenas
  // tiran, para que cada tipo conserve su territorio).
  const byCluster = new Map<string, number[]>()
  nodes.forEach((node, i) => {
    const list = byCluster.get(node.cluster)
    if (list) list.push(i)
    else byCluster.set(node.cluster, [i])
  })
  const n = nodes.length
  const iterations = Math.min(80, 40 + Math.round(2.2 * Math.sqrt(Math.max(n, 1))))
  const rng = mulberry32(0x2b992dd7)
  for (let step = 0; step < iterations; step++) {
    const ramp = 1 - step / iterations
    for (const [kind, list] of byCluster) {
      const len = list.length
      if (len < 2) continue
      const full = len <= 220
      const samples = full ? len : 110
      for (let ai = 0; ai < len; ai++) {
        const a = nodes[list[ai]]
        for (let s = 0; s < samples; s++) {
          const bi = full ? s : Math.floor(rng() * len)
          if (bi === ai) continue
          const b = nodes[list[bi]]
          let dx = a.x - b.x
          let dy = a.y - b.y
          let d2 = dx * dx + dy * dy
          if (d2 < 4) {
            dx = (rng() - 0.5) * 2 + 0.01
            dy = (rng() - 0.5) * 2
            d2 = 4
          }
          const d = Math.sqrt(d2)
          const force = Math.min(26, (21000 * ramp) / (d2 + 80)) * 0.5
          const fx = (dx / d) * force
          const fy = (dy / d) * force
          a.x += fx; a.y += fy
          b.x -= fx; b.y -= fy
        }
      }
      // Contención: la constelación vive dentro de su bola.
      const center = centerByKind.get(kind)!
      const limit = ballByKind.get(kind)! * 1.18
      for (const index of list) {
        const node = nodes[index]
        const dx = node.x - center[0]
        const dy = node.y - center[1]
        const d = Math.hypot(dx, dy)
        if (d > limit && d > 0) {
          node.x = center[0] + (dx * limit) / d
          node.y = center[1] + (dy * limit) / d
        }
      }
    }
    for (const [ai, bi] of edges) {
      const a = nodes[ai]
      const b = nodes[bi]
      const dx = b.x - a.x
      const dy = b.y - a.y
      const d = Math.max(0.01, Math.hypot(dx, dy))
      const cross = a.cluster === b.cluster ? 1 : 0.3
      const force = ((d - 130) / d) * 0.05 * (0.35 + 0.65 * ramp) * cross
      a.x += dx * force; a.y += dy * force
      b.x -= dx * force; b.y -= dy * force
    }
  }

  // Centroides reales tras el asentado (donde se dibuja el nombre).
  for (const cluster of clusters) {
    let sx = 0
    let sy = 0
    let count = 0
    for (const node of nodes) {
      if (node.cluster === cluster.kind) {
        sx += node.x
        sy += node.y
        count++
      }
    }
    if (count > 0) {
      cluster.x = sx / count
      cluster.y = sy / count
    }
  }

  return { nodes, edges, clusters }
}
