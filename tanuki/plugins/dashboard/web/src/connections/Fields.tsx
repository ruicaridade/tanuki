import { useId, useState } from 'react'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Checkbox } from '@/components/ui/checkbox'
import { Label } from '@/components/ui/label'
import { SelectItem } from '@/components/ui/select'
import { Textarea } from '@/components/ui/textarea'
import { SelectField } from '@/ui/SelectField'
import { label, type Bot } from '../api'
import type { FieldSchema, Values } from './api'

type FieldsProps = {
  schema: FieldSchema
  definitions?: FieldSchema['$defs']
  bots: Bot[]
  value: Values
  onChange: (next: Values) => void
}

const names: Record<string, string> = {
  bot_id: 'Bot',
  app_id: 'App ID',
  api_key: 'API key',
  client_id: 'Client ID',
  base_url: 'Server URL',
  private_key_id: 'Private key ID',
  client_email: 'Service account email',
  drives: 'Shared drive IDs',
  subject: 'Delegated user email',
  all_drives: 'Allow all drives',
  notifications: 'Use Google Workspace push instead of polling',
  read_only: 'Read only',
  env: 'Environment',
}

const resolve = (schema: FieldSchema, definitions: FieldSchema['$defs']) => {
  const field = schema.anyOf?.find((part) => part.type !== 'null') ?? schema
  const key = field.$ref?.split('/').pop()
  return key ? (definitions?.[key] ?? field) : field
}
const objectValue = (value: unknown): value is Values =>
  typeof value === 'object' && value !== null && !Array.isArray(value)

export const Fields = ({ schema, definitions = schema.$defs, bots, value, onChange }: FieldsProps) => {
  const prefix = useId()
  return (
    <div className="grid min-w-0 gap-5">
      {Object.entries(schema.properties ?? {}).map(([key, property]) => {
        const field = resolve(property, definitions)
        const id = prefix + key
        const required = schema.required?.includes(key) ?? false
        const current = Object.hasOwn(value, key) ? value[key] : property.default
        const set = (next: unknown) => onChange({ ...value, [key]: next })
        const title = names[key] ?? label(key)
        const hint = property.description ?? field.description
        const optional = !required && (property.default === null || property.default === undefined)
        const text = typeof current === 'string' || typeof current === 'number' ? String(current) : ''
        const nullableList =
          field.type === 'array' && property.anyOf?.some((part) => part.type === 'null')
        const toggle = field.type === 'boolean' || field.type === 'object'
        const enabled = field.type === 'object' ? objectValue(current) || required : current === true
        const choices =
          key === 'bot_id' && field.format === 'uuid'
            ? bots.map((bot) => ({ id: bot.id, title: bot.display_name }))
            : field.enum?.map((item) => ({ id: item, title: item }))
        return (
          <div key={key} className="grid min-w-0 gap-2">
            <Label htmlFor={id} className="flex flex-wrap items-center gap-2">
              {toggle && (
                <Checkbox
                  id={id}
                  disabled={field.type === 'object' && required}
                  checked={enabled}
                  onCheckedChange={(checked) =>
                    set(field.type === 'boolean' ? checked : checked ? {} : null)
                  }
                />
              )}
              {title}
              {optional && !toggle && (
                <span className="text-xs font-normal text-muted-foreground">Optional</span>
              )}
            </Label>
            {field.type === 'object' ? (
              enabled && (
                <div className="border-l pl-4">
                  <Fields
                    schema={field}
                    definitions={definitions}
                    bots={bots}
                    value={objectValue(current) ? current : {}}
                    onChange={set}
                  />
                </div>
              )
            ) : field.type === 'boolean' ? null : choices ? (
              <SelectField
                aria-label={title}
                required={required}
                value={text}
                placeholder={'Choose ' + title.toLowerCase()}
                onValueChange={set}
              >
                {choices.map((choice) => (
                  <SelectItem key={choice.id} value={choice.id}>
                    {choice.title}
                  </SelectItem>
                ))}
              </SelectField>
            ) : key === 'private_key' && text.includes('-----END ') ? (
              <div className="flex items-center justify-between gap-3 text-sm">
                <span role="status">Private key loaded</span>
                <Button type="button" variant="outline" size="sm" onClick={() => set('')}>
                  Replace key
                </Button>
              </div>
            ) : key === 'private_key' || field.type === 'array' ? (
              <Textarea
                id={id}
                aria-describedby={hint ? id + '-hint' : undefined}
                autoComplete="off"
                spellCheck={false}
                disabled={nullableList && (current === null || current === undefined)}
                rows={3}
                placeholder={
                  field.type === 'array'
                    ? 'One per line or separated by commas'
                    : 'Paste the full PEM block, including line breaks'
                }
                required={required}
                className="font-mono text-xs"
                value={Array.isArray(current) ? current.join('\n') : text}
                onChange={(event) => set(event.target.value)}
              />
            ) : (
              <Input
                id={id}
                aria-describedby={hint ? id + '-hint' : undefined}
                type={
                  field.format === 'password'
                    ? 'password'
                    : field.format === 'uri'
                      ? 'url'
                      : field.type === 'integer'
                        ? 'number'
                        : 'text'
                }
                autoComplete={field.format === 'password' ? 'new-password' : 'off'}
                spellCheck={false}
                required={required}
                value={text}
                minLength={field.minLength}
                maxLength={field.maxLength}
                min={field.minimum}
                onChange={(event) => set(event.target.value)}
              />
            )}
            {nullableList && (
              <Label className="flex items-center gap-2">
                <Checkbox
                  checked={current === undefined || current === null}
                  onCheckedChange={(checked) => set(checked ? null : [])}
                />
                Allow all {title.toLowerCase()}
              </Label>
            )}
            {hint && (
              <p
                id={id + '-hint'}
                className="text-xs leading-relaxed text-muted-foreground wrap-anywhere"
              >
                {hint}
              </p>
            )}
          </div>
        )
      })}
    </div>
  )
}

export const collect = (schema: FieldSchema, values: Values, definitions = schema.$defs): Values => {
  const result: Values = {}
  for (const [name, property] of Object.entries(schema.properties ?? {})) {
    const field = resolve(property, definitions)
    const value = values[name]
    if (value === undefined || value === null || (value === '' && field.type !== 'array')) {
      continue
    }
    if (field.type === 'array' && typeof value === 'string') {
      result[name] = value
        .split(/[,\n]/)
        .map((item) => item.trim())
        .filter(Boolean)
    } else if (field.type === 'integer') {
      result[name] = Number(value)
    } else if (field.type === 'object' && objectValue(value)) {
      result[name] = collect(field, value, definitions)
    } else {
      result[name] = value
    }
  }
  return result
}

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
