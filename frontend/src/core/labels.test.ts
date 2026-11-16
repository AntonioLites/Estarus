import { describe, expect, it } from 'vitest'
import { applyIconLabels, readIconLabels, saveIconLabels } from './labels'

/** Modo «solo iconos»: el ajuste vive en localStorage y se pinta en <html>. */
function conNavegador(prueba: () => void): void {
  const store: Record<string, string> = {}
  const memory = {
    getItem: (key: string) => store[key] ?? null,
    setItem: (key: string, value: string) => { store[key] = value },
    removeItem: (key: string) => { delete store[key] },
  }
  const doc = { documentElement: { dataset: {} as Record<string, string | undefined> } }
  const prevStorage = globalThis.localStorage
  const prevDocument = globalThis.document
  Object.defineProperty(globalThis, 'localStorage', { configurable: true, value: memory })
  Object.defineProperty(globalThis, 'document', { configurable: true, value: doc })
  try {
    prueba()
  } finally {
    Object.defineProperty(globalThis, 'localStorage', { configurable: true, value: prevStorage })
    Object.defineProperty(globalThis, 'document', { configurable: true, value: prevDocument })
  }
}

describe('modo solo iconos', () => {
  it('por defecto está apagado', () => {
    conNavegador(() => {
      expect(readIconLabels()).toBe(false)
    })
  })

  it('al activarlo marca el atributo que lee el CSS', () => {
    conNavegador(() => {
      saveIconLabels(true)
      expect(document.documentElement.dataset.labels).toBe('icons')
      expect(readIconLabels()).toBe(true)
    })
  })

  it('al desactivarlo quita el atributo y el recuerdo', () => {
    conNavegador(() => {
      saveIconLabels(true)
      saveIconLabels(false)
      expect(document.documentElement.dataset.labels).toBeUndefined()
      expect(readIconLabels()).toBe(false)
      expect(localStorage.getItem('estarus_icon_labels')).toBeNull()
    })
  })

  it('aplicar sin guardar no escribe en el almacén', () => {
    conNavegador(() => {
      applyIconLabels(true)
      expect(document.documentElement.dataset.labels).toBe('icons')
      expect(readIconLabels()).toBe(false)
    })
  })
})
