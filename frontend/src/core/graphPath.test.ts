import { describe, expect, it } from 'vitest'
import { hubOf, neighboursOf, shortestPath } from './graphPath'

const e = (source: string, target: string) => ({ source, target })

describe('neighboursOf', () => {
  it('camina en ambos sentidos, deduplica y se excluye a si mesma', () => {
    const edges = [e('a', 'b'), e('c', 'a'), e('b', 'a'), e('a', 'a')]
    expect(neighboursOf(edges, 'a')).toEqual(['b', 'c'])
  })
})

describe('shortestPath', () => {
  it('devuelve la linha entera con los dos extremos', () => {
    const edges = [e('a', 'b'), e('b', 'c')]
    expect(shortestPath(edges, 'a', 'c')).toEqual(['a', 'b', 'c'])
  })

  it('de ida a si mesma es un solo tramo si la nota existe', () => {
    expect(shortestPath([e('a', 'b')], 'a', 'a')).toEqual(['a'])
  })

  it('sin camino o con notas que no estan en el grafo, null', () => {
    expect(shortestPath([e('a', 'b')], 'a', 'z')).toBeNull()
    expect(shortestPath([e('a', 'b'), e('c', 'd')], 'a', 'c')).toBeNull()
  })

  it('elige el atajo cuando hay dos ways', () => {
    const edges = [e('a', 'x'), e('x', 'b'), e('a', 'b')]
    expect(shortestPath(edges, 'a', 'b')).toEqual(['a', 'b'])
  })
})

describe('hubOf', () => {
  it('saca la nota con mas vecinos', () => {
    const nodes = [{ id: 'a', title: 'Alfa' }, { id: 'b', title: 'Beta' }, { id: 'c', title: 'Gamma' }]
    expect(hubOf(nodes, [e('a', 'b'), e('a', 'c')])).toBe('a')
  })

  it('desata el empate por título, determinista', () => {
    const nodes = [{ id: 'b', title: 'Beto' }, { id: 'a', title: 'Alfa' }]
    // Ambos tien un solo vecino (el outro); gana el nombre mas atrasao... por delante en el abecedar.
    expect(hubOf(nodes, [e('a', 'b')])).toBe('a')
    expect(hubOf([{ id: 'z', title: 'Zoe' }, { id: 'm', title: 'Marco' }], [e('z', 'm')])).toBe('m')
  })

  it('sin aristas no hay centro', () => {
    expect(hubOf([{ id: 'a', title: 'Alfa' }], [])).toBeNull()
    expect(hubOf([], [e('a', 'b')])).toBeNull()
  })
})
