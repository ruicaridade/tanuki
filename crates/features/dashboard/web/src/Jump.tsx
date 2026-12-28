import { safely } from '@/extensions/loader'
import { useQuery } from '@tanstack/react-query'
import { Command } from 'cmdk'
import { Plus, UsersRound } from 'lucide-react'
import { Dialog, DialogContent, DialogTitle } from '@/components/ui/dialog'
import { conversationPaths, extensionsFor } from './extensions/registry'
import type { Page } from './extensions/types'
import { type Workspace } from './api'
import { go, href } from './navigation'
import { teamsQuery } from './teams/teams'
import { Portrait } from './ui/Portrait'

type Props = {
  workspace: Workspace
  routes: Page[]
  letters: Map<string, string>
  onClose: () => void
}

export const Jump = ({ workspace, routes, letters, onClose }: Props) => {
  const teams = useQuery(teamsQuery)
  const paths = conversationPaths(routes)
  const listed = routes.filter((page) => !page.conversations)
  const open = (...path: string[]) => {
    onClose()
    if (window.dispatchEvent(new Event('tanuki:jump', { cancelable: true }))) {
      go(...path)
    }
  }
  return (
    <Dialog open onOpenChange={onClose}>
      <DialogContent
        aria-describedby={undefined}
        showCloseButton={false}
        className="overflow-hidden p-0 sm:max-w-[44rem]"
      >
        <DialogTitle className="sr-only">Quick search</DialogTitle>
        <Command
          loop
          className="[&_[cmdk-group-heading]]:px-3 [&_[cmdk-group-heading]]:pt-3 [&_[cmdk-group-heading]]:pb-1.5 [&_[cmdk-group-heading]]:text-xs [&_[cmdk-group-heading]]:font-medium [&_[cmdk-group-heading]]:text-muted-foreground [&_[cmdk-item]]:flex [&_[cmdk-item]]:h-10 [&_[cmdk-item]]:cursor-pointer [&_[cmdk-item]]:items-center [&_[cmdk-item]]:gap-3 [&_[cmdk-item]]:rounded-lg [&_[cmdk-item]]:px-3 [&_[cmdk-item][data-selected=true]]:bg-accent [&_[cmdk-item]>svg]:size-4 [&_[cmdk-item]>svg]:shrink-0 [&_[cmdk-item]>svg]:text-muted-foreground"
        >
          <Command.Input
            placeholder="Search bots and pages, or run a command…"
            className="h-14 w-full border-b bg-transparent px-5 text-[1rem] outline-none placeholder:text-muted-foreground/70 md:text-base"
          />
          <Command.List className="max-h-[min(60dvh,26rem)] overflow-auto p-1.5 pt-0">
            <Command.Empty className="p-6 text-center text-muted-foreground">
              No results found.
            </Command.Empty>
            <Command.Group heading="Go to">
              {listed.map(({ title, key, icon: Icon }) => (
                <Command.Item key={key} value={title} onSelect={() => open(key)}>
                  <Icon />
                  {title}
                  {letters.has(key) && (
                    <span className="ml-auto flex items-center gap-1 text-xs text-muted-foreground">
                      <kbd>G</kbd> then <kbd>{letters.get(key)}</kbd>
                    </span>
                  )}
                </Command.Item>
              ))}
              <Command.Item onSelect={() => open('bots', 'new', 'create')}>
                <Plus />
                New bot
              </Command.Item>
            </Command.Group>
            <Command.Group heading="Bots">
              {workspace.bots.map((bot) => (
                <Command.Item
                  key={bot.id}
                  value={'message ' + bot.display_name + ' ' + bot.name}
                  onSelect={() => open(...paths.bot(bot.name))}
                >
                  <Portrait bot={bot} size={20} />
                  <span className="truncate">{bot.display_name}</span>
                  <small className="ml-auto truncate">@{bot.name}</small>
                </Command.Item>
              ))}
            </Command.Group>
            {!!teams.data?.length && (
              <Command.Group heading="Teams">
                {teams.data.map((team) => (
                  <Command.Item
                    key={team.name}
                    value={'team ' + team.name}
                    onSelect={() => open(...paths.team(team.name))}
                  >
                    <UsersRound />
                    <span className="truncate">{team.name}</span>
                  </Command.Item>
                ))}
              </Command.Group>
            )}
            {extensionsFor(workspace).flatMap(({ name, extension }) =>
              safely(name, () => extension.commands?.(workspace) ?? [], []).map(
                ({ group, items }) =>
                  items.length > 0 && (
                    <Command.Group key={name + group} heading={group}>
                      {items.map(({ title, icon: Icon, path }) => (
                        <Command.Item
                          key={href(...path)}
                          value={title + ' ' + href(...path)}
                          onSelect={() => open(...path)}
                        >
                          <Icon />
                          <span className="truncate">{title}</span>
                        </Command.Item>
                      ))}
                    </Command.Group>
                  ),
              ),
            )}
          </Command.List>
        </Command>
      </DialogContent>
    </Dialog>
  )
}
