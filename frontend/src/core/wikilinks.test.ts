import { describe, expect, it } from 'vitest'
import {
  ghostTargets,
  matchEmbedLine,
  linkNeighbours,
  normalizeNoteTitle,
  noteMetrics,
  orphanIDs,
  parseWikiLinks,
  matchesAnyName,
  tagCounts,
  resolveWikiTarget,
  splitFrontmatter,
  stripHiddenComments,
  titleFromGhost,
  wikiLinkFor,
  sortKnowledgeNodes,
  invalidNoteNameReason,
  folderStats,
  clipboardPathFor,
  headingLinkFor,
  mentionNodesFor,
  unlinkedMentions,
  pickRandomIndex,
  nextTagSearch,
} from './wikilinks'

type Node = { id: string; title: string; preview?: string; folder?: string }
const nodes: Node[] = [
  { id: 'a', title: 'Alfa', preview: 'nada por aquí' },
  { id: 'b', title: 'Beta', preview: 'habla de Alfa y sus cosas' },
  { id: 'c', title: 'Gamma', preview: 'solo gamma' },
]

describe('normalizeNoteTitle', () => {
  it('recorta, baja y quita el punto md', () => {
    expect(normalizeNoteTitle('  Alfa.MD ')).toBe('alfa')
    expect(normalizeNoteTitle('ALFA')).toBe(normalizeNoteTitle('Alfa'))
    expect(normalizeNoteTitle('Nota con Espacios')).toBe('nota con espacios')
  })
})

describe('parseWikiLinks', () => {
  it('saca destinos simples, con alias y ancla, sin duplicados', () => {
    const links = parseWikiLinks('uno [[Alfa]] dos [[Beta Gamma|el alias]] tres [[Alfa#sección]] y [[Alfa]]')
    expect(links.map((link) => link.raw.trim().toLowerCase())).toEqual(['alfa', 'beta gamma'])
    expect(links[1].display).toBe('el alias')
  })
  it('ignora enlaces sin cerrar', () => {
    expect(parseWikiLinks('roto [[Alfa')).toEqual([])
    expect(parseWikiLinks('nada')).toEqual([])
  })
})

describe('resolveWikiTarget', () => {
  it('casa en minúsculas y por base de la ruta', () => {
    expect(resolveWikiTarget(nodes, 'ALFA')?.id).toBe('a')
    expect(resolveWikiTarget(nodes, 'Carpeta/Alfa')?.id).toBe('a')
    expect(resolveWikiTarget(nodes, 'Fantasma')).toBeUndefined()
  })
})

describe('splitFrontmatter', () => {
  it('oculta el bloque YAML al preview y deja el cuerpo', () => {
    const { front, body } = splitFrontmatter('---\ntipo: nota\ntags: [x]\n---\n# hola [[Alfa]]\n')
    expect(front).toContain('tipo: nota')
    expect(body).toContain('# hola [[Alfa]]')
    expect(body).not.toContain('tipo:')
  })
  it('sin frontmatter, todo es cuerpo', () => {
    expect(splitFrontmatter('# directo').body).toBe('# directo')
  })
})

describe('linkNeighbours', () => {
  it('separa el sentido de las aristas', () => {
    const edges = [
      { source: 'b', target: 'a' },
      { source: 'a', target: 'c' },
    ]
    const around = linkNeighbours(edges, 'a')
    expect(around.incoming).toEqual(['b'])
    expect(around.outgoing).toEqual(['c'])
    expect(linkNeighbours(edges, 'z').incoming).toEqual([])
  })
})

describe('ghostTargets', () => {
  it('deja los destinos sin nota, normalizados y únicos', () => {
    const body = 'idea sobre [[Fantasma Uno]] y otra vez [[fantasma uno]], además [[Alfa]]'
    expect(ghostTargets(body, nodes)).toEqual(['fantasma uno'])
    expect(titleFromGhost('fantasma uno')).toBe('Fantasma Uno')
  })
})

describe('unlinkedMentions', () => {
  it('encuentra alusiones sin enlace y respeta las ya enlazadas', () => {
    const selected = { id: 'a', title: 'Alfa' }
    // Beta menciona «Alfa» en su preview y no hay enlace entre a y b.
    expect(unlinkedMentions(nodes, selected, []).map((node) => node.id)).toEqual(['b'])
    // Con enlace b → a, deja de ser mención suelta.
    expect(unlinkedMentions(nodes, selected, [{ source: 'b', target: 'a' }])).toEqual([])
    // El propio nodo nunca se cita a sí mismo.
    expect(unlinkedMentions(nodes, selected, []).some((node) => node.id === 'a')).toBe(false)
  })
})


describe('mentionNodesFor — el escaneu entero del backend manda', () => {
  it('usa las menciones del backend: filtra por destíno y descarta enlazaos', () => {
    const selected = { id: 'a', title: 'Alfa' }
    const backendMentions = [
      { source: 'b', target: 'a' },
      { source: 'c', target: 'a' },
      { source: 'c', target: 'b' },
      { source: 'b', target: 'a' }, // duplicau: sale una sola vez
    ]
    // «c» ya tien enlace saliente escontra «a»: fuera de la llista.
    expect(mentionNodesFor(nodes, selected, [], backendMentions, ['c'], []).map((n) => n.id)).toEqual(['b'])
    // Enlazáo na direición contraria (a→c) también lo descarta.
    expect(mentionNodesFor(nodes, selected, [], backendMentions, [], ['c']).map((n) => n.id)).toEqual(['b'])
    // Sin enlaces: los dos mentenadores, nel orde del backend.
    expect(mentionNodesFor(nodes, selected, [], backendMentions, [], []).map((n) => n.id)).toEqual(['b', 'c'])
  })
  it('con backend vieyo (ments sin campo mentions) cae al escaneu de previews', () => {
    const selected = { id: 'a', title: 'Alfa' }
    expect(mentionNodesFor(nodes, selected, [], undefined, [], []).map((n) => n.id)).toEqual(['b'])
    expect(mentionNodesFor(nodes, selected, [{ source: 'b', target: 'a' }], undefined, [], [])).toEqual([])
  })
})

describe('matchEmbedLine (transclusion ![[Nota]])', () => {
  it('reconose la línea entera de un embebido simple', () => {
    expect(matchEmbedLine('![[Hermes]]')).toBe('Hermes')
  })
  it('tolera espacios, alias y ancla', () => {
    expect(matchEmbedLine('  ![[Carpeta/Nota|ver aquí]]  ')).toBe('Carpeta/Nota')
    expect(matchEmbedLine('![[Nota#sección]]')).toBe('Nota')
  })
  it('no es embebido si sobra testo en la línea', () => {
    expect(matchEmbedLine('mira ![[X]] allí')).toBeNull()
  })
  it('el enlace normal sin exclamación no cuenta', () => {
    expect(matchEmbedLine('[[Nota]]')).toBeNull()
  })
  it('doble exclamación u otros prefijos descarten la línea', () => {
    expect(matchEmbedLine('!![[X]]')).toBeNull()
    expect(matchEmbedLine('- ![[X]]')).toBeNull()
  })
  it('destino vacío descarta', () => {
    expect(matchEmbedLine('![[ ]]')).toBeNull()
  })
})

describe('resolveWikiTarget — también pela las aliases del frontmatter', () => {
  const nodes = [
    { id: 'Hermes', title: 'Hermes', aliases: ['Mercurio', 'El Correc'] },
    { id: 'Delta', title: 'Delta' },
    { id: 'Ottra', title: 'Ottra', aliases: ['Delta'] },
  ]
  it('abre la nota pol nome alternativo, en minúsculas y con espacio', () => {
    expect(resolveWikiTarget(nodes, 'Mercurio')?.id).toBe('Hermes')
    expect(resolveWikiTarget(nodes, ' el correc ')?.id).toBe('Hermes')
    expect(resolveWikiTarget(nodes, 'Carpeta/Mercurio')?.id).toBe('Hermes')
  })
  it('el título manda sobre la alias de otra nota, como nel backend', () => {
    expect(resolveWikiTarget(nodes, 'Delta')?.id).toBe('Delta')
  })
})

describe('matchesAnyName — la busca también pela poles aliases', () => {
  it('topa per titulo, como siempre', () => {
    expect(matchesAnyName({ title: 'Hermes' }, 'HERM')).toBe(true)
    expect(matchesAnyName({ title: 'Hermes' }, 'mercur')).toBe(false)
  })
  it('topa per alias magar que titulo nun cuente', () => {
    expect(matchesAnyName({ title: 'Hermes', aliases: ['Mercurio', 'El Correc'] }, 'mercur')).toBe(true)
    expect(matchesAnyName({ title: 'Hermes', aliases: ['Mercurio', 'El Correc'] }, '  EL CORREC  ')).toBe(true)
    expect(matchesAnyName({ title: 'Hermes', aliases: ['Mercurio'] }, 'venus')).toBe(false)
  })
  it('consulta vacia o namas espadrio val pa too', () => {
    expect(matchesAnyName({ title: 'Hermes' }, '')).toBe(true)
    expect(matchesAnyName({ title: 'Hermes', aliases: undefined }, '   ')).toBe(true)
  })
})

describe('tagCounts — las etiquetes de la bóveda con recuento', () => {
  it('recuenta cada etiqueta por nota y ordena por uso', () => {
    const stats = tagCounts([
      { tags: ['ia', 'leads'] },
      { tags: ['ia'] },
      { tags: ['ia', 'diaria'] },
    ])
    expect(stats[0]).toEqual({ tag: 'ia', count: 3 })
    expect(stats.map((entry) => entry.tag)).toEqual(['ia', 'diaria', 'leads'])
  })
  it('a igual recuento, alfabét; descarta vacios y sin tags', () => {
    const stats = tagCounts([{ tags: ['zebra', 'alfa', '', '  '] }, { tags: [] }, { }])
    expect(stats).toEqual([{ tag: 'alfa', count: 1 }, { tag: 'zebra', count: 1 }])
    expect(tagCounts([{ }])).toEqual([])
  })
})

describe('stripHiddenComments — los comentarios escondidos al estilo Obsidian', () => {
  it('quita los bloques pareyaos y deja el testo visible', () => {
    const out = stripHiddenComments('visible %% escondite %% sigan')
    expect(out).not.toContain('escondite')
    expect(out).toContain('visible')
    expect(out).toContain('sigan')
  })
  it('los bloques que cruzan llinies también desapaecen', () => {
    const out = stripHiddenComments('arriba\n%% equidem\nrationum\ncur %%\nabaxo')
    expect(out).not.toContain('equidem')
    expect(out).not.toContain('rationum')
    expect(out).toContain('arriba')
    expect(out).toContain('abaxo')
  })
  it('el pareyamiento es mínimo: dos bloques nun mesmo llío', () => {
    const out = stripHiddenComments('%% uno %% y también %% dos %%')
    expect(out).not.toContain('uno')
    expect(out).not.toContain('dos')
    expect(out).toContain('y también')
  })
  it('un %% ensin parexa es testo lliteral, como n el orixinal', () => {
    expect(stripHiddenComments('esto %% sigue siendo testo')).toBe('esto %% sigue siendo testo')
  })
})

describe('orphanIDs — les notes ensin enllaces', () => {
  it('con nenguna arista, toles son orfes', () => {
    expect(orphanIDs(nodes, [])).toEqual(['a', 'b', 'c'])
  })
  it('un enllaz simple saca a los dos del orfanato', () => {
    expect(orphanIDs(nodes, [{ source: 'a', target: 'b' }])).toEqual(['c'])
  })
  it('enllazase a una mesma nun hace compañía', () => {
    expect(orphanIDs(nodes, [{ source: 'b', target: 'b' }, { source: 'a', target: 'c' }])).toEqual(['b'])
  })
})

describe('splitFrontmatter — el zarrado ha de ser una llinia --- entera', () => {
  it('una llinia que principia por --- pero lleva mas testo nun zerra', () => {
    const src = '---\ntitle: x\n---esto nun es el zarrado\nreal cuerpo\n'
    const split = splitFrontmatter(src)
    expect(split.front).toBe('')
    expect(split.body).toBe(src)
  })
  it('la llinia --- sola si estrema el frontmatter', () => {
    const split = splitFrontmatter('---\ntipo: notes\n---\ncuerpo\n')
    expect(split.front).toBe('---\ntipo: notes\n---\n')
    expect(split.body).toBe('cuerpo\n')
  })
})

describe('noteMetrics — pallabres y calacteres del cuerpo', () => {
  it('cuenta pallabres y calacteres en testo lliteral', () => {
    expect(noteMetrics('Una nota con cinco pallabres.')).toEqual({ words: 5, chars: 29, minutes: 1 })
  })
  it('el frontmatter nun cuenta', () => {
    expect(noteMetrics('---\ntipo: notes\n---\nuna pallabra')).toEqual({ words: 2, chars: 12, minutes: 1 })
  })
  it('los bloques escondidos también nun cuenten', () => {
    expect(noteMetrics('vesible cuentes %% cuatro pallabres equis %%')).toEqual({ words: 2, chars: 15, minutes: 1 })
  })
  it('un token ensin lletra ni númbero nun es pallabra', () => {
    const metrics = noteMetrics('— — —')
    expect(metrics.words).toBe(0)
    expect(metrics.chars).toBeGreaterThan(0)
  })
  it('vacio y solo espadrios dan cero', () => {
    expect(noteMetrics('')).toEqual({ words: 0, chars: 0, minutes: 0 })
    expect(noteMetrics('   \n\t ')).toEqual({ words: 0, chars: 0, minutes: 0 })
  })
  it('una pallabra sola ya merez un minuto de llectura', () => {
    expect(noteMetrics('pallabra').minutes).toBe(1)
  })
  it('el segundo minuto de llectura apaez al pasar de 200 pallabres', () => {
    expect(noteMetrics('pa '.repeat(201).trim())).toEqual({ words: 201, chars: 602, minutes: 2 })
  })
})

describe('wikiLinkFor — el enllaz que se copia al portapapeles', () => {
  it('envuelve el título en doble corchete', () => {
    expect(wikiLinkFor({ title: 'Hermes' })).toBe('[[Hermes]]')
    expect(wikiLinkFor({ title: '  Mapa de Leads  ' })).toBe('[[Mapa de Leads]]')
  })
  it('título vacio o ensin título nun deja copiar basura', () => {
    expect(wikiLinkFor({ title: '   ' })).toBe('')
    expect(wikiLinkFor({ title: null as unknown as string })).toBe('')
  })
})

describe('sortKnowledgeNodes — lorde de la llista al estilo esploradora', () => {
  it('alfabético de título, ensin estremales', () => {
    const out = sortKnowledgeNodes(
      [{ title: 'beta', modified: '' }, { title: 'Alpha', modified: '' }, { title: 'gamma', modified: '' }],
      'title',
    )
    expect(out.map((node) => node.title)).toEqual(['Alpha', 'beta', 'gamma'])
  })
  it('por cabera modificación, lo más nuevo alantre', () => {
    const out = sortKnowledgeNodes(
      [
        { title: 'vieyo', modified: '2026-01-01T10:00:00Z' },
        { title: 'hoy', modified: '2026-01-03T10:00:00Z' },
        { title: 'mediano', modified: '2026-01-02T10:00:00Z' },
      ],
      'modified',
    )
    expect(out.map((node) => node.title)).toEqual(['hoy', 'mediano', 'vieyo'])
  })
  it('empataos en data se desfacen col título', () => {
    const out = sortKnowledgeNodes(
      [{ title: 'Zeta', modified: '2026-01-02T10:00:00Z' }, { title: 'alfa', modified: '2026-01-02T10:00:00Z' }],
      'modified',
    )
    expect(out.map((node) => node.title)).toEqual(['alfa', 'Zeta'])
  })
  it('nun muerde larray orixinal', () => {
    const input = [{ title: 'b', modified: '' }, { title: 'a', modified: '' }]
    const snapshot = input.map((node) => node.title).join('|')
    sortKnowledgeNodes(input, 'title')
    expect(input.map((node) => node.title).join('|')).toBe(snapshot)
  })
  it('llista baliera, orde baliera', () => {
    expect(sortKnowledgeNodes([], 'modified')).toEqual([])
  })
})


describe('invalidNoteNameReason — les torgales de Windows primero', () => {
  it('nome bon, ni un reparo', () => {
    expect(invalidNoteNameReason('Hermes')).toBe('')
    expect(invalidNoteNameReason('Mapa de Leads 2026')).toBe('')
  })
  it('balien o solo espadrios, no', () => {
    expect(invalidNoteNameReason('')).toBeTruthy()
    expect(invalidNoteNameReason('   ')).toBeTruthy()
    expect(invalidNoteNameReason(null as unknown as string)).toBeTruthy()
  })
  it('caracteres prohibidos de Windows', () => {
    expect(invalidNoteNameReason('Cliente: Antonio')).toBeTruthy()
    expect(invalidNoteNameReason('nota<viral>')).toBeTruthy()
    expect(invalidNoteNameReason('p\\illa')).toBeTruthy()
  })
  it('acabar en punto o espacio, no', () => {
    expect(invalidNoteNameReason('nota.')).toBeTruthy()
    expect(invalidNoteNameReason('nota ')).toBeTruthy()
  })
  it('nombres reservaos de Windows, no', () => {
    expect(invalidNoteNameReason('CON')).toBeTruthy()
    expect(invalidNoteNameReason('lpt1')).toBeTruthy()
    expect(invalidNoteNameReason('con.txt')).toBeTruthy()
  })
})

describe('folderStats — la ral de carpetes al estilo esploradora', () => {
  it('agrupa por carpeta, cuenta y garda la marca mas nueva', () => {
    const out = folderStats([
      { folder: 'Notas', modified: '2026-01-02T10:00:00Z' },
      { folder: 'Notas', modified: '2026-01-05T10:00:00Z' },
      { folder: 'IA', modified: '2026-01-01T10:00:00Z' },
    ])
    expect(out.map((f) => f.folder)).toEqual(['Notas', 'IA'])
    expect(out[0].count).toBe(2)
    expect(out[0].newest).toBe('2026-01-05T10:00:00Z')
    expect(out[1].count).toBe(1)
  })
  it('a igual volume, alfabetico', () => {
    const out = folderStats([
      { folder: 'Zeta', modified: '' },
      { folder: 'alfa', modified: '' },
    ])
    expect(out.map((f) => f.folder)).toEqual(['alfa', 'Zeta'])
  })
  it('la raiz (ensin carpeta) no cuenta', () => {
    const out = folderStats([
      { folder: '', modified: '' },
      { folder: '  ', modified: '' },
      { modified: '' },
    ] as { folder?: string; modified?: string }[])
    expect(out).toEqual([])
  })
  it('llista baliera, resumen balien', () => {
    expect(folderStats([])).toEqual([])
  })
})

describe('clipboardPathFor — la ruta que se copia al estilo Copy file path', () => {
  it('la ruta bona queda igual', () => {
    expect(clipboardPathFor({ path: 'IA/Hermes.md', title: 'Hermes' })).toBe('IA/Hermes.md')
  })
  it('barres invertíes y doble barras se normalizen', () => {
    expect(clipboardPathFor({ path: 'IA\\Sub//Hermes.md' })).toBe('IA/Sub/Hermes.md')
  })
  it('los piecezos de salto (.) brinca', () => {
    expect(clipboardPathFor({ path: './Notas/./Test.md' })).toBe('Notas/Test.md')
  })
  it('estremos con espadrio y barra final se llimpien', () => {
    expect(clipboardPathFor({ path: '  Carpeta/Nota.md/  ' })).toBe('Carpeta/Nota.md')
  })
  it('ensin ruta, cadena baliera', () => {
    expect(clipboardPathFor({})).toBe('')
    expect(clipboardPathFor({ path: '   ' })).toBe('')
  })
})

describe('headingLinkFor — l`enllaz a sección que se copia', () => {
  it('forma [[Título#Sección]]', () => {
    expect(headingLinkFor({ title: 'Hermes' }, 'Proyeutos')).toBe('[[Hermes#Proyeutos]]')
  })
  it('quita los # del anicio y xune los espacios de más', () => {
    expect(headingLinkFor({ title: 'Hermes' }, '##  Un   Título  ')).toBe('[[Hermes#Un Título]]')
  })
  it('sección baliera, enllaz simple', () => {
    expect(headingLinkFor({ title: 'Hermes' }, '   ')).toBe('[[Hermes]]')
  })
  it('título balien, nada que copiar', () => {
    expect(headingLinkFor({ title: '  ' }, 'Sección')).toBe('')
    expect(headingLinkFor({}, 'Sección')).toBe('')
  })
})

describe('pickRandomIndex — la nota al debalo, con azaro inyectable', () => {
  it('0 casa col primero, 0.999 col cabero', () => {
    expect(pickRandomIndex(10, () => 0)).toBe(0)
    expect(pickRandomIndex(10, () => 0.999)).toBe(9)
  })
  it('llista baliera o torcida, no hay ónde esblltar', () => {
    expect(pickRandomIndex(0, () => 0.5)).toBe(-1)
    expect(pickRandomIndex(-3, () => 0.5)).toBe(-1)
    expect(pickRandomIndex(NaN, () => 0.5)).toBe(-1)
  })
  it('torrones de la fonte: NaN al primero, negativos espeyonaos, entero cai na fracción', () => {
    expect(pickRandomIndex(4, () => NaN)).toBe(0)
    expect(pickRandomIndex(4, () => -0.5)).toBe(2)
    expect(pickRandomIndex(4, () => 1)).toBe(0) // 1.0 nun tien fracción: cai nel primero
  })
})

describe('nextTagSearch — clic na píldora pon o quita el filtre', () => {
  it('si nun hay filtre, la píldora pon la etiqueta en minúsculas', () => {
    expect(nextTagSearch('', 'Proyectos')).toBe('proyectos')
    expect(nextTagSearch('  cosa ', 'trabajo')).toBe('trabajo')
  })
  it('si la etiqueta ya taba activa, la píldora quita el filtre', () => {
    expect(nextTagSearch('Proyectos', 'proyectos')).toBe('')
    expect(nextTagSearch(' proyectos ', 'proyectos')).toBe('')
  })
  it('etiqueta válida deja la busca como taba', () => {
    expect(nextTagSearch('otracosa', '')).toBe('otracosa')
    expect(nextTagSearch('otracosa', '   ')).toBe('otracosa')
  })
})
