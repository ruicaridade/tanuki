import { useState } from 'react'
import { useMutation } from '@tanstack/react-query'
import { type Bot } from '@/api'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { CardSkeleton } from '@/ui/Loading'
import { Notice } from '@/ui/Notice'
import { AppCard } from './AppCard'
import { ruleName, setRules, useApps, useSwitchedOff } from './api'

export const AppsPanel = ({ bot }: { bot: Bot }) => {
  const [app, setApp] = useState('')
  const query = useApps(bot)
  const switchedOff = useSwitchedOff(bot)
  const add = useMutation({
    mutationFn: (name: string) =>
      setRules(bot, { [ruleName(name, 'read')]: 'approval', [ruleName(name, 'write')]: 'approval' }),
    onSuccess: () => setApp(''),
  })
  const switchOn = useMutation({
    mutationFn: (tools: string[]) =>
      setRules(bot, Object.fromEntries(tools.map((tool) => [tool, 'allow' as const]))),
  })
  const found = query.data

  if (!found) {
    return query.error ? (
      <Notice error={query.error} retry={() => void query.refetch()} />
    ) : (
      <CardSkeleton label="apps" />
    )
  }

  const error = add.error ?? switchOn.error ?? switchedOff.error
  const name = app.trim().toLowerCase()
  return (
    <div className="grid gap-4">
      <div>
        <h3 className="font-semibold">Apps</h3>
        <p className="mt-1 text-sm leading-relaxed text-muted-foreground">
          {bot.display_name} can use the apps you add here, under the accounts connected in Composio.
          Every other app stays off.
        </p>
      </div>
      {error && <Notice error={error} />}
      {found.problem && <Notice error={new Error(found.problem)} retry={() => void query.refetch()} />}
      {switchedOff.data && switchedOff.data.length > 0 && (
        <div className="flex flex-wrap items-center gap-3 rounded-xl border bg-card p-4">
          <p className="min-w-0 flex-1 basis-60 text-sm">
            {bot.display_name} can’t search or run Composio tools yet. Turning them on doesn’t open an
            app by itself.
          </p>
          <Button
            size="sm"
            disabled={switchOn.isPending}
            onClick={() => switchOn.mutate(switchedOff.data)}
          >
            Turn on Composio tools
          </Button>
        </div>
      )}
      {found.apps.map((item) => (
        <AppCard key={item.rules.app} bot={bot} app={item} mayConnect={found.may_connect} />
      ))}
      <form
        className="flex gap-2"
        onSubmit={(event) => {
          event.preventDefault()
          add.mutate(name)
        }}
      >
        <Input
          aria-label="App name in Composio"
          placeholder="App name in Composio, such as gmail"
          pattern="\s*[A-Za-z0-9][A-Za-z0-9_\-]*\s*"
          title="Composio’s name for the app, without spaces, such as googlesheets"
          value={app}
          onChange={(event) => setApp(event.target.value)}
        />
        <Button type="submit" disabled={add.isPending || !name}>
          Add app
        </Button>
      </form>
      {found.suggested.length > 0 && (
        <div className="flex flex-wrap items-center gap-2">
          <span className="text-sm text-muted-foreground">Connected in Composio:</span>
          {found.suggested.map((suggestion) => (
            <Button
              key={suggestion}
              size="sm"
              variant="outline"
              disabled={add.isPending}
              onClick={() => add.mutate(suggestion)}
            >
              Add {suggestion}
            </Button>
          ))}
        </div>
      )}
    </div>
  )
}
