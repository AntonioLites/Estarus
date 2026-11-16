import { useMemo } from 'react'
import { hubOf, shortestPath, type GraphEdgeLike, type GraphNodeLike } from '../core/graphPath'

/**
 * «Ruta del centro»: enseña por donde cuelga la nota seleccionada del hub
 * del grafo (la nota con mas conexiones), al estilo `Estarus ▸ Núcleos ▸ Esta
 * nota`. Los saltos del camino son botones — pulsar uno te lleva a esa nota
 * — y el ultimo tramo es la nota en uso, que se pinta sin marco. Si la nota
 * es el propio centro, no tiene camino o está isolada, la fila no aparesce:
 * no hay nada que contar.
 */
export function NotePath(props: {
  nodes: GraphNodeLike[]
  edges: GraphEdgeLike[]
  toId: string
  onOpenTitle?: (raw: string) => void
}) {
  const path = useMemo(() => {
    const hub = hubOf(props.nodes, props.edges)
    if (!hub || hub === props.toId) return null
    return shortestPath(props.edges, hub, props.toId)
  }, [props.nodes, props.edges, props.toId])
  if (!path || path.length < 2) return null
  const titleOf = new Map(props.nodes.map((node) => [node.id, node.title]))
  return (
    <div className="kb-path" aria-label="Ruta del centro a la nota">
      <span className="kb-path-label">Ruta del centro</span>
      {path.map((id, index) => {
        const title = titleOf.get(id) || id
        const last = index === path.length - 1
        return (
          <span key={id} className="kb-path-step">
            {index > 0 && <span className="kb-path-arrow">▸</span>}
            {last
              ? <em>{title}</em>
              : <button type="button" title={`Abrir «${title}»`} onClick={() => props.onOpenTitle?.(title)}>{title}</button>}
          </span>
        )
      })}
    </div>
  )
}
