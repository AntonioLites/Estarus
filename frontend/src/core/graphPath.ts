/**
 * Caminos por el grafo de la Biblioteca: quien cuelga de quien y por donde.
 * Todo purito y probao en graphPath.test.ts — los mismos `edges` que saca
 * `GetKnowledgeGraph` (source -> target por wikilink) valen tal cual.
 */

export type GraphNodeLike = { id: string; title: string }
export type GraphEdgeLike = { source: string; target: string }

/** Vecinos SIN direcion (un wikilink vale en ambos sentidos), deduplaos y sin el propio. */
export function neighboursOf(edges: GraphEdgeLike[], id: string): string[] {
  const out: string[] = []
  for (const edge of edges) {
    if (edge.source === edge.target) continue
    const other = edge.source === id ? edge.target : edge.target === id ? edge.source : ''
    if (other && other !== id && !out.includes(other)) out.push(other)
  }
  return out
}

/**
 * Camino mas corto entre dos notas por ensanche (BFS). Devuelve la lista de
 * ids CON los dos extremos, o null si no hay camino o alguno no existe.
 * De ida a si mesma devuelve [from] si la nota esta en el grafo.
 */
export function shortestPath(edges: GraphEdgeLike[], from: string, to: string): string[] | null {
  if (!from || !to) return null
  const known = new Set<string>()
  for (const edge of edges) {
    known.add(edge.source)
    known.add(edge.target)
  }
  if (!known.has(from) || !known.has(to)) return null
  if (from === to) return [from]
  const came = new Map<string, string>()
  const queue: string[] = [from]
  const seen = new Set<string>([from])
  while (queue.length > 0) {
    const current = queue.shift() as string
    for (const next of neighboursOf(edges, current)) {
      if (seen.has(next)) continue
      seen.add(next)
      came.set(next, current)
      if (next === to) {
        const path: string[] = [to]
        let walk = current
        while (walk !== from) {
          path.unshift(walk)
          const prev = came.get(walk)
          if (prev === undefined) return null
          walk = prev
        }
        path.unshift(from)
        return path
      }
      queue.push(next)
    }
  }
  return null
}

/**
 * El centro del grafo: la nota con mas vecinos (sin contar el doble bide
 * de un mismo enlace). Empate a título alphabetico pa que sea determinista.
 * Sin nodos o sin ninguna arista valida, no hay centro: null.
 */
export function hubOf(nodes: GraphNodeLike[], edges: GraphEdgeLike[]): string | null {
  if (nodes.length === 0) return null
  let best: string | null = null
  let bestDegree = 0
  let bestTitle = ''
  for (const node of nodes) {
    const degree = neighboursOf(edges, node.id).length
    if (degree === 0) continue
    const better = degree > bestDegree
      || (degree === bestDegree && bestTitle !== '' && node.title.localeCompare(bestTitle) < 0)
    if (better) {
      best = node.id
      bestDegree = degree
      bestTitle = node.title
    }
  }
  return best
}
