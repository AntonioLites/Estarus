import { describe, expect, it } from 'vitest'
import { normalizeProfile } from './coreProfile'

describe('normalizeProfile', () => {
  it('trata vacío, «red» y desconocidos como modo red', () => {
    expect(normalizeProfile('')).toBe('red')
    expect(normalizeProfile('   ')).toBe('red')
    expect(normalizeProfile('red')).toBe('red')
    expect(normalizeProfile('desconocido')).toBe('red')
    expect(normalizeProfile(undefined)).toBe('red')
    expect(normalizeProfile(null)).toBe('red')
  })

  it('reconoce confianza/trust sin importar mayúsculas o espacios', () => {
    expect(normalizeProfile('confianza')).toBe('confianza')
    expect(normalizeProfile('  Trust  ')).toBe('confianza')
    expect(normalizeProfile('CONFIANZA')).toBe('confianza')
    expect(normalizeProfile('trust')).toBe('confianza')
  })
})
