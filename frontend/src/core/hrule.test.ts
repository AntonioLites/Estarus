import { describe, expect, it } from 'vitest'

import { isHorizontalRule } from './hrule'

describe('isHorizontalRule', () => {
  it('los tres estilos clásicos', () => {
    expect(isHorizontalRule('---')).toBe(true)
    expect(isHorizontalRule('***')).toBe(true)
    expect(isHorizontalRule('___')).toBe(true)
  })

  it('más de tres repeticiones sigue siendo regla', () => {
    expect(isHorizontalRule('-----')).toBe(true)
    expect(isHorizontalRule('*****')).toBe(true)
  })

  it('espacios en blanco y al redol toleraos', () => {
    expect(isHorizontalRule('   ---   ')).toBe(true)
    expect(isHorizontalRule('- - -')).toBe(true)
  })

  it('dos guiones no valen', () => {
    expect(isHorizontalRule('--')).toBe(false)
    expect(isHorizontalRule('**')).toBe(false)
  })

  it('mezclado de signos no es regla', () => {
    expect(isHorizontalRule('- - *')).toBe(false)
    expect(isHorizontalRule('*** aaa')).toBe(false)
    expect(isHorizontalRule('--- testo')).toBe(false)
  })

  it('el vacero nun es regla', () => {
    expect(isHorizontalRule('')).toBe(false)
    expect(isHorizontalRule('    ')).toBe(false)
  })
})
