import { useId, useState } from 'react'
import { KeyRound, LockKeyhole, TriangleAlert } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Label } from '@/components/ui/label'
import { Input } from '@/components/ui/input'
import { Switch } from '@/components/ui/switch'
import { Notice } from '@/ui/Notice'
import { request, type Workspace } from '../api'
import { collect, DriveKey, Fields } from './Fields'
import { connectionPath, connections, refresh, type Detail, type Provider, type Values } from './api'

type ConnectionFormProps = {
  workspace: Workspace
  provider: Provider
  existing?: Detail
  botId?: string
  onSaved: (saved: Detail) => void
}
export const ConnectionForm = ({
  workspace,
  provider,
  existing,
  botId,
  onSaved,
}: ConnectionFormProps) => {
  const [name, setName] = useState(existing?.name ?? '')
  const [settings, setSettings] = useState<Values>(
    existing?.settings ?? (botId ? { bot_id: botId } : {}),
  )
  const [credentials, setCredentials] = useState<Values>({})
  const [rotate, setRotate] = useState(!existing)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState<Error>()
  const [saved, setSaved] = useState(false)
  const schema = provider.settings_schema
  const { read_only: readOnly, ...otherFields } = schema.properties ?? {}
  const driveAccess = provider.plugin === 'google_drive' && readOnly?.type === 'boolean'
  const writeId = useId()
  const updateSettings = (value: Values) => {
    setSettings(value)
    setSaved(false)
  }
  return (
    <form
      className="grid gap-6"
      onChange={() => setSaved(false)}
      onSubmit={async (event) => {
        event.preventDefault()
        setError(undefined)
        setSaving(true)
        setSaved(false)
        try {
          const input = {
            ...(!existing && { plugin: provider.plugin, name }),
            settings: collect(schema, settings),
            ...(rotate && { credential: collect(provider.credential_schema, credentials) }),
          }
          const next = await request<Detail>(
            existing ? connectionPath(existing) : connections,
            existing ? 'PATCH' : 'POST',
            input,
          )
          setCredentials({})
          setRotate(false)
          setSettings(next.settings)
          await refresh()
          setSaved(true)
          onSaved(next)
        } catch (reason) {
          setError(reason instanceof Error ? reason : new Error('Unable to save this connection.'))
        } finally {
          setSaving(false)
        }
      }}
    >
      {!existing && (
        <Label>
          Connection name
          <Input
            value={name}
            required
            maxLength={50}
            pattern="[a-z][a-z0-9\-]{0,49}"
            placeholder="team-read-only"
            autoComplete="off"
            onChange={(event) => setName(event.target.value)}
          />
          <span className="text-xs font-normal text-muted-foreground">
            Start with a lowercase letter. Use lowercase letters, numbers and hyphens.
          </span>
        </Label>
      )}
      <section className="grid gap-4 rounded-xl border bg-card p-4">
        <div className="flex items-center gap-3 flex-wrap justify-between">
          <h3 className="flex items-center gap-2 font-semibold">
            <KeyRound className="size-4" />
            Credentials
          </h3>
          {existing && (
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={() => {
                setRotate(!rotate)
                setCredentials({})
                setSaved(false)
              }}
            >
              {rotate ? 'Keep current' : 'Replace credentials'}
            </Button>
          )}
        </div>
        {rotate && (
          <>
            {provider.plugin === 'google_drive' && <DriveKey onChange={setCredentials} />}
            <Fields
              bots={workspace.bots}
              value={credentials}
              onChange={setCredentials}
              schema={provider.credential_schema}
            />
          </>
        )}
        <p className="flex gap-2 text-xs text-muted-foreground leading-relaxed">
          <LockKeyhole className="mt-0.5 size-3.5 shrink-0" />
          Credentials are encrypted. Saved values are never displayed.
        </p>
      </section>
      {Object.keys(schema.properties ?? {}).length > 0 && (
        <section className="grid gap-4">
          <h3 className="font-semibold">Settings</h3>
          {driveAccess && (
            <div className="grid gap-2 rounded-xl border bg-card p-4">
              <div className="flex items-center justify-between gap-4">
                <Label htmlFor={writeId}>Allow write access</Label>
                <Switch
                  id={writeId}
                  aria-describedby={writeId + '-warning'}
                  checked={settings.read_only === false}
                  disabled={saving}
                  onCheckedChange={(enabled) => updateSettings({ ...settings, read_only: !enabled })}
                />
              </div>
              <p
                id={writeId + '-warning'}
                className="flex items-start gap-2 text-xs leading-relaxed text-muted-foreground"
              >
                <TriangleAlert aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
                When enabled, every bot using this connection can post comments, create files and
                overwrite existing content wherever Drive permits.
              </p>
            </div>
          )}
          {provider.plugin === 'google_drive' && (
            <p className="text-sm leading-relaxed text-muted-foreground">
              Tanuki checks watched files and folders every minute. Leave the delegated user blank to use
              the service account directly.
            </p>
          )}
          <Fields
            schema={driveAccess ? { ...schema, properties: otherFields } : schema}
            bots={workspace.bots}
            value={settings}
            onChange={updateSettings}
          />
        </section>
      )}
      {existing && existing.bots.length > 0 && (
        <p className="text-sm text-muted-foreground">
          Changes apply to {existing.bots.length} assigned {existing.bots.length === 1 ? 'bot' : 'bots'}.
        </p>
      )}
      {error && <Notice error={error} />}
      <div className="flex items-center gap-3">
        <Button disabled={saving} type="submit">
          {saving ? 'Saving…' : existing ? 'Save changes' : 'Create connection'}
        </Button>
        {saved && (
          <span role="status" className="text-sm text-success">
            Saved
          </span>
        )}
      </div>
    </form>
  )
}
