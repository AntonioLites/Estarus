export type SidebarFavorite = {
  id: string
  label: string
  kind: 'project' | 'page'
  page?: string
}

const KEY = 'estarus_sidebar_favorites'

const PAGE_TOOL_IDS: Record<string, { id: string; label: string }> = {
  leads: { id: 'tool-leads', label: 'Mapa de leads' },
  video: { id: 'tool-video', label: 'Estudio de vídeo' },
  monitor: { id: 'tool-monitor', label: 'Mesa de Pruebas' },
  bench: { id: 'tool-monitor', label: 'Mesa de Pruebas' },
  empleo: { id: 'tool-empleo', label: 'Empleo' },
  usage: { id: 'tool-usage', label: 'Uso' },
}

function migrateFavorite(item: SidebarFavorite): SidebarFavorite | null {
  if (!item?.id || !item?.label) return null
  if (item.kind === 'project') return item
  if (item.kind !== 'page' || !item.page) return null
  const meta = PAGE_TOOL_IDS[item.page]
  if (!meta) return null
  return {
    id: meta.id,
    label: meta.label,
    kind: 'page',
    page: item.page === 'bench' ? 'monitor' : item.page,
  }
}

export function readFavorites(): SidebarFavorite[] {
  try {
    const raw = localStorage.getItem(KEY)
    if (!raw) return []
    const parsed = JSON.parse(raw) as SidebarFavorite[]
    if (!Array.isArray(parsed)) return []
    const seen = new Set<string>()
    const next: SidebarFavorite[] = []
    let changed = false
    for (const item of parsed) {
      const migrated = migrateFavorite(item)
      if (!migrated) {
        changed = true
        continue
      }
      if (seen.has(migrated.id)) {
        changed = true
        continue
      }
      if (migrated.id !== item.id || migrated.page !== item.page || migrated.label !== item.label) {
        changed = true
      }
      seen.add(migrated.id)
      next.push(migrated)
    }
    if (changed) saveFavorites(next)
    return next
  } catch {
    return []
  }
}

export function saveFavorites(items: SidebarFavorite[]) {
  localStorage.setItem(KEY, JSON.stringify(items.slice(0, 24)))
}

export function isFavorite(id: string) {
  return readFavorites().some((item) => item.id === id)
}

export function toggleFavorite(item: SidebarFavorite): SidebarFavorite[] {
  const normalized = migrateFavorite(item) || item
  const current = readFavorites()
  const exists = current.some((entry) => entry.id === normalized.id)
  const next = exists ? current.filter((entry) => entry.id !== normalized.id) : [normalized, ...current]
  saveFavorites(next)
  window.dispatchEvent(new Event('estarus-favorites'))
  return next
}
