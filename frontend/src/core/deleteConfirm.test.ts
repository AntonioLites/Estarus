import { describe, expect, it } from 'vitest'
import { isDeleteConfirmed, nextPendingDelete } from './deleteConfirm'

describe('nextPendingDelete — armar o confirmar el borrado', () => {
  it('nada armau + toque = arma', () => {
    expect(nextPendingDelete('', 'Alfa')).toBe('Alfa')
  })
  it('ya armau col mesmo título = desarma (es la confirmación)', () => {
    expect(nextPendingDelete('Alfa', 'Alfa')).toBe('')
  })
  it('armau otro título = rearma col nuevo', () => {
    expect(nextPendingDelete('Alfa', 'Beta')).toBe('Beta')
  })
  it('título balío nun arma nada', () => {
    expect(nextPendingDelete('Alfa', '   ')).toBe('')
    expect(nextPendingDelete('', '')).toBe('')
  })
})

describe('isDeleteConfirmed — esti toque mata?', () => {
  it('mesmo título armau: sí', () => {
    expect(isDeleteConfirmed('Alfa', 'Alfa')).toBe(true)
  })
  it('título distinto: no', () => {
    expect(isDeleteConfirmed('Alfa', 'Beta')).toBe(false)
  })
  it('ensin armar o balío: no', () => {
    expect(isDeleteConfirmed('', 'Alfa')).toBe(false)
    expect(isDeleteConfirmed('Alfa', '  ')).toBe(false)
  })
})
