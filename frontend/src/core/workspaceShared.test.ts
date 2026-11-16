import { describe, expect, it } from 'vitest'
import { estimateThreadTokens, formatUserError, normalizePermission, readThreadScroll, resolveChatProvider, shouldPreferCentralita, stripThinkMarkup, writeThreadScroll } from './workspaceShared'

describe('workspace permissions', () => {
  it('normalizes unknown modes to ask', () => {
    expect(normalizePermission('nope')).toBe('ask')
    expect(normalizePermission('project')).toBe('project')
  })
})

describe('thread token estimate', () => {
  it('does not count a whole Pensó dump toward context', () => {
    const dump = 'x'.repeat(20000)
    const full = estimateThreadTokens([{ role: 'tool', content: dump }])
    const thought = estimateThreadTokens([{ role: 'tool', content: dump, tool_name: 'thought', tool_title: 'Pensó' }])
    expect(thought).toBeLessThan(full / 5)
  })
})

describe('chat provider and errors', () => {
  it('capitalizes Spanish errors', () => {
    expect(formatUserError('no se encontró el modelo GGUF')).toBe('No se encontró el modelo GGUF')
    expect(formatUserError(new Error('Error: no se encontró el modelo GGUF'))).toBe('No se encontró el modelo GGUF')
  })

  it('prefers Centralita when configured and no local GGUF is loaded', () => {
    const state = {
      active_provider: 'estarus',
      centralita_configured: true,
      estarus_running: false,
      active_model: 'qwen3-spark',
      estarus_models: [{ key: 'C:\\\\models\\\\foo.gguf' }],
    }
    expect(shouldPreferCentralita(state)).toBe(true)
    expect(resolveChatProvider(state)).toBe('centralita')
  })

  it('keeps Estarus when a GGUF is already running', () => {
    const state = {
      active_provider: 'estarus',
      centralita_configured: true,
      estarus_running: true,
      active_model: 'C:\\\\models\\\\foo.gguf',
      estarus_models: [{ key: 'C:\\\\models\\\\foo.gguf' }],
    }
    expect(resolveChatProvider(state)).toBe('estarus')
  })
})

describe('think markup', () => {
  it('strips think markup', () => {
    expect(stripThinkMarkup('plan </think>\n\nHola')).toBe('plan \n\nHola')
  })
})

describe('thread scroll memory', () => {
  it('remembers per-chat position', () => {
    const store: Record<string, string> = {}
    const memory = {
      getItem: (key: string) => store[key] ?? null,
      setItem: (key: string, value: string) => { store[key] = value },
      removeItem: (key: string) => { delete store[key] },
    }
    const prev = globalThis.localStorage
    Object.defineProperty(globalThis, 'localStorage', { configurable: true, value: memory })
    try {
      writeThreadScroll('chat-a', { top: 1200, stick: false, height: 4000 })
      writeThreadScroll('chat-b', { top: 0, stick: true, height: 800 })
      expect(readThreadScroll('chat-a')?.top).toBe(1200)
      expect(readThreadScroll('chat-a')?.stick).toBe(false)
      expect(readThreadScroll('chat-b')?.stick).toBe(true)
      expect(readThreadScroll('missing')).toBeNull()
    } finally {
      Object.defineProperty(globalThis, 'localStorage', { configurable: true, value: prev })
    }
  })
})
