import { useEffect, useState } from 'react'
import { BookOpen, FileText, FolderOpen, Save } from 'lucide-react'
import { appBridge } from '../core/bridge'
import '../styles/profile.css'

export type SkillInfo = {
  name: string
  description: string
  when_to_use?: string
  path: string
  source: string
}

type ProfileBridge = {
  GetUserInstructions?: () => Promise<string>
  SetUserInstructions?: (text: string) => Promise<void>
  OpenUserInstructions?: () => Promise<void>
  ListSkills?: () => Promise<SkillInfo[]>
  ReadSkill?: (name: string) => Promise<string>
}

function bridge(): ProfileBridge | undefined {
  return appBridge<ProfileBridge>()
}

// Paneles de instrucciones (AGENTS.md) y skills (SKILL.md) en Ajustes → Perfil.
// Las instrucciones se inyectan al prompt; las skills se ofrecen por
// nombre/descripción y se leen a demanda (progressive disclosure).
export default function InstructionsSkillsPanel() {
  const [instructions, setInstructions] = useState('')
  const [loading, setLoading] = useState(true)
  const [saved, setSaved] = useState(false)
  const [error, setError] = useState('')
  const [skills, setSkills] = useState<SkillInfo[]>([])
  const [opened, setOpened] = useState<SkillInfo | null>(null)
  const [openedBody, setOpenedBody] = useState('')

  useEffect(() => {
    void bridge()?.GetUserInstructions?.()
      .then((text) => { setInstructions(text || ''); setLoading(false) })
      .catch(() => setLoading(false))
    void bridge()?.ListSkills?.()
      .then((items) => setSkills(items || []))
      .catch(() => setSkills([]))
  }, [])

  const saveInstructions = async () => {
    setSaved(false)
    setError('')
    try {
      await bridge()?.SetUserInstructions?.(instructions)
      setSaved(true)
    } catch (cause) {
      setError(String(cause))
    }
  }

  const openSkill = async (info: SkillInfo) => {
    setOpened(info)
    const body = await bridge()?.ReadSkill?.(info.name)
    setOpenedBody(body || '')
  }

  return (
    <>
      <div className="update-panel">
        <div className="update-panel-copy">
          <span><FileText size={18} /></span>
          <div>
            <strong>Instrucciones para la IA</strong>
            <small>Se añaden a cada mensaje para que la IA siempre las cumpla: normas de estilo, idioma o restricciones. Puedes abrir el archivo y editarlo a mano.</small>
          </div>
        </div>
        <textarea
          className="profile-instructions-input"
          value={instructions}
          onChange={(event) => { setInstructions(event.target.value); setSaved(false) }}
          placeholder="P. ej.: responde siempre en español y resume lo que vaya haciendo…"
          disabled={loading}
        />
        <div className="profile-actions">
          <button className="check-update-button" type="button" onClick={() => void saveInstructions()} disabled={loading}>
            <Save size={16} /> Guardar instrucciones
          </button>
          <button className="check-update-button" type="button" onClick={() => void bridge()?.OpenUserInstructions?.()}>
            <FolderOpen size={16} /> Abrir archivo
          </button>
        </div>
        {saved && <p className="settings-ok">Instrucciones guardadas: la IA las tendrá en cuenta a partir del próximo mensaje.</p>}
        {error && <p className="settings-error">{error}</p>}
      </div>

      <div className="update-panel">
        <div className="update-panel-copy">
          <span><BookOpen size={18} /></span>
          <div>
            <strong>Habilidades de la IA (skills)</strong>
            <small>Recetas que la IA puede seguir, cargadas desde tu carpeta y las que trae Estarus. Las ve por nombre y descripción; pulsa una para leer su contenido.</small>
          </div>
        </div>
        {skills.length === 0
          ? <p className="settings-note">No hay skills descubiertas.</p>
          : (
            <ul className="profile-skill-list">
              {skills.map((skill) => (
                <li key={skill.name}>
                  <button type="button" onClick={() => void openSkill(skill)}>
                    <strong>{skill.name}</strong>
                    <small>{skill.description}</small>
                    <span>{skill.source === 'bundled' ? 'Empaquetada' : 'Usuario'}</span>
                  </button>
                </li>
              ))}
            </ul>
          )}
        {opened && (
          <div className="profile-skill-body">
            <p className="settings-note"><strong>{opened.name}</strong></p>
            <pre>{openedBody || 'Sin contenido.'}</pre>
          </div>
        )}
      </div>
    </>
  )
}
