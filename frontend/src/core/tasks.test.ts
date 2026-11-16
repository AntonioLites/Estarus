import { describe, expect, it } from 'vitest'
import { countTasks, parseTaskLine, toggleTaskLine } from './tasks'

describe('parseTaskLine — llistes de xeres al estilo Obsidian', () => {
  it('la caixa baliera es xera ensin facer', () => {
    const task = parseTaskLine('- [ ] facer la cama')
    expect(task).toEqual({ checked: false, text: 'facer la cama', indent: 0 })
  })

  it('la x «x» mayuscula también diz fecho', () => {
    expect(parseTaskLine('- [x] uno')?.checked).toBe(true)
    expect(parseTaskLine('* [X] dos')?.checked).toBe(true)
  })

  it('la sangría counta como nivel', () => {
    expect(parseTaskLine('  - [ ] fari la cena')?.indent).toBe(2)
  })

  it('el marcador mas también vale', () => {
    expect(parseTaskLine('+ [ ] amestar')?.text).toBe('amestar')
  })

  it('no son xeres: llistes normales, caxes ensin marcador o testo', () => {
    expect(parseTaskLine('- normal')).toBe(null)
    expect(parseTaskLine('[ ] ensin marcador')).toBe(null)
    expect(parseTaskLine('- [] bueiro')).toBe(null)
    expect(parseTaskLine('- [ ]')).toBe(null)
  })
})

describe('toggleTaskLine + countTasks — volta-y-xira y cuenta', () => {
  it('les xeres dientro de cerrado de código nun cuenten', () => {
    expect(countTasks('```\n- [ ] esto es código\n```\n')).toEqual({ done: 0, total: 0 })
    expect(countTasks('- [x] fecho\n```\n- [ ] código\n```\n')).toEqual({ done: 1, total: 1 })
  })

  it('dos vueltes la mesma llinia orixinal', () => {
    const linea = '- [ ] face la prueba'
    const vez = toggleTaskLine(linea)
    expect(vez).toBe('- [x] face la prueba')
    expect(toggleTaskLine(vez)).toBe(linea)
  })

  it('les no-xeres cálquense tales que vienen', () => {
    expect(toggleTaskLine('ensin nada')).toBe('ensin nada')
  })

  it('cuenta solo lo visible: frontmatter y escondidos fora', () => {
    const totals = countTasks('---\ntipo: nota\n---\n- [x] uno\n- [ ] dos\n- normal\n%%\n- [ ] ascondida\n%%\n')
    expect(totals).toEqual({ done: 1, total: 2 })
  })

  it('nota baliera, cero xeres', () => {
    expect(countTasks('')).toEqual({ done: 0, total: 0 })
  })
})
