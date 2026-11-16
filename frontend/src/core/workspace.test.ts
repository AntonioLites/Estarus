import { describe, expect, it } from 'vitest'
import { forgetChatViewState, readChatViewState, saveChatViewState } from './workspace'

/** Vitest corre en node: prestamos un localStorage de juguete para la prueba. */
function conMemoria(prueba: () => void): void {
  const store: Record<string, string> = {}
  const memory = {
    getItem: (key: string) => store[key] ?? null,
    setItem: (key: string, value: string) => { store[key] = value },
    removeItem: (key: string) => { delete store[key] },
  }
  const prev = globalThis.localStorage
  Object.defineProperty(globalThis, 'localStorage', { configurable: true, value: memory })
  try {
    prueba()
  } finally {
    Object.defineProperty(globalThis, 'localStorage', { configurable: true, value: prev })
  }
}

/** El explorador recuerda la carpeta y el archivo abierto de cada chat. */
describe('vista de archivos por chat', () => {
  it('no inventa nada cuando no hay recuerdo', () => {
    conMemoria(() => {
      expect(readChatViewState('session-a')).toBeNull()
    })
  })

  it('guarda y devuelve carpeta y archivo', () => {
    conMemoria(() => {
      saveChatViewState('session-a', { folder: 'C:/proyecto', file: 'C:/proyecto/index.html' })
      expect(readChatViewState('session-a')).toEqual({ folder: 'C:/proyecto', file: 'C:/proyecto/index.html' })
    })
  })

  it('cada chat guarda el suyo sin pisar a los demás', () => {
    conMemoria(() => {
      saveChatViewState('session-a', { folder: 'C:/uno', file: '' })
      saveChatViewState('session-b', { folder: 'C:/dos', file: '' })
      expect(readChatViewState('session-a')?.folder).toBe('C:/uno')
      expect(readChatViewState('session-b')?.folder).toBe('C:/dos')
    })
  })

  it('al borrar el chat se borra también su recuerdo', () => {
    conMemoria(() => {
      saveChatViewState('session-a', { folder: 'C:/uno', file: '' })
      saveChatViewState('session-b', { folder: 'C:/dos', file: '' })
      forgetChatViewState('session-a')
      expect(readChatViewState('session-a')).toBeNull()
      expect(readChatViewState('session-b')?.folder).toBe('C:/dos')
    })
  })

  it('un almacenamiento corrupto no rompe nada', () => {
    conMemoria(() => {
      localStorage.setItem('estarus_ws_vista_por_chat', '{esto no es json')
      expect(readChatViewState('session-a')).toBeNull()
      saveChatViewState('session-a', { folder: 'C:/uno', file: '' })
      expect(readChatViewState('session-a')?.folder).toBe('C:/uno')
    })
  })

  it('no crece sin límite', () => {
    conMemoria(() => {
      for (let i = 0; i < 240; i++) saveChatViewState(`session-${i}`, { folder: `/c/${i}`, file: '' })
      const map = JSON.parse(localStorage.getItem('estarus_ws_vista_por_chat') || '{}') as Record<string, unknown>
      expect(Object.keys(map).length).toBeLessThanOrEqual(200)
      expect(readChatViewState('session-239')?.folder).toBe('/c/239')
    })
  })
})
