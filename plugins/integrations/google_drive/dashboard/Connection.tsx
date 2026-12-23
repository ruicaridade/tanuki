import { useId, useState } from 'react'
import { TriangleAlert } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Label } from '@/components/ui/label'
import { Switch } from '@/components/ui/switch'
import { Input } from '@/components/ui/input'
import { Fields, objectValue } from '@/connections/Fields'
import type { Values } from '@/connections/api'
import type { SettingsProps } from '@/extensions/types'
export const DriveKey = ({ onChange }: { onChange: (value: Values) => void }) => {
  const [error, setError] = useState('')
  return (
    <div className="grid gap-2">
      <Label>
        Import a service account key
        <Input
          type="file"
          accept=".json,application/json"
          onChange={async (event) => {
            const file = event.target.files?.[0]
            if (!file) {
              return
            }
            setError('')
            try {
              if (file.size > 100000) {
                throw new Error()
              }
              const content: unknown = JSON.parse(await file.text())
              if (
                !objectValue(content) ||
                content.type !== 'service_account' ||
                typeof content.client_email !== 'string' ||
                typeof content.private_key_id !== 'string' ||
                typeof content.private_key !== 'string'
              ) {
                throw new Error()
              }
              onChange({
                client_email: content.client_email,
                private_key_id: content.private_key_id,
                private_key: content.private_key,
              })
            } catch {
              onChange({})
              setError('Choose a Google service account JSON file.')
            }
          }}
        />
      </Label>
      {error && (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      )}
    </div>
  )
}

export const Settings = ({ schema, settings, bots, saving, updateSettings }: SettingsProps) => {
  const { read_only: readOnly, ...otherFields } = schema.properties ?? {}
  const driveAccess = readOnly?.type === 'boolean'
  const writeId = useId()
  return (
    <>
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
            When enabled, every bot using this connection can post comments, create files and overwrite
            existing content wherever Drive permits.
          </p>
        </div>
      )}
      {
        <p className="text-sm leading-relaxed text-muted-foreground">
          Tanuki checks watched files and folders every minute. Leave the delegated user blank to use the
          service account directly.
        </p>
      }
      <Fields
        schema={driveAccess ? { ...schema, properties: otherFields } : schema}
        bots={bots}
        value={settings}
        onChange={updateSettings}
      />
    </>
  )
}
export const Summary = ({ settings, edit }: { settings: Values; edit: () => void }) => (
  <div className="grid gap-2 rounded-lg border p-3 text-sm">
    <span>
      {settings.read_only ? 'Read only' : 'Read and write'} ·{' '}
      {settings.notifications ? 'Google Workspace push' : 'Checks every minute'}
    </span>
    {!settings.notifications && (
      <p className="text-muted-foreground">
        File triggers work automatically. Comments, replies, approvals and permissions need Google
        Workspace push.
      </p>
    )}
    <Button type="button" variant="outline" size="sm" onClick={edit}>
      Connection settings
    </Button>
  </div>
)
