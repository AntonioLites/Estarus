import { useState, type ReactNode } from 'react'
import { Minus, Square, X } from 'lucide-react'
import { Window as WailsWindow } from '@wailsio/runtime'

export function WindowChrome({
  brand,
  end,
  center,
  className = '',
  generating = false,
}: {
  brand?: ReactNode
  end?: ReactNode
  center?: ReactNode
  className?: string
  generating?: boolean
}) {
  const [closeConfirm, setCloseConfirm] = useState(false)

  const requestClose = () => {
    if (generating) {
      setCloseConfirm(true)
      return
    }
    void WailsWindow.Hide()
  }

  return (
    <div className={`window-chrome ${center ? 'has-center' : ''} ${className}`.trim()} data-wails-drag>
      <div className="window-chrome-start" data-wails-no-drag>
        <div className="window-brand-stack">
          {brand}
        </div>
      </div>
      {center ? (
        <>
          <div className="window-chrome-drag" aria-hidden />
          <div className="window-chrome-center" data-wails-no-drag>
            {center}
          </div>
          <div className="window-chrome-drag" aria-hidden />
        </>
      ) : (
        <div className="window-chrome-drag" aria-hidden />
      )}
      <div className="window-chrome-end" data-wails-no-drag>
        {end}
        <div className="window-chrome-controls">
          <button type="button" className="window-chrome-btn" aria-label="Minimizar" onClick={() => void WailsWindow.Minimise()}>
            <Minus size={14} />
          </button>
          <button type="button" className="window-chrome-btn" aria-label="Maximizar" onClick={() => void WailsWindow.ToggleMaximise()}>
            <Square size={12} />
          </button>
          <button type="button" className="window-chrome-btn close" aria-label="Cerrar" onClick={requestClose}>
            <X size={14} />
          </button>
        </div>
      </div>
      {closeConfirm ? (
        <div
          className="native-modal-backdrop"
          data-wails-no-drag
          onMouseDown={(event) => event.target === event.currentTarget && setCloseConfirm(false)}
        >
          <div className="confirm-dialog">
            <h3>Hay una tarea en curso</h3>
            <p>Estarus se queda en segundo plano (bandeja del sistema) y la generación continúa.</p>
            <div>
              <button type="button" onClick={() => setCloseConfirm(false)}>Cancelar</button>
              <button
                type="button"
                className="danger"
                onClick={() => {
                  setCloseConfirm(false)
                  void WailsWindow.Hide()
                }}
              >
                Esconder en segundo plano
              </button>
            </div>
          </div>
        </div>
      ) : null}
    </div>
  )
}
