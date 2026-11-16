import { describe, expect, it } from 'vitest'
import type { KnowledgeGraph, KnowledgeNode } from './libraryShared'
import {
  buildStarScene,
  fitDistance,
  hexToRgb,
  lookAt,
  mat4Multiply,
  orbitEye,
  perspective,
  projectPoint,
} from './stellar3d'

function node(id: string, overrides: Partial<KnowledgeNode> = {}): KnowledgeNode {
  return {
    id,
    title: id.split('/').pop() || id,
    path: `${id}.md`,
    folder: id.includes('/') ? id.slice(0, id.lastIndexOf('/')) : '.',
    kind: 'nota',
    tags: [],
    modified: '2026-01-01T00:00:00Z',
    size: 120,
    preview: `cuerpo de ${id}`,
    ...overrides,
  }
}

function graphFixture(): KnowledgeGraph {
  return {
    vault_path: 'C:/vault',
    nodes: [
      node('nucleo', { kind: 'core', title: 'Núcleo' }),
      node('a', { kind: 'persona', title: 'Ada' }),
      node('b', { kind: 'persona', title: 'Bruno' }),
      node('c', { kind: 'proyecto', title: 'Cassiopea' }),
      node('d', { kind: 'nota', title: 'Diario' }),
    ],
    edges: [
      { source: 'nucleo', target: 'a' },
      { source: 'a', target: 'b' },
      { source: 'a', target: 'c' },
    ],
  }
}

describe('buildStarScene', () => {
  it('es determinista: el mismo grafo produce exactamente la misma galaxia', () => {
    const first = buildStarScene(graphFixture())
    const second = buildStarScene(graphFixture())
    expect(Array.from(first.positions)).toEqual(Array.from(second.positions))
    expect(Array.from(first.edgeStatic)).toEqual(Array.from(second.edgeStatic))
  })

  it('coloca todas las estrellas en posiciones finitas y cuenta los grados', () => {
    const scene = buildStarScene(graphFixture())
    expect(scene.stars).toHaveLength(5)
    for (const star of scene.stars) {
      expect(Number.isFinite(star.x)).toBe(true)
      expect(Number.isFinite(star.y)).toBe(true)
      expect(Number.isFinite(star.z)).toBe(true)
    }
    const ada = scene.stars.find((star) => star.id === 'a')!
    expect(ada.degree).toBe(3)
    const diario = scene.stars.find((star) => star.id === 'd')!
    expect(diario.degree).toBe(0)
  })

  it('deja el núcleo cerca del origen y agrupa los tipos en constelaciones', () => {
    const scene = buildStarScene(graphFixture())
    const nucleo = scene.stars.find((star) => star.id === 'nucleo')!
    // Los muelles de sus enlaces pueden arrastrarlo un poco, pero debe quedar
    // mucho más cerca del centro que las constelaciones (órbita 1300).
    const drift = Math.hypot(nucleo.x, nucleo.y, nucleo.z)
    expect(drift).toBeLessThan(450)
    const kinds = new Set(scene.clusters.map((cluster) => cluster.kind))
    expect(kinds).toEqual(new Set(['core', 'persona', 'proyecto', 'nota']))
    const personas = scene.clusters.find((cluster) => cluster.kind === 'persona')!
    expect(personas.count).toBe(2)
  })

  it('convierte los enlaces en pares de índices y vecinos simétricos', () => {
    const scene = buildStarScene(graphFixture())
    expect(scene.edges).toHaveLength(3)
    expect(scene.edgeEndpoints).toHaveLength(3 * 6)
    expect(scene.edgeColors).toHaveLength(3 * 6)
    expect(scene.edgeStatic).toHaveLength(3 * 4)
    expect(scene.indexOf.get('a')).toBeDefined()
    const a = scene.indexOf.get('a')!
    const b = scene.indexOf.get('b')!
    expect(scene.edges).toContainEqual([a, b])
    expect(scene.neighbours.get('a')?.has('b')).toBe(true)
    expect(scene.neighbours.get('b')?.has('a')).toBe(true)
    expect(scene.neighbours.get('d')?.size ?? 0).toBe(0)
  })

  it('descarta enlaces hacia notas que ya no están', () => {
    const broken = graphFixture()
    broken.edges.push({ source: 'a', target: 'fantasma' }, { source: 'c', target: 'c' })
    const scene = buildStarScene(broken)
    expect(scene.edges).toHaveLength(3)
  })

  it('los hubs quedan en el corazón de su constelación y las hojas fuera', () => {
    const nodes = [node('nucleo', { kind: 'core', title: 'Núcleo' })]
    for (let i = 0; i < 20; i++) nodes.push(node(`p-${i}`, { kind: 'persona', title: `Persona ${i}` }))
    const edges = [
      ...Array.from({ length: 6 }, (_, i) => ({ source: 'p-0', target: `p-${i + 1}` })),
      { source: 'nucleo', target: 'p-0' },
    ]
    const scene = buildStarScene({ vault_path: 'v', nodes, edges })
    const persona = scene.clusters.find((cluster) => cluster.kind === 'persona')!
    const dist = (id: string) => {
      const star = scene.stars.find((s) => s.id === id)!
      return Math.hypot(star.x - persona.x, star.y - persona.y, star.z - persona.z)
    }
    // p-0 (hub con 7 conexiones) al centro; las sueltas al radio exterior.
    expect(dist('p-0')).toBeLessThan(dist('p-18'))
    expect(dist('p-0')).toBeLessThan(dist('p-19'))
  })

  it('la relajación mantiene cada estrella cerca de su constelación', () => {
    const scene = buildStarScene(graphFixture())
    for (const cluster of scene.clusters) {
      for (const star of scene.stars.filter((s) => s.cluster === cluster.kind)) {
        const distance = Math.hypot(star.x - cluster.x, star.y - cluster.y, star.z - cluster.z)
        expect(distance).toBeLessThan(450)
      }
    }
  })

  it('los hilos cruzan a pares de índices válidos y sin autobucles', () => {
    const scene = buildStarScene(graphFixture())
    expect(scene.edges).toHaveLength(3)
    for (const [a, b] of scene.edges) {
      expect(a).not.toBe(b)
      expect(a).toBeLessThan(scene.stars.length)
      expect(b).toBeLessThan(scene.stars.length)
    }
  })
})

describe('hexToRgb', () => {
  it('traduce hex a floats 0..1', () => {
    expect(hexToRgb('#ffffff')).toEqual([1, 1, 1])
    expect(hexToRgb('#000000')).toEqual([0, 0, 0])
    expect(hexToRgb('#8c72ff')[0]).toBeCloseTo(0x8c / 255, 5)
  })

  it('acepta forma corta y devuelve gris neutro si es basura', () => {
    expect(hexToRgb('#fff')).toEqual([1, 1, 1])
    expect(hexToRgb('no-es-hex')).toEqual([0.62, 0.66, 0.74])
  })
})

describe('cámara y proyección', () => {
  it('projectPoint centra el objetivo alineado con la cámara', () => {
    const vp = mat4Multiply(perspective((50 * Math.PI) / 180, 2, 1, 100), lookAt([0, 0, 10], [0, 0, 0], [0, 1, 0]))
    const center = projectPoint(0, 0, 0, vp, 800, 400)
    expect(center.behind).toBe(false)
    expect(center.x).toBeCloseTo(400, 3)
    expect(center.y).toBeCloseTo(200, 3)
    expect(center.depth).toBeCloseTo(10, 3)
  })

  it('marca detrás de la cámara y desplaza los puntos laterales', () => {
    const vp = mat4Multiply(perspective((50 * Math.PI) / 180, 1, 1, 100), lookAt([0, 0, 10], [0, 0, 0], [0, 1, 0]))
    expect(projectPoint(0, 0, 30, vp, 400, 400).behind).toBe(true)
    const right = projectPoint(5, 0, 0, vp, 400, 400)
    expect(right.behind).toBe(false)
    expect(right.x).toBeGreaterThan(200)
  })

  it('orbitEye rodea al objetivo a la distancia pedida', () => {
    const eye = orbitEye([1, 2, 3], 0, 0, 100)
    expect(eye[0]).toBeCloseTo(1, 6)
    expect(eye[1]).toBeCloseTo(2, 6)
    expect(eye[2]).toBeCloseTo(103, 6)
    const top = orbitEye([0, 0, 0], 0, Math.PI / 2, 50)
    expect(top[1]).toBeCloseTo(50, 6)
  })

  it('fitDistance deja fuera a toda la esfera', () => {
    const fov = (50 * Math.PI) / 180
    const dist = fitDistance(600, fov)
    expect(dist).toBeGreaterThan(600 / Math.sin(fov / 2))
  })
})
