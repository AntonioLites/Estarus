import { useEffect, useMemo, useRef, useState } from 'react'
import { FilePlus2, Search } from 'lucide-react'
import { fuzzyRank } from '../core/fuzzy'
import { normalizeNoteTitle } from '../core/wikilinks'
import { colorForKind } from '../views/libraryShared'

/**
 * Quick switcher al estilo Obsidian: se abre con Ctrl+O (o el botón «⌘ Ir a
 * nota»), ordenación difusa por título y carpeta, y si nada casa ofrece
 * «Crear «…»» — la puerta de entrada de la red: escribir una idea nueva y
 * nacer conectada.
 */
export type QuickSwitcherNode = { id: string; title: string; folder?: string; kind?: string; modified?: string; aliases?: string[] }

export default function QuickSwitcher({
  open,
  nodes,
  onClose,
  onPick,
  onCreate,
}: {
  open: boolean
  nodes: QuickSwitcherNode[]
  onClose: () => void
  onPick: (node: QuickSwitcherNode) => void
  onCreate?: (title: string) => void
}) {
  const [query, setQuery] = useState('')
  const [cursor, setCursor] = useState(0)
  const inputRef = useRef<HTMLInputElement | null>(null)

  useEffect(() => {
    if (!open) return
    setQuery('')
    setCursor(0)
    const raf = requestAnimationFrame(() => inputRef.current?.focus())
    return () => cancelAnimationFrame(raf)
  }, [open])

  const ranked = useMemo(
    () => (query.trim() ? fuzzyRank(query, nodes, (node) => `${node.title} ${node.folder || ''} ${(node.aliases || []).join(' ')}`) : []),
    [query, nodes],
  )
  // Sin consulta todavía, el switcher de Obsidian no deja la lista vacía:
  // enseña las últimas notas tocadas para saltar de un cerro.
  const items = useMemo(() => {
    if (query.trim()) return ranked.slice(0, 9)
    return [...nodes]
      .sort((a, b) => (b.modified || '').localeCompare(a.modified || ''))
      .slice(0, 9)
  }, [query, nodes, ranked])
  const wanted = normalizeNoteTitle(query)
  const hasExact = wanted !== '' && nodes.some((node) => normalizeNoteTitle(node.title) === wanted
    || (node.aliases || []).some((alias) => normalizeNoteTitle(alias) === wanted))
  const showCreate = Boolean(onCreate) && wanted !== '' && !hasExact
  const total = items.length + (showCreate ? 1 : 0)

  const pickAt = (index: number) => {
    if (index < items.length) onPick(items[index])
    else if (showCreate) onCreate?.(query.trim())
  }

  if (!open) return null
  return (
    <div
      className="ks-overlay"
      role="dialog"
      aria-label="Ir a una nota"
      onMouseDown={(event) => { if (event.target === event.currentTarget) onClose() }}
    >
      <div className="ks-card">
        <div className="ks-input">
          <Search size={15} />
          <input
            ref={inputRef}
            value={query}
            placeholder="Ir a una nota, o escribe el nombre de una nueva…"
            onChange={(event) => { setQuery(event.target.value); setCursor(0) }}
            onKeyDown={(event) => {
              if (event.key === 'ArrowDown') { event.preventDefault(); if (total) setCursor((cursor + 1) % total) }
              else if (event.key === 'ArrowUp') { event.preventDefault(); if (total) setCursor((cursor + total - 1) % total) }
              else if (event.key === 'Enter') { event.preventDefault(); if (total) pickAt(cursor) }
              else if (event.key === 'Escape') { event.preventDefault(); onClose() }
            }}
          />
          <kbd>Esc</kbd>
        </div>
        <div className="ks-list">
          {items.map((node, index) => (
            <button
              key={node.id}
              className={`ks-item ${index === cursor ? 'cur' : ''}`}
              onMouseEnter={() => setCursor(index)}
              onClick={() => pickAt(index)}
            >
              <i style={{ background: colorForKind(node.kind || 'nota'), boxShadow: `0 0 8px ${colorForKind(node.kind || 'nota')}` }} />
              <span className="ks-title">{node.title}</span>
              <small>{node.folder && node.folder !== '.' ? node.folder : 'raíz'}</small>
            </button>
          ))}
          {showCreate && (
            <button
              className={`ks-item ks-create ${cursor === items.length ? 'cur' : ''}`}
              onMouseEnter={() => setCursor(items.length)}
              onClick={() => onCreate?.(query.trim())}
            >
              <FilePlus2 size={14} />
              <span className="ks-title">Crear «{query.trim()}»</span>
              <small>nota nueva</small>
            </button>
          )}
          {!total && <div className="ks-empty">Nada por aquí todavía — el primer enlace nace de una nota.</div>}
        </div>
        <div className="ks-hint"><kbd>↑</kbd><kbd>↓</kbd> elegir · <kbd>↵</kbd> abrir · escribes algo sin casa → crear</div>
      </div>
    </div>
  )
}
