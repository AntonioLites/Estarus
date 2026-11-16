import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import App from './App'
import { applyWindowGlass, readWindowGlass } from './core/appearance'
import { applyIconLabels, readIconLabels } from './core/labels'
import './styles/themes.css'
import './styles/styles.css'
import './styles/glass.css'
import './styles/labels.css'

// El cristal y el modo «solo iconos» se pintan antes de montar React para que no haya parpadeo.
applyWindowGlass(readWindowGlass())
applyIconLabels(readIconLabels())

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <App />
  </StrictMode>,
)
