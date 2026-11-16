import { describe, expect, it } from 'vitest'
import {
  controlUsageSummary,
  formatControlTokens,
  VERIFY_REASON_HINTS,
  verifyAllowsConnect,
} from './controlAccount'

describe('formatControlTokens', () => {
  it('formatea en estilo español', () => {
    expect(formatControlTokens(0)).toBe('0')
    expect(formatControlTokens(999)).toBe('999')
    expect(formatControlTokens(1234567)).toBe('1.234.567')
  })
  it('defiende valores raros', () => {
    expect(formatControlTokens(-5)).toBe('—')
    expect(formatControlTokens(Number.NaN)).toBe('—')
  })
})

describe('controlUsageSummary', () => {
  it('resume una cuenta con presupuesto', () => {
    const summary = controlUsageSummary({ tokens_used: 250_000, token_budget: 1_000_000, remaining: 750_000, active: true })
    expect(summary.percentUsed).toBe(25)
    expect(summary.usedLabel).toBe('250.000')
    expect(summary.budgetLabel).toBe('1.000.000')
    expect(summary.remainingLabel).toBe('750.000')
    expect(summary.tone).toBe('ok')
    expect(summary.statusLabel).toContain('750.000')
    expect(summary.expiryLabel).toBe('')
  })

  it('avisa cuando el gasto sube del 80%', () => {
    const summary = controlUsageSummary({ tokens_used: 850_000, token_budget: 1_000_000, remaining: 150_000, active: true })
    expect(summary.percentUsed).toBe(85)
    expect(summary.tone).toBe('warn')
  })

  it('marca peligro con cuota agotada', () => {
    const summary = controlUsageSummary({ tokens_used: 1_000_000, token_budget: 1_000_000, remaining: 0, active: true, quota_exceeded: true })
    expect(summary.tone).toBe('danger')
    expect(summary.statusLabel.toLowerCase()).toContain('cuota')
  })

  it('muestra ilimitado con caducidad', () => {
    const summary = controlUsageSummary({ unlimited: true, unlimited_until: '2026-12-31', active: true })
    expect(summary.remainingLabel).toBe('∞')
    expect(summary.budgetLabel).toBe('0')
    expect(summary.expiryLabel).toBe('2026-12-31')
    expect(summary.tone).toBe('ok')
  })

  it('marca peligro si la cuenta está desactivada', () => {
    const summary = controlUsageSummary({ unlimited: true, active: false })
    expect(summary.tone).toBe('danger')
    expect(summary.statusLabel.toLowerCase()).toContain('desactivada')
  })

  it('calcula remaining a partir de presupuesto si falta', () => {
    const summary = controlUsageSummary({ tokens_used: 400, token_budget: 1000, active: true })
    expect(summary.remainingLabel).toBe('600')
    expect(summary.percentUsed).toBe(40)
  })
})

describe('verifyAllowsConnect', () => {
  it('solo permite conectar con motivo ok', () => {
    expect(verifyAllowsConnect('ok')).toBe(true)
    for (const reason of ['bad_url', 'unreachable', 'invalid_key', 'missing_key', 'user_disabled', 'quota_exceeded', 'not_a_gateway', 'server_error']) {
      expect(verifyAllowsConnect(reason)).toBe(false)
    }
  })
})

describe('VERIFY_REASON_HINTS', () => {
  it('cubre todos los motivos del backend', () => {
    const reasons = ['ok', 'bad_url', 'unreachable', 'invalid_key', 'missing_key', 'user_disabled', 'quota_exceeded', 'not_a_gateway', 'server_error']
    for (const reason of reasons) {
      expect(VERIFY_REASON_HINTS[reason], reason).toBeTruthy()
    }
  })
})
