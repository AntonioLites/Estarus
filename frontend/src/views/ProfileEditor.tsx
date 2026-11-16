import { useRef, useState } from 'react'
import { Check } from 'lucide-react'
import { readUserProfile, saveUserProfile, type UserProfile } from './ProfilePanel'
import '../styles/profile.css'

export const PROFILE_COLORS = ['#14b8a6', '#3b82f6', '#22c55e', '#f43f5e', '#a855f7', '#f59e0b']

export default function ProfileEditor({ onChange }: { onChange?: (profile: UserProfile) => void }) {
  const [profile, setProfile] = useState<UserProfile>(() => readUserProfile())
  const fileRef = useRef<HTMLInputElement>(null)

  const persist = (next: UserProfile) => {
    setProfile(next)
    saveUserProfile(next)
    onChange?.(next)
  }

  const onPhoto = (file?: File | null) => {
    if (!file) return
    const reader = new FileReader()
    reader.onload = () => persist({ ...profile, photo: String(reader.result || '') })
    reader.readAsDataURL(file)
  }

  const initial = (profile.name || 'E').trim().charAt(0).toUpperCase() || 'E'

  return (
    <div className="profile-editor">
      <section className="profile-identity">
        <div className="profile-photo-wrap">
          <span className="profile-photo" style={{ background: profile.photo ? `center/cover url(${profile.photo})` : profile.color }}>
            {!profile.photo && initial}
          </span>
          <button type="button" onClick={() => fileRef.current?.click()}>Cambiar foto</button>
          <input ref={fileRef} type="file" accept="image/*" hidden onChange={(event) => onPhoto(event.target.files?.[0])} />
        </div>
        <label>
          <span>Nombre visible</span>
          <input
            value={profile.name}
            onChange={(event) => persist({ ...profile, name: event.target.value })}
            placeholder="Tu nombre"
          />
        </label>
      </section>

      <div className="profile-colors">
        <span>Color del avatar</span>
        <div>
          {PROFILE_COLORS.map((color) => (
            <button
              key={color}
              type="button"
              className={profile.color === color ? 'selected' : ''}
              style={{ background: color }}
              onClick={() => persist({ ...profile, color })}
              aria-label={`Color ${color}`}
            >
              {profile.color === color && <Check size={14} />}
            </button>
          ))}
        </div>
      </div>
    </div>
  )
}
