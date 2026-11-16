/**
 * Constelación 3D — matemáticas y escena. Cada tipo de nota es una
 * constelación colocada sobre una esfera (espiral áurea en 3D); cada nota una
 * estrella cuyo tamaño depende de sus conexiones y de lo reciente que esté.
 * Todo aquí es puro y determinista: el mismo grafo produce la misma galaxia,
 * y la GPU (stellar3dRenderer) solo recibe arrays tipados listos para volar.
 */

import { colorForKind, hashValue } from '../views/libraryShared'
import type { KnowledgeGraph, KnowledgeNode } from '../views/libraryShared'

export type Star3D = KnowledgeNode & {
  x: number
  y: number
  z: number
  /** Radio base en píxeles de referencia (a profundidad 900). */
  r: number
  rgb: [number, number, number]
  degree: number
  phase: number
  speed: number
  recency: number
  cluster: string
}

export type Cluster3D = { kind: string; x: number; y: number; z: number; count: number }

export type Scene3D = {
  stars: Star3D[]
  indexOf: Map<string, number>
  /** GPU: posición por estrella (n·3). */
  positions: Float32Array
  /** GPU: color por estrella (n·3). */
  colors: Float32Array
  /** GPU: tamaño, fase de titileo y velocidad por estrella (n·3). */
  starMeta: Float32Array
  /** GPU: los dos extremos de cada hilo, con color (m·2·3). */
  edgeEndpoints: Float32Array
  edgeColors: Float32Array
  /** GPU: por vértice de hilo, [t a lo largo del hilo, semilla del pulso] (m·2·2). */
  edgeStatic: Float32Array
  edges: Array<[number, number]>
  clusters: Cluster3D[]
  neighbours: Map<string, Set<string>>
  centroid: [number, number, number]
  /** Radio de la esfera que envuelve toda la galaxia (para encuadrar la cámara). */
  radius: number
}

const GOLDEN = 2.399963229728653
/** Distancia de cada constelación al centro de la galaxia. */
const CLUSTER_ORBIT = 1300
/** Longitud de reposo de los muelles que siguen los [[enlaces]]. */
const SPRING_REST = 190

export function mulberry32(seed: number): () => number {
  let a = seed >>> 0
  return () => {
    a = (a + 0x6d2b79f5) | 0
    let t = Math.imul(a ^ (a >>> 15), 1 | a)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}

export function hexToRgb(hex: string): [number, number, number] {
  const value = hex.replace('#', '')
  const full = value.length === 3 ? value.split('').map((c) => c + c).join('') : value
  const int = Number.parseInt(full, 16)
  if (!Number.isFinite(int) || full.length !== 6) return [0.62, 0.66, 0.74]
  return [((int >> 16) & 255) / 255, ((int >> 8) & 255) / 255, (int & 255) / 255]
}

/**
 * Construye la escena 3D del grafo. La relajación de fuerzas se limita a
 * repulsión DENTRO de cada constelación (con muestreo en las muy grandes) más
 * muelles globales: O(Σ nᵢ²) contenido, nada del O(n²) global que congelaba
 * la interfaz con vaults de miles de notas.
 */
export function buildStarScene(graph: KnowledgeGraph): Scene3D {
  const degrees = new Map<string, number>()
  graph.edges.forEach((edge) => {
    degrees.set(edge.source, (degrees.get(edge.source) || 0) + 1)
    degrees.set(edge.target, (degrees.get(edge.target) || 0) + 1)
  })

  const groups = new Map<string, KnowledgeNode[]>()
  graph.nodes.forEach((node) => groups.set(node.kind, [...(groups.get(node.kind) || []), node]))
  const order = [...groups.entries()].sort((a, b) => {
    if (a[0] === 'core') return -1
    if (b[0] === 'core') return 1
    return b[1].length - a[1].length
  })

  const stars: Star3D[] = []
  const clusters: Cluster3D[] = []
  const centerByKind = new Map<string, [number, number, number]>()
  const localRadiusByKind = new Map<string, number>()
  const now = Date.now()
  const nonCoreTotal = Math.max(1, order.filter(([kind]) => kind !== 'core').length)
  let nonCoreIndex = 0

  order.forEach(([kind, nodes]) => {
    let cx = 0
    let cy = 0
    let cz = 0
    if (kind !== 'core') {
      // Galaxia aplanada: los centros se reparten en un disco (y comprimido)
      // y no en una esfera, para que las constelaciones traseras no se
      // apilen en pantalla sobre las delanteras al mirar desde fuera.
      const y = 1 - (2 * (nonCoreIndex + 0.5)) / nonCoreTotal
      const flat = Math.sqrt(Math.max(0, 1 - y * y))
      const theta = nonCoreIndex * GOLDEN + 0.7
      cx = Math.cos(theta) * flat * CLUSTER_ORBIT
      cy = y * CLUSTER_ORBIT * 0.6
      cz = Math.sin(theta) * flat * CLUSTER_ORBIT
      nonCoreIndex++
    }
    centerByKind.set(kind, [cx, cy, cz])
    const localR = kind === 'core' && nodes.length === 1 ? 0 : Math.min(200, Math.max(85, 60 + 22 * Math.sqrt(nodes.length)))
    localRadiusByKind.set(kind, localR)
    clusters.push({ kind, x: cx, y: cy, z: cz, count: nodes.length })

    // Hubs al corazón: dentro de cada constelación, las notas más enlazadas
    // se colocan primero en la espiral áurea (que crece desde el centro) y
    // las satélites quedan en la periferia — el mapa se lee por importancia.
    const ordered = kind === 'core' ? nodes : [...nodes].sort((a, b) => {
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
      let z = cz
      if (localR > 0) {
        // Espiral áurea dentro de una bola con radio de raíz cuadrada: las
        // capas interiores quedan densas y el hub (índice 0) casi en el
        // centro exacto de la constelación.
        const fy = 1 - (2 * (index + 0.5)) / ordered.length
        const flat = Math.sqrt(Math.max(0, 1 - fy * fy))
        const theta = index * GOLDEN + (seed % 360) * 0.01745
        const radial = localR * Math.sqrt((index + 0.5) / ordered.length) * (0.9 + 0.2 * rnd())
        x = cx + Math.cos(theta) * flat * radial
        y = cy + fy * radial
        z = cz + Math.sin(theta) * flat * radial
      }
      // Recencia: una nota tocada hoy brilla más que una de hace medio año.
      const ageDays = Math.max(0, (now - new Date(node.modified).getTime()) / 86400000)
      const recency = Math.max(0.75, Math.min(1.25, 1.25 - ageDays / 240))
      const degree = degrees.get(node.id) || 0
      stars.push({
        ...node,
        x, y, z,
        r: (4.8 + Math.min(9, degree * 1.6) + (kind === 'core' ? 5.5 : 0)) * recency,
        rgb: hexToRgb(colorForKind(kind)),
        degree,
        phase: (seed % 6283) / 1000,
        speed: 0.55 + (seed % 100) / 140,
        recency,
        cluster: kind,
      })
    })
  })

  // Pares de índices de los hilos (descarta enlaces a notas filtradas).
  const indexOf = new Map(stars.map((star, i) => [star.id, i]))
  const edges: Array<[number, number]> = []
  for (const edge of graph.edges) {
    const a = indexOf.get(edge.source)
    const b = indexOf.get(edge.target)
    if (a != null && b != null && a !== b) edges.push([a, b])
  }

  // Asentado: repulsión dentro de cada constelación + muelles en los hilos.
  const byCluster = new Map<string, number[]>()
  stars.forEach((star, i) => {
    const list = byCluster.get(star.cluster)
    if (list) list.push(i)
    else byCluster.set(star.cluster, [i])
  })
  const n = stars.length
  const iterations = Math.min(90, 44 + Math.round(Math.sqrt(Math.max(n, 1)) * 2.2))
  const rng = mulberry32(0x5f3759df)
  for (let step = 0; step < iterations; step++) {
    const ramp = 1 - step / iterations
    for (const [kind, list] of byCluster) {
      const len = list.length
      if (len < 2) continue
      // En constelaciones enormes se muestrea: la forma sale igual y el coste
      // deja de explotar con miles de notas del mismo tipo.
      const sampleCap = 110
      const full = len <= 220
      for (let ai = 0; ai < len; ai++) {
        const a = stars[list[ai]]
        const samples = full ? len : sampleCap
        for (let s = 0; s < samples; s++) {
          const bi = full ? s : Math.floor(rng() * len)
          if (bi === ai) continue
          const b = stars[list[bi]]
          let dx = a.x - b.x
          let dy = a.y - b.y
          let dz = a.z - b.z
          let d2 = dx * dx + dy * dy + dz * dz
          if (d2 < 4) {
            dx = (rng() - 0.5) * 2 + 0.01
            dy = (rng() - 0.5) * 2
            dz = (rng() - 0.5) * 2
            d2 = 4
          }
          const d = Math.sqrt(d2)
          const force = Math.min(30, (26000 * ramp) / (d2 + 90)) * 0.5
          const fx = (dx / d) * force
          const fy = (dy / d) * force
          const fz = (dz / d) * force
          a.x += fx; a.y += fy; a.z += fz
          b.x -= fx; b.y -= fy; b.z -= fz
        }
      }
      // Contención suave: cada constelación vive dentro de su bola y no se
      // derrama sobre la vecina (el radio de bola ya acota el hinchado).
      const center = centerByKind.get(kind)!
      const limit = localRadiusByKind.get(kind)! * 1.15
      for (const index of list) {
        const star = stars[index]
        const dx = star.x - center[0]
        const dy = star.y - center[1]
        const dz = star.z - center[2]
        const d = Math.hypot(dx, dy, dz)
        if (d > limit && d > 0) {
          const k = limit / d
          star.x = center[0] + dx * k
          star.y = center[1] + dy * k
          star.z = center[2] + dz * k
        }
      }
    }
    for (const [ai, bi] of edges) {
      const a = stars[ai]
      const b = stars[bi]
      const dx = b.x - a.x
      const dy = b.y - a.y
      const dz = b.z - a.z
      const d = Math.max(0.01, Math.hypot(dx, dy, dz))
      // Los hilos dentro de una constelación tiran fuerte; los que cruzan
      // entre constelaciones apenas rozan, para que cada tipo mantenga su
      // territorio en la esfera y la galaxia no se colapse en una mancha.
      const factorCruce = a.cluster === b.cluster ? 1 : 0.3
      const force = ((d - SPRING_REST) / d) * 0.05 * (0.35 + 0.65 * ramp) * factorCruce
      a.x += dx * force; a.y += dy * force; a.z += dz * force
      b.x -= dx * force; b.y -= dy * force; b.z -= dz * force
    }
  }

  // Centroides reales de cada constelación tras el asentado (para las etiquetas).
  for (const cluster of clusters) {
    let sx = 0
    let sy = 0
    let sz = 0
    let count = 0
    for (const star of stars) {
      if (star.cluster === cluster.kind) {
        sx += star.x
        sy += star.y
        sz += star.z
        count++
      }
    }
    if (count > 0) {
      cluster.x = sx / count
      cluster.y = sy / count
      cluster.z = sz / count
    }
  }

  // Arrays listos para la GPU.
  const positions = new Float32Array(n * 3)
  const colors = new Float32Array(n * 3)
  const starMeta = new Float32Array(n * 3)
  stars.forEach((star, i) => {
    positions[i * 3] = star.x
    positions[i * 3 + 1] = star.y
    positions[i * 3 + 2] = star.z
    colors[i * 3] = star.rgb[0]
    colors[i * 3 + 1] = star.rgb[1]
    colors[i * 3 + 2] = star.rgb[2]
    starMeta[i * 3] = star.r
    starMeta[i * 3 + 1] = star.phase
    starMeta[i * 3 + 2] = star.speed
  })

  const m = edges.length
  const edgeEndpoints = new Float32Array(m * 6)
  const edgeColors = new Float32Array(m * 6)
  const edgeStatic = new Float32Array(m * 4)
  edges.forEach(([ai, bi], e) => {
    const a = stars[ai]
    const b = stars[bi]
    edgeEndpoints.set([a.x, a.y, a.z], e * 6)
    edgeEndpoints.set([b.x, b.y, b.z], e * 6 + 3)
    edgeColors.set(a.rgb, e * 6)
    edgeColors.set(b.rgb, e * 6 + 3)
    const seed = (hashValue(`${a.id}→${b.id}`) % 100000) / 100000
    edgeStatic[e * 4] = 0
    edgeStatic[e * 4 + 1] = seed
    edgeStatic[e * 4 + 2] = 1
    edgeStatic[e * 4 + 3] = seed
  })

  const neighbours = new Map<string, Set<string>>()
  for (const [ai, bi] of edges) {
    const a = stars[ai].id
    const b = stars[bi].id
    if (!neighbours.has(a)) neighbours.set(a, new Set())
    if (!neighbours.has(b)) neighbours.set(b, new Set())
    neighbours.get(a)!.add(b)
    neighbours.get(b)!.add(a)
  }

  let cx = 0
  let cy = 0
  let cz = 0
  for (const star of stars) {
    cx += star.x
    cy += star.y
    cz += star.z
  }
  const centroid: [number, number, number] = n ? [cx / n, cy / n, cz / n] : [0, 0, 0]
  let radius = 260
  for (const star of stars) {
    radius = Math.max(radius, Math.hypot(star.x - centroid[0], star.y - centroid[1], star.z - centroid[2]))
  }

  return { stars, indexOf, positions, colors, starMeta, edgeEndpoints, edgeColors, edgeStatic, edges, clusters, neighbours, centroid, radius }
}

/* ── Matrices y proyección (column-major, el estándar de WebGL) ─────────── */

export type Mat4 = Float32Array

export function mat4Multiply(a: Mat4, b: Mat4): Mat4 {
  const out = new Float32Array(16)
  for (let c = 0; c < 4; c++) {
    for (let r = 0; r < 4; r++) {
      out[c * 4 + r] = a[r] * b[c * 4] + a[4 + r] * b[c * 4 + 1] + a[8 + r] * b[c * 4 + 2] + a[12 + r] * b[c * 4 + 3]
    }
  }
  return out
}

export function perspective(fovY: number, aspect: number, near: number, far: number): Mat4 {
  const f = 1 / Math.tan(fovY / 2)
  const nf = 1 / (near - far)
  const m = new Float32Array(16)
  m[0] = f / aspect
  m[5] = f
  m[10] = (far + near) * nf
  m[11] = -1
  m[14] = 2 * far * near * nf
  return m
}

export function lookAt(eye: readonly number[], center: readonly number[], up: readonly number[]): Mat4 {
  let zx = eye[0] - center[0]
  let zy = eye[1] - center[1]
  let zz = eye[2] - center[2]
  let len = Math.hypot(zx, zy, zz) || 1
  zx /= len; zy /= len; zz /= len
  let xx = up[1] * zz - up[2] * zy
  let xy = up[2] * zx - up[0] * zz
  let xz = up[0] * zy - up[1] * zx
  len = Math.hypot(xx, xy, xz)
  if (len === 0) {
    // Mirando exactamente hacia arriba: se elige un lateral cualquiera.
    xx = 1; xy = 0; xz = 0
  } else {
    xx /= len; xy /= len; xz /= len
  }
  const yx = zy * xz - zz * xy
  const yy = zz * xx - zx * xz
  const yz = zx * xy - zy * xx
  const m = new Float32Array(16)
  m[0] = xx; m[1] = yx; m[2] = zx; m[3] = 0
  m[4] = xy; m[5] = yy; m[6] = zy; m[7] = 0
  m[8] = xz; m[9] = yz; m[10] = zz; m[11] = 0
  m[12] = -(xx * eye[0] + xy * eye[1] + xz * eye[2])
  m[13] = -(yx * eye[0] + yy * eye[1] + yz * eye[2])
  m[14] = -(zx * eye[0] + zy * eye[1] + zz * eye[2])
  m[15] = 1
  return m
}

export type Projected = { x: number; y: number; depth: number; behind: boolean }

export function projectPoint(x: number, y: number, z: number, vp: Mat4, width: number, height: number): Projected {
  const cw = vp[3] * x + vp[7] * y + vp[11] * z + vp[15]
  if (cw <= 0.001) return { x: -9999, y: -9999, depth: cw, behind: true }
  const cx = vp[0] * x + vp[4] * y + vp[8] * z + vp[12]
  const cy = vp[1] * x + vp[5] * y + vp[9] * z + vp[13]
  return { x: ((cx / cw) * 0.5 + 0.5) * width, y: (0.5 - (cy / cw) * 0.5) * height, depth: cw, behind: false }
}

/** Ojo de la cámara orbital a partir de yaw/pitch/distancia alrededor del objetivo. */
export function orbitEye(target: readonly number[], yaw: number, pitch: number, dist: number): [number, number, number] {
  const cp = Math.cos(pitch)
  return [
    target[0] + dist * cp * Math.sin(yaw),
    target[1] + dist * Math.sin(pitch),
    target[2] + dist * cp * Math.cos(yaw),
  ]
}

/** Distancia que encuadra una esfera de radio dado en el cono de visión. */
export function fitDistance(radius: number, fovY: number): number {
  return radius / Math.max(0.05, Math.sin(fovY / 2)) * 1.12 + 140
}
