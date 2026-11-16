import { describe, expect, it } from 'vitest'
import { headingSlug, outlineFor, uniqueHeadingSlug, activeOutlineSlug } from './outline'

describe('outlineFor — índiz de seiciones al estilo Obsidian', () => {
  it('estraye los titulos nel orde con su nivel', () => {
    const entries = outlineFor('# Alfa\n\ntesto\n\n## Beta\n\n### Gamma\n')
    expect(entries.length).toBe(3)
    expect(entries[0]).toEqual({ level: 1, text: 'Alfa', slug: 'alfa' })
    expect(entries[1]).toEqual({ level: 2, text: 'Beta', slug: 'beta' })
    expect(entries[2]).toEqual({ level: 3, text: 'Gamma', slug: 'gamma' })
  })

  it('el frontmatter nun xera seiciones', () => {
    const entries = outlineFor('---\n# nun cuenta\ntipo: nota\n---\n# Sí cuenta\n')
    expect(entries.length).toBe(1)
    expect(entries[0].text).toBe('Sí cuenta')
    expect(entries[0].slug).toBe('sí-cuenta')
  })

  it('los %%escondidos%% cruzan llinies y desapaecen', () => {
    const entries = outlineFor('# Visible\n\n%%\n# Ascondida\n%%\n')
    expect(entries.length).toBe(1)
    expect(entries[0].text).toBe('Visible')
  })

  it('los bloques de codigo ``` nun cunten seiciones', () => {
    const entries = outlineFor('```\n# nun cuenta\n```\n# Sí cuenta\n')
    expect(entries.length).toBe(1)
    expect(entries[0].text).toBe('Sí cuenta')
  })

  it('los bloques cerraos con tildes también despinten el índiz', () => {
    const entries = outlineFor('~~~\n# nun cuenta\n~~~\n# Sí cuenta\n')
    expect(entries.length).toBe(1)
    expect(entries[0].text).toBe('Sí cuenta')
  })

  it('un cerrado abierto con nome de llingua nun desequilibra el índiz', () => {
    const entries = outlineFor('```\n```python\n# nun cuenta\n```\n# Sí cuenta\n')
    expect(entries.length).toBe(1)
    expect(entries[0].text).toBe('Sí cuenta')
  })

  it('un título baliero nun entra, seis # van a la lluna', () => {
    const entries = outlineFor('##   \n# Alfa\n###### seis\n')
    expect(entries.length).toBe(1)
    expect(entries[0].text).toBe('Alfa')
  })

  it('los duplicaos reciben su -1, -2 en el slug', () => {
    const entries = outlineFor('# Alfa\n\n# Alfa\n\n# Alfa\n')
    expect(entries.map((entry) => entry.slug)).toEqual(['alfa', 'alfa-1', 'alfa-2'])
  })

  it('les llinies con saltos de ventana también valen', () => {
    const entries = outlineFor('# Alfa\r\n## Beta\r\n')
    expect(entries.map((entry) => entry.level)).toEqual([1, 2])
  })
})

describe('headingSlug + uniqueHeadingSlug — anclaxes pa les seiciones', () => {
  it('pallabres xuntes con - y puntuación fora', () => {
    expect(headingSlug('  ## Hola   Mundo!!  ')).toBe('hola-mundo')
    expect(headingSlug('')).toBe('')
  })

  it('uniqueHeadingSlug cuenta les repeticiones compartiendo Map', () => {
    const seen = new Map<string, number>()
    expect(uniqueHeadingSlug('Alfa', seen)).toBe('alfa')
    expect(uniqueHeadingSlug('Alfa', seen)).toBe('alfa-1')
    expect(uniqueHeadingSlug('!!!', seen)).toBe('seicion')
    expect(uniqueHeadingSlug('!!!', seen)).toBe('seicion-1')
  })
})

describe('activeOutlineSlug — la que se está lleyendo manda', () => {
  it('llista válida, nada activo', () => {
    expect(activeOutlineSlug([], 400)).toBe('')
  })
  it('enantes de la primera sección, nada activo', () => {
    expect(activeOutlineSlug([{ slug: 'alfa', top: 200 }], 0)).toBe('')
  })
  it('la postrera que pasó la llinia es la activa', () => {
    const entries = [{ slug: 'alfa', top: 50 }, { slug: 'beta', top: 400 }, { slug: 'gamma', top: 800 }]
    expect(activeOutlineSlug(entries, 500)).toBe('beta')
  })
  it('el marxen cunta: lo que asoma xusto entra', () => {
    expect(activeOutlineSlug([{ slug: 'alfa', top: 80 }], 0)).toBe('alfa')
    expect(activeOutlineSlug([{ slug: 'alfa', top: 81 }], 0)).toBe('')
  })
  it('marxen customizado respeutase', () => {
    expect(activeOutlineSlug([{ slug: 'alfa', top: 150 }], 0, 150)).toBe('alfa')
  })
})
