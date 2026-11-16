import { describe, expect, it } from 'vitest'
import { permissionPill } from './connectionPerm'

describe('permissionPill — un solo boton por fila y el permiso es estado', () => {
  it('sin conexión la pildora no existe: no hay segundo boton muerto', () => {
    const pill = permissionPill(true, false, true)
    expect(pill.visible).toBe(false)
    expect(pill.label).toBe('')
    expect(pill.title).toBe('')
    // La verdad del permiso no se pierde: al reconectar vuelve como era.
    expect(pill.on).toBe(true)
  })

  it('conectada y autorizada: «IA dentro», tono encendido', () => {
    const pill = permissionPill(true, true, true)
    expect(pill.visible).toBe(true)
    expect(pill.on).toBe(true)
    expect(pill.label).toBe('IA dentro')
    expect(pill.title).toMatch(/retirarle el permiso/)
    expect(pill.title).not.toMatch(/Modificaci/)
    expect(pill.muted).toBe(false)
  })

  it('conectada sin autorizar: «IA fuera», invita a pulsar', () => {
    const pill = permissionPill(false, true, true)
    expect(pill.on).toBe(false)
    expect(pill.label).toBe('IA fuera')
    expect(pill.title).toMatch(/dejársela usar/)
    expect(pill.muted).toBe(false)
  })

  it('«Modificación» apagado atenúa la pildora y avisa de por qué', () => {
    const pill = permissionPill(true, true, false)
    expect(pill.muted).toBe(true)
    expect(pill.title).toMatch(/Modificaci/)
    expect(pill.title).toMatch(/solo mira/)
    // Sigue contando la verdad del permiso, no la simula.
    expect(pill.on).toBe(true)
    expect(pill.label).toBe('IA dentro')
  })

  it('puente de «Modificación» sin responder (null) no atenúa', () => {
    expect(permissionPill(true, true, null).muted).toBe(false)
    expect(permissionPill(false, true, null).title).not.toMatch(/Modificaci/)
  })
})
