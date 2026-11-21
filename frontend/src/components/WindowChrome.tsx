import { useState, type ReactNode } from 'react'
import { Minus, Square, X } from 'lucide-react'
import { getCurrentWindow } from '@tauri-apps/api/window'

// La ventana Tauri actual (la chrome controla cerrar-a-bandeja, minimizar y
// maximizar). El arrastre va por `data-tauri-drag-region`: el atributo vale
// para el elemento que lo lleva (los hijos sin él no arrastran).
const appWindow = getCurrentWindow()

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
      // Hay generación en marcha: confirmar y esconder a la bandeja.
      setCloseConfirm(true)
      return
    }
    // Cerrar a segundo plano (paridad ZCode): la ventana se esconde y el
    // proceso sigue en la bandeja. Salir está en el menú de la bandeja.
    void appWindow.hide()
  }

  return (
    <div
      className={`window-chrome ${center ? 'has-center' : ''} ${className}`.trim()}
      data-tauri-drag-region
    >
      <div className="window-chrome-start">
        <div className="window-brand-stack">{brand}</div>
      </div>
      {center ? (
        <>
          <div className="window-chrome-drag" aria-hidden data-tauri-drag-region />
          <div className="window-chrome-center">{center}</div>
          <div className="window-chrome-drag" aria-hidden data-tauri-drag-region />
        </>
      ) : (
        <div className="window-chrome-drag" aria-hidden data-tauri-drag-region />
      )}
      <div className="window-chrome-end">
        {end}
        <div className="window-chrome-controls">
          <button type="button" className="window-chrome-btn" aria-label="Minimizar" onClick={() => void appWindow.minimize()}>
            <Minus size={14} />
          </button>
          <button type="button" className="window-chrome-btn" aria-label="Maximizar" onClick={() => void appWindow.toggleMaximize()}>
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
                  void appWindow.hide()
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
