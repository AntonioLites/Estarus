import { describe, expect, it } from 'vitest'
import { DEFAULT_CONN_RAIL_PREFS, readConnRailPrefs, writeConnRailPrefs } from './connRail'

/** Ambiente mínimo: localStorage de memoria y window con EventTarget real. */
function conNavegador(prueba: () => void): void {
  const store: Record<string, string> = {}
  const memory = {
    getItem: (key: string) => store[key] ?? null,
    setItem: (key: string, value: string) => { store[key] = value },
    removeItem: (key: string) => { delete store[key] },
  }
  const prevStorage = globalThis.localStorage
  const prevWindow = globalThis.window
  Object.defineProperty(globalThis, 'localStorage', { configurable: true, value: memory })
  Object.defineProperty(globalThis, 'window', { configurable: true, value: new EventTarget() })
  try {
    prueba()
  } finally {
    Object.defineProperty(globalThis, 'localStorage', { configurable: true, value: prevStorage })
    Object.defineProperty(globalThis, 'window', { configurable: true, value: prevWindow })
  }
}

describe('preferencia del riel de conexiones (punto 75)', () => {
  it('por defecto los dos botones visibles', () => {
    conNavegador(() => {
      expect(readConnRailPrefs()).toEqual(DEFAULT_CONN_RAIL_PREFS)
      expect(DEFAULT_CONN_RAIL_PREFS).toEqual({ spark: true, github: true })
    })
  })

  it('el viaje completo conserva lo pedido', () => {
    conNavegador(() => {
      writeConnRailPrefs({ spark: true, github: false })
      expect(readConnRailPrefs()).toEqual({ spark: true, github: false })
      writeConnRailPrefs({ spark: false, github: false })
      expect(readConnRailPrefs()).toEqual({ spark: false, github: false })
      writeConnRailPrefs({ spark: true, github: true })
      expect(readConnRailPrefs()).toEqual({ spark: true, github: true })
    })
  })

  it('lo no reconocido en el JSON vuelve a visible (fail-open de interfaz)', () => {
    conNavegador(() => {
      localStorage.setItem('estarus_conn_rail', '{"violeta":1}')
      expect(readConnRailPrefs()).toEqual({ spark: true, github: true })
      localStorage.setItem('estarus_conn_rail', 'no es json')
      expect(readConnRailPrefs()).toEqual({ spark: true, github: true })
    })
  })

  it('sin almacenamiento no revienta: la preferencia vive en la sesión', () => {
    const prevStorage = globalThis.localStorage
    Object.defineProperty(globalThis, 'localStorage', {
      configurable: true,
      value: {
        getItem: () => { throw new Error('sin almacenamiento') },
        setItem: () => { throw new Error('sin almacenamiento') },
      },
    })
    try {
      expect(readConnRailPrefs()).toEqual(DEFAULT_CONN_RAIL_PREFS)
      writeConnRailPrefs({ spark: false, github: true })
    } finally {
      Object.defineProperty(globalThis, 'localStorage', { configurable: true, value: prevStorage })
    }
  })

  it('escribir dispara el aviso en vivo que escucha el chat', () => {
    conNavegador(() => {
      const eventos: unknown[] = []
      const oyente = (evento: Event) => eventos.push((evento as CustomEvent).detail)
      ;(globalThis.window as unknown as EventTarget).addEventListener('estarus-conn-rail-change', oyente)
      writeConnRailPrefs({ spark: false, github: true })
      expect(eventos).toEqual([{ spark: false, github: true }])
    })
  })
})
