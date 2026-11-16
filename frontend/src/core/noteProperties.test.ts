import { describe, expect, it } from 'vitest'
import { parseNoteProperties } from './noteProperties'

describe('parseNoteProperties — propiedaes del frontmatter en chips', () => {
  it('les claves planes valen nel so orde', () => {
    const props = parseNoteProperties('---\ntipo: ia\nestado: planificado\n---\n')
    expect(props.length).toBe(2)
    expect(props[0]).toEqual({ key: 'tipo', value: 'ia', list: ['ia'] })
    expect(props[1].key).toBe('estado')
  })

  it('les llistes [a, b] quédense xuntes y separtaes', () => {
    const props = parseNoteProperties('---\ntags: [ia, asistente]\n---\n')
    expect(props[0].list).toEqual(['ia', 'asistente'])
    expect(props[0].value).toBe('ia, asistente')
  })

  it('les comines desencuentran dambes', () => {
    const props = parseNoteProperties('---\nautor: "María"\nos: \x27Linux\x27\n---\n')
    expect(props[0].value).toBe('María')
    expect(props[1].value).toBe('Linux')
  })

  it('comentarios, baleros y llinies ensin colon nun cuenten', () => {
    const props = parseNoteProperties('---\n# comentario\n\nsin colon\ntipo: ia\n---\n')
    expect(props.length).toBe(1)
    expect(props[0].key).toBe('tipo')
  })

  it('el YAML anidau (indentau) skipase', () => {
    const props = parseNoteProperties('---\nllocal:\n  es: castellano\ntipo: ia\n---\n')
    expect(props.map((entry) => entry.key)).toEqual(['tipo'])
  })

  it('ensin delimitadores, nun hay propiedaes', () => {
    expect(parseNoteProperties('tipo: ia')).toEqual([])
    expect(parseNoteProperties('')).toEqual([])
  })

  it('clave duplicada: la primera manda', () => {
    const props = parseNoteProperties('---\ntipo: ia\ntipo: otro\n---\n')
    expect(props.length).toBe(1)
    expect(props[0].value).toBe('ia')
  })

  it('les llinies con saltos de ventana también valen', () => {
    const props = parseNoteProperties('---\r\ntipo: ia\r\n---')
    expect(props.length).toBe(1)
  })

  it('llista vacía y valor baliero: chip col nome solo', () => {
    const props = parseNoteProperties('---\ntags: [ ]\nestado:\n---\n')
    expect(props[0]).toEqual({ key: 'tags', value: '', list: [] })
    expect(props[1]).toEqual({ key: 'estado', value: '', list: [] })
  })
})
