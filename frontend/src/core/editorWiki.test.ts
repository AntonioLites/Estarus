import { describe, expect, it } from 'vitest'
import { applyTagInsert, applyWikiInsert, insertAtCaret, suggestTagInsert, suggestWikiInsert } from './editorWiki'

const TITLES = ['Biblioteca de conocimiento', 'nanomachine1', 'Nota de prueba', 'Spark', 'Ideas de Spark']

describe('suggestWikiInsert — el `[[` abierto llama a la red', () => {
  it('sin corchete abierto no hay sugerencia', () => {
    const value = 'Escribo tranquilo y ya está.'
    expect(suggestWikiInsert(value, value.length, TITLES)).toBe(null)
  })

  it('con `[[` al final propone todes las notas', () => {
    const value = 'Hoy conecto con [['
    const state = suggestWikiInsert(value, value.length, TITLES)
    expect(state).not.toBeNull()
    expect(state?.query).toBe('')
    expect(state?.from).toBe(16)
    expect(state?.items.length).toBe(TITLES.length)
    expect(state?.items[0].title).toBe('Biblioteca de conocimiento')
  })

  it('la consulta filtra por busqueda difusa y respeta el limite', () => {
    const value = 'Ver [[spar'
    const state = suggestWikiInsert(value, value.length, TITLES, 1)
    expect(state?.items.length).toBe(1)
    expect(state?.items[0].title).toBe('Spark')
  })

  it('un salto de linea dentro del corchete lo descarta', () => {
    expect(suggestWikiInsert('[[Spark\ny sigo escribiendo aqui', 27, TITLES)).toBe(null)
    expect(suggestWikiInsert('ya está [[Spark]] y sigo', 24, TITLES)).toBe(null)
  })

  it('el cursor manda: gana el ultimo corchete abierto', () => {
    const value = 'A [[B]] y [[Na'
    const state = suggestWikiInsert(value, value.length, TITLES)
    expect(state).not.toBeNull()
    expect(state?.query).toBe('Na')
    expect(state?.from).toBe(10)
  })

  it('titulos en blanco nunca se ofrecen', () => {
    expect(suggestWikiInsert('[[', 2, ['  ', 'Nota'])).not.toBeNull()
    expect(suggestWikiInsert('[[', 2, ['  '])).toBe(null)
  })
})

describe('applyWikiInsert — cerrar el enlace sin perder lo escrito', () => {
  it('sustituye la consulta por el titulo completo', () => {
    const value = 'Hoy conecto con [[spar'
    const done = applyWikiInsert(value, value.length, 16, 'Spark')
    expect(done.value).toBe('Hoy conecto con [[Spark]]')
    expect(done.caret).toBe(25)
  })

  it('conserva lo que viniera despues del cursor', () => {
    const done = applyWikiInsert('ver [[sp para siempre', 8, 4, 'Spark')
    expect(done.value).toBe('ver [[Spark]] para siempre')
    expect(done.caret).toBe(13)
  })

  it('cursor por detras del final no descuadra nada', () => {
    const done = applyWikiInsert('[[sp', 99, 0, 'Spark')
    expect(done.value).toBe('[[Spark]]')
    expect(done.caret).toBe(9)
  })
})

const TAGS = ['ia', 'asistente', 'estarus', 'sistema', 'video-studio']

describe('suggestTagInsert — la almohadilla llama a las etiquetas', () => {
  it('sin almohadilla abierta no hay sugerencia', () => {
    expect(suggestTagInsert('texto suelto', 12, TAGS)).toBe(null)
  })

  it('# al arranque de linia propose todas las conoidas', () => {
    const state = suggestTagInsert('#', 1, TAGS)
    expect(state?.kind).toBe('tag')
    expect(state?.query).toBe('')
    expect(state?.from).toBe(0)
    expect(state?.items.length).toBe(TAGS.length)
  })

  it('la consulta filtra por busqueda difusa y respeta el limite', () => {
    const state = suggestTagInsert('etiqueta #sis', 14, TAGS, 1)
    expect(state?.items.length).toBe(1)
    expect(state?.items[0].title).toBe('sistema')
  })

  it('la almohadilla en mitad de palabra o despues de numero no cuenta', () => {
    expect(suggestTagInsert('foo#ia', 6, TAGS)).toBe(null)
    expect(suggestTagInsert('#1ia', 4, TAGS)).toBe(null)
  })

  it('un hashtag ya completo no persigue nada nuevo', () => {
    // el cursor NO está detrás de la parte escribía: la linea ya cerró su etiqueta
    expect(suggestTagInsert('#ia y mas texto', 15, TAGS)).toBe(null)
  })

  it('deduplica las etiquetas repetias', () => {
    const state = suggestTagInsert('#', 1, ['ia', ' ia ', 'ia', 'sistema'])
    expect(state?.items.length).toBe(2)
  })

  it('con la almohadilla al principio, tras salto o tras astérisque: vale', () => {
    expect(suggestTagInsert('bla bla\n#vis', 12, TAGS)?.from).toBe(8)
    expect(suggestTagInsert('#', 1, TAGS)?.from).toBe(0)
  })
})

describe('applyTagInsert — cerrar la etiqueta sin perder lo escrito', () => {
  it('sustituye la consulta por la etiqueta completa', () => {
    const done = applyTagInsert('clasi #sis', 10, 6, 'sistema')
    expect(done.value).toBe('clasi #sistema')
    expect(done.caret).toBe(14)
  })

  it('conserva lo que viniera despues del cursor', () => {
    const done = applyTagInsert('#io resto', 3, 0, 'ia')
    expect(done.value).toBe('#ia resto')
    expect(done.caret).toBe(3)
  })

  it('si la etiquea trayía almohadillas de sobra, las limpia', () => {
    const done = applyTagInsert('#', 1, 0, '##ia')
    expect(done.value).toBe('#ia')
  })
})

describe('suggestWikiInsert — las aliases abren la llista', () => {
  const CANDS = ['Estarus', 'MapaLeads', { title: 'Hermes', aliases: ['Mercurio', 'El Correc'] }]
  it('la consulta que solo casa cola alias ofrez el título de la nota', () => {
    const state = suggestWikiInsert('Veig a [[Mercur', 15, CANDS)
    expect(state?.kind).toBe('link')
    expect(state?.items[0]?.title).toBe('Hermes')
    expect(state?.from).toBe(7)
  })
  it('sigue funcionando con títulos pelaos (retrocompatibilidá)', () => {
    const state = suggestWikiInsert('Veig a [[Mapa', 13, ['Estarus', 'MapaLeads'])
    expect(state?.items[0]?.title).toBe('MapaLeads')
  })
  it('nada casa, nada autocompletau', () => {
    expect(suggestWikiInsert('[[zzzz', 6, CANDS)).toBeNull()
  })
})

describe('insertAtCaret — la mañana «Insert current date», a parte de la pintura', () => {
  it('inserta el trozo na posición del cursor y deja lu detrás', () => {
    const out = insertAtCaret('abano', 1, 1, 'r')
    expect(out.value).toBe('arbano')
    expect(out.caret).toBe(2)
  })
  it('pinta la seleición escoyida', () => {
    const out = insertAtCaret('abcbab', 2, 4, 'X')
    expect(out.value).toBe('abXab')
    expect(out.caret).toBe(3)
  })
  it('fuera de llende recorta sin romper nada', () => {
    expect(insertAtCaret('abc', 9, 9, '!').value).toBe('abc!')
    expect(insertAtCaret('abc', -5, -5, 'Z').value).toBe('Zabc')
  })
  it('seleición de revies se colapsa, nun muerde testo', () => {
    const out = insertAtCaret('abcde', 4, 1, 'X')
    expect(out.value).toBe('abcdXe')
    expect(out.value.replace('X', '')).toBe('abcde')
    expect(out.caret).toBe(5)
  })
  it('NaN se toma por cero', () => {
    const out = insertAtCaret('abc', NaN, NaN, 'Z')
    expect(out.value).toBe('Zabc')
    expect(out.caret).toBe(1)
  })
})
