/**
 * Modo del contenido de la Biblioteca. La página es UNA: cabecera, barra de
 * vistas y subbarra nunca cambian de sitio — solo el centro (lista, mapa 2D o
 * constelación 3D). La preferencia sobrevive a los reinicios.
 */

const STORAGE_KEY = 'estarus_library_view'

export type LibraryViewMode = 'list' | 'map' | 'constellation'

export function readLibraryView(): LibraryViewMode {
  const stored = localStorage.getItem(STORAGE_KEY)
  if (stored === 'map' || stored === 'constellation') return stored
  // Modelo antiguo: «stellar» era la vista a pantalla completa; quien la
  // prefirió aterriza en la constelación embebida.
  if (stored === 'stellar') return 'constellation'
  return 'list'
}

export function saveLibraryView(mode: LibraryViewMode): void {
  if (mode === 'list') localStorage.removeItem(STORAGE_KEY)
  else localStorage.setItem(STORAGE_KEY, mode)
}
