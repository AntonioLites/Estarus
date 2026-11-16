import { describe, expect, it } from 'vitest'

import { parseBlockquote } from './blockquote'

describe('parseBlockquote', () => {
  it('una cuña > sola val', () => {
    expect(parseBlockquote('> primero')).toEqual({ depth: 1, content: 'primero' })
  })

  it('anidamiento con dos puños', () => {
    expect(parseBlockquote('> > nido')).toEqual({ depth: 2, content: 'nido' })
  })

  it('runsin espacio también val', () => {
    expect(parseBlockquote('>>> fondo')).toEqual({ depth: 3, content: 'fondo' })
  })

  it('sangrado inicial permitido', () => {
    expect(parseBlockquote('   > con sangrado')).toEqual({ depth: 1, content: 'con sangrado' })
  })

  it('citu vacio', () => {
    expect(parseBlockquote('>')).toEqual({ depth: 1, content: '' })
  })

  it('no-cita da null', () => {
    expect(parseBlockquote('nota normal')).toBeNull()
    expect(parseBlockquote('- [ ] no es citato')).toBeNull()
    expect(parseBlockquote('')).toBeNull()
  })

  it('recorte de cantos', () => {
    expect(parseBlockquote('>   cantos   ')).toEqual({ depth: 1, content: 'cantos' })
  })
})
