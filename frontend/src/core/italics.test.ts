import { describe, expect, it } from 'vitest'

import { parseItalics } from './italics'

describe('parseItalics', () => {
  it('un par valido devuelve el contenio', () => {
    expect(parseItalics('*cursiva*')).toBe('cursiva')
    expect(parseItalics('*con espacio en blanco*')).toBe('con espacio en blanco')
  })

  it('intrapales: a*b*c hace cursiva el tramo del medio', () => {
    expect(parseItalics('*b*')).toBe('b')
  })

  it('espacios a los cantos nun valen (flanking rules)', () => {
    expect(parseItalics('* con espacius *')).toBeNull()
    expect(parseItalics('*testo *')).toBeNull()
    expect(parseItalics('* testo*')).toBeNull()
  })

  it('la negrita de dos asteriscos nun es cursiva de un', () => {
    expect(parseItalics('**no es cursiva**')).toBeNull()
    expect(parseItalics('***triple***')).toBeNull()
  })

  it('asteriscos dientro del tramo lu invaliden', () => {
    expect(parseItalics('*a*b*')).toBeNull()
  })

  it('ensin par, vacio o salto de llinia, null', () => {
    expect(parseItalics('*abierto')).toBeNull()
    expect(parseItalics('zarrado*')).toBeNull()
    expect(parseItalics('*')).toBeNull()
    expect(parseItalics('')).toBeNull()
    expect(parseItalics('*dos\nllinies*')).toBeNull()
  })
})
