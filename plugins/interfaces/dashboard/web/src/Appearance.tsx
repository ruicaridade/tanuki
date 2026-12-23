import { useState } from 'react'
import { Monitor, Sun, Moon, RefreshCw, LogOut } from 'lucide-react'
import { Label } from '@/components/ui/label'
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group'
import { Separator } from '@/components/ui/separator'
import { Button } from '@/components/ui/button'
import { client, hasToken, setToken, type Workspace } from './api'
import { Dialog } from './ui/Dialog'
import { getAppearance, setAppearance, modes, palettes } from './theme'

const icons = { Light: Sun, Dark: Moon, System: Monitor }
const signOut = async (logoutPath: string | null) => {
  setToken('')
  client.clear()
  const ended = await import('./auth').then((auth) => auth.endProviderSession()).catch(() => false)
  if (ended) {
    return
  }
  const destination = new URL(logoutPath ?? location.pathname, location.origin)
  location.replace(destination.origin === location.origin ? destination.href : location.origin)
}

type Props = { workspace: Workspace; onClose: () => void }
export const Appearance = ({ workspace, onClose }: Props) => {
  const { user, logout_path: logoutPath } = workspace
  const [{ mode, palette }, refresh] = useState(getAppearance)
  return (
    <Dialog title="Account and appearance" onClose={onClose}>
      <div className="grid grid-cols-1 gap-5">
        <div className="flex items-center gap-2 rounded-lg bg-sidebar p-3">
          <div className="min-w-0 flex-1">
            <p className="truncate font-medium" title={user.email}>
              {user.email}
            </p>
            <small>{user.admin ? 'Administrator' : 'Member'}</small>
          </div>
          {(hasToken() || logoutPath) && (
            <Button variant="outline" size="sm" onClick={() => void signOut(logoutPath)}>
              <LogOut />
              Sign out
            </Button>
          )}
        </div>
        <fieldset className="min-w-0">
          <legend className="mb-3 text-sm font-medium">Mode</legend>
          <RadioGroup
            aria-label="Mode"
            value={mode}
            onValueChange={(value) => {
              setAppearance('tanuki-theme', value)
              refresh(getAppearance())
            }}
            className="grid-cols-3 gap-1 rounded-lg bg-muted p-1"
          >
            {modes.map((name) => {
              const Icon = icons[name]
              return (
                <Label
                  key={name}
                  className="relative flex cursor-pointer items-center justify-center gap-1.5 rounded-md p-2 text-xs text-muted-foreground has-focus-visible:ring-2 has-focus-visible:ring-ring has-[[aria-checked=true]]:bg-card has-[[aria-checked=true]]:text-foreground has-[[aria-checked=true]]:shadow-sm sm:text-sm"
                >
                  <RadioGroupItem
                    value={name}
                    className="absolute inset-0 size-full opacity-0"
                    aria-label={name}
                  />
                  <Icon className="size-4" />
                  {name}
                </Label>
              )
            })}
          </RadioGroup>
        </fieldset>
        <Separator />
        <fieldset className="min-w-0">
          <legend className="mb-3 text-sm font-medium">Color theme</legend>
          <RadioGroup
            aria-label="Color theme"
            value={palette}
            onValueChange={(value) => {
              setAppearance('tanuki-palette', value)
              refresh(getAppearance())
            }}
            className="grid-cols-2"
          >
            {palettes.map((name) => (
              <Label
                key={name}
                className="cursor-pointer rounded-xl border p-2 hover:border-ring/60 has-[[aria-checked=true]]:border-primary has-[[aria-checked=true]]:ring-1 has-[[aria-checked=true]]:ring-primary"
              >
                <span
                  aria-hidden
                  data-preview=""
                  data-palette={name.toLowerCase()}
                  className="flex h-20 overflow-hidden rounded-md border bg-background"
                >
                  <span className="flex w-1/3 flex-col gap-1.5 border-r bg-sidebar p-2">
                    <span className="mb-1 size-3 rounded-full bg-primary" />
                    <span className="h-1.5 rounded-full bg-primary/50" />
                    <span className="h-1.5 rounded-full bg-muted-foreground/25" />
                    <span className="h-1.5 rounded-full bg-muted-foreground/25" />
                  </span>
                  <span className="flex flex-1 flex-col gap-2 p-2.5">
                    <span className="h-2 w-2/3 rounded-full bg-foreground" />
                    <span className="h-5 rounded-sm border bg-card" />
                    <span className="ml-auto h-3 w-1/2 rounded-sm bg-primary" />
                  </span>
                </span>
                <span className="flex items-center justify-between px-1 pb-1">
                  {name}
                  <RadioGroupItem value={name} aria-label={name} />
                </span>
              </Label>
            ))}
          </RadioGroup>
        </fieldset>
        <p className="text-xs text-muted-foreground">Appearance settings are saved in this browser.</p>
        <Separator />
        <Button
          variant="outline"
          onClick={() => {
            void client.invalidateQueries()
            onClose()
          }}
        >
          <RefreshCw />
          Refresh workspace
        </Button>
      </div>
    </Dialog>
  )
}
