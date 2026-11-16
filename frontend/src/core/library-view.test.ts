import { describe, expect, it } from 'vitest'
import { readLibraryView, saveLibraryView } from './library-view'

/** Vista de la Biblioteca: por defecto la Constelación; la clásica se recuerda. */
function conNavegador(prueba: () => void): void {
  const store: Record<string, string> = {}
  const memory = {
    getItem: (key: string) => store[key] ?? null,
    setItem: (key: string, value: string) => { store[key] = value },
    removeItem: (key: string) => { delete store[key] },
  }
  const prevStorage = globalThis.localStorage
  Object.defineProperty(globalThis, 'localStorage', { configurable: true, value: memory })
  try {
    prueba()
  } finally {
    Object.defineProperty(globalThis, 'localStorage', { configurable: true, value: prevStorage })
  }
}

describe('vista de la Biblioteca', () => {
  it('por defecto manda la Lista', () => {
    conNavegador(() => {
      expect(readLibraryView()).toBe('list')
    })
  })

  it('recuerda el mapa y la constelación, y vuelve a la lista', () => {
    conNavegador(() => {
      saveLibraryView('map')
      expect(readLibraryView()).toBe('map')
      saveLibraryView('constellation')
      expect(readLibraryView()).toBe('constellation')
      saveLibraryView('list')
      expect(readLibraryView()).toBe('list')
    })
  })

  it('la preferencia antigua «stellar» migra a la constelación embebida', () => {
    conNavegador(() => {
      globalThis.localStorage.setItem('estarus_library_view', 'stellar')
      expect(readLibraryView()).toBe('constellation')
    })
  })

  it('volver a la Lista limpia el almacenamiento (por defecto limpio)', () => {
    conNavegador(() => {
      saveLibraryView('constellation')
      saveLibraryView('list')
      expect(globalThis.localStorage.getItem('estarus_library_view')).toBeNull()
    })
  })
})
