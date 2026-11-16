import { describe, expect, it } from 'vitest'
import { canAccessPage, canOpenConnectionPage, PAGE_REQUIRED_FEATURE } from './pageAccess'

// Política «todas las herramientas siempre disponibles»: el asiento local es
// siempre admin (AccountStore.Start) y la puerta de páginas ya no cierra
// ninguna sección, ni siquiera con un rol/feature-list raros del bridge.

const admin = { role: 'admin', features: [] }
const seatBare = { role: 'user', features: ['chat'] }
const seatWith = (...features: string[]) => ({ role: 'user', features: ['chat', ...features] })

describe('canAccessPage — herramientas siempre disponibles', () => {
  it('el admin local puede con todo, incluso sin lista de features', () => {
    for (const page of Object.keys(PAGE_REQUIRED_FEATURE)) {
      expect(canAccessPage(page, admin)).toBe(true)
    }
    expect(canAccessPage('home', admin)).toBe(true)
  })

  it('un rol «user» del bridge no oculta NINGUNA página (regresión del catálogo vacío)', () => {
    expect(canAccessPage('home', seatBare)).toBe(true)
    expect(canAccessPage('tools', seatBare)).toBe(true)
    expect(canAccessPage('help', seatBare)).toBe(true)
    expect(canAccessPage('settings', seatBare)).toBe(true)
    for (const page of Object.keys(PAGE_REQUIRED_FEATURE)) {
      expect(canAccessPage(page, seatBare)).toBe(true)
    }
  })

  it('todas las páginas siguen accesibles con el role vacío o raro', () => {
    for (const role of ['', 'usuario', 'ADMIN', 'soporte']) {
      for (const page of Object.keys(PAGE_REQUIRED_FEATURE)) {
        expect(canAccessPage(page, { role, features: [] })).toBe(true)
      }
    }
  })

  it('las herramientas de pago abren sin concesión (antes exigían su feature)', () => {
    expect(canAccessPage('leads', seatBare)).toBe(true)
    expect(canAccessPage('usage', seatBare)).toBe(true)
    expect(canAccessPage('centralita', seatBare)).toBe(true)
    expect(canAccessPage('spark', seatBare)).toBe(true)
    expect(canAccessPage('github', seatBare)).toBe(true)
  })
})

describe('canOpenConnectionPage — la entrada de conexiones siempre vive', () => {
  it('se ofrece aunque el asiento no traiga features', () => {
    expect(canOpenConnectionPage('spark', seatBare)).toBe(true)
    expect(canOpenConnectionPage('github', seatBare)).toBe(true)
    expect(canOpenConnectionPage('spark', seatWith('spark'))).toBe(true)
    expect(canOpenConnectionPage('github', admin)).toBe(true)
  })
})
