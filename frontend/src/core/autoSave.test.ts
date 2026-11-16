import { describe, expect, it } from 'vitest'
import { AUTO_SAVE_IDLE_MS, shouldAutoSave } from './autoSave'

const base = {
  editing: true,
  saving: false,
  msSinceChange: AUTO_SAVE_IDLE_MS + 1000,
  msSinceSave: AUTO_SAVE_IDLE_MS + 9000,
  idleMs: AUTO_SAVE_IDLE_MS,
}

describe('shouldAutoSave — la pausa que guarda sola', () => {
  it('too a punto: guarda', () => {
    expect(shouldAutoSave(base)).toBe(true)
  })
  it('cola editor zarrado, no', () => {
    expect(shouldAutoSave({ ...base, editing: false })).toBe(false)
  })
  it('con un guardado en curso, no (nun se pisa)', () => {
    expect(shouldAutoSave({ ...base, saving: true })).toBe(false)
  })
  it('sin teclas nesta sesión de edición, no', () => {
    expect(shouldAutoSave({ ...base, msSinceChange: -1 })).toBe(false)
  })
  it('con menos pausa que l umbral, no', () => {
    expect(shouldAutoSave({ ...base, msSinceChange: AUTO_SAVE_IDLE_MS - 1 })).toBe(false)
  })
  it('xusto nel umbral, ya sí', () => {
    expect(shouldAutoSave({ ...base, msSinceChange: AUTO_SAVE_IDLE_MS })).toBe(true)
  })
  it('si lo guardao es más nuevo que la pantalla, no', () => {
    expect(shouldAutoSave({ ...base, msSinceSave: 0 })).toBe(false)
  })
})
