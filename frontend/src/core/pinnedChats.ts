const KEY = 'estarus_pinned_chats'

export function readPinnedChatIds(): string[] {
  try {
    const raw = localStorage.getItem(KEY)
    if (!raw) return []
    const parsed = JSON.parse(raw) as unknown
    if (!Array.isArray(parsed)) return []
    return parsed.filter((item): item is string => typeof item === 'string' && item.trim().length > 0).slice(0, 40)
  } catch {
    return []
  }
}

export function savePinnedChatIds(ids: string[]) {
  const unique = [...new Set(ids.map((id) => id.trim()).filter(Boolean))].slice(0, 40)
  localStorage.setItem(KEY, JSON.stringify(unique))
  window.dispatchEvent(new Event('estarus-pinned-chats'))
}

export function isPinnedChat(id: string) {
  return readPinnedChatIds().includes(id.trim())
}

export function togglePinnedChat(id: string): string[] {
  // La clave recortada: el almacén guarda versiones recortaes (save) y,
  // si no, un id con espacios nun es aparentaría col almacenáo.
  const key = id.trim()
  const current = readPinnedChatIds()
  if (!key) return current
  const next = current.includes(key) ? current.filter((item) => item !== key) : [key, ...current]
  savePinnedChatIds(next)
  return next
}
