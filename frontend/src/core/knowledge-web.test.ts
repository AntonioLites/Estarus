import { describe, expect, it } from 'vitest'
import type { KnowledgeGraph, KnowledgeNode } from './libraryShared'
import { buildWebLayout } from './knowledge-web'

function node(id: string, kind: string): KnowledgeNode {
  return {
    id,
    title: id,
    path: `${id}.md`,
    folder: kind,
    kind,
    tags: [],
    modified: '2026-01-01T00:00:00Z',
    size: 120,
    preview: id,
  }
}

function graphFixture(): KnowledgeGraph {
  const nodes = [node('nucleo', 'core')]
  for (const kind of ['persona', 'proyecto', 'nota']) {
    for (let i = 0; i < 22; i++) nodes.push(node(`${kind}-${i}`, kind))
  }
  // Un hub claro en persona (enlazado con 6 compañeras) y hojas sueltas.
  const edges: Array<{ source: string; target: string }> = []
  for (let i = 1; i <= 6; i++) edges.push({ source: 'persona-0', target: `persona-${i}` })
  edges.push({ source: 'nucleo', target: 'persona-0' }, { source: 'proyecto-0', target: 'nota-0' })
  return { vault_path: 'C:/vault', nodes, edges }
}

describe('buildWebLayout (mapa 2D organizado)', () => {
  it('es determinista: el mismo grafo da exactamente el mismo mapa', () => {
    const first = buildWebLayout(graphFixture())
    const second = buildWebLayout(graphFixture())
    expect(first.nodes.map((n) => [n.id, Math.round(n.x), Math.round(n.y)])).toEqual(
      second.nodes.map((n) => [n.id, Math.round(n.x), Math.round(n.y)]),
    )
  })

  it('cada estrella vive dentro de la bola de su constelación', () => {
    const layout = buildWebLayout(graphFixture())
    for (const cluster of layout.clusters) {
      if (cluster.radius === 0) continue // núcleo solitario: un único punto
      const limit = cluster.radius * 1.45
      for (const node of layout.nodes.filter((n) => n.cluster === cluster.kind)) {
        const d = Math.hypot(node.x - cluster.x, node.y - cluster.y)
        expect(d).toBeLessThan(limit)
      }
    }
  })

  it('las constelaciones no se pisan: sus centros quedan lejos entre sí', () => {
    const layout = buildWebLayout(graphFixture())
    for (let i = 0; i < layout.clusters.length; i++) {
      for (let j = i + 1; j < layout.clusters.length; j++) {
        const a = layout.clusters[i]
        const b = layout.clusters[j]
        const d = Math.hypot(a.x - b.x, a.y - b.y)
        expect(d).toBeGreaterThan((a.radius + b.radius) * 0.9)
      }
    }
  })

  it('el hub de una constelación queda más al centro que sus hojas', () => {
    const layout = buildWebLayout(graphFixture())
    const persona = layout.clusters.find((c) => c.kind === 'persona')!
    const dist = (id: string) => {
      const node = layout.nodes.find((n) => n.id === id)!
      return Math.hypot(node.x - persona.x, node.y - persona.y)
    }
    // persona-0 es el hub (7 conexiones); sus hojas van al radio exterior.
    expect(dist('persona-0')).toBeLessThan(dist('persona-20'))
    expect(dist('persona-0')).toBeLessThan(dist('persona-21'))
  })

  it('los hilos cruzan a pares de índices válidos y sin autobucles', () => {
    const layout = buildWebLayout(graphFixture())
    expect(layout.edges).toHaveLength(8)
    for (const [a, b] of layout.edges) {
      expect(a).not.toBe(b)
      expect(a).toBeLessThan(layout.nodes.length)
      expect(b).toBeLessThan(layout.nodes.length)
    }
  })
})
