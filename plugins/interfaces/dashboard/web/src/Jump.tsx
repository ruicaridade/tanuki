import { safely } from '@/extensions/loader'
import { Command } from 'cmdk'
import { ArrowUpRight, Plus, Search, type LucideIcon } from 'lucide-react'
import { Dialog, DialogContent, DialogTitle } from '@/components/ui/dialog'
import { extensionsFor } from './extensions/registry'
import { type Workspace } from './api'
import { go, href } from './navigation'
import { Portrait } from './ui/Portrait'

type Props = {
  workspace: Workspace
  routes: { key: string; title: string; icon: LucideIcon }[]
  onClose: () => void
}

export const Jump = ({ workspace, routes, onClose }: Props) => {
  const open = (...path: string[]) => {
    onClose()
    if (window.dispatchEvent(new Event('tanuki:jump', { cancelable: true }))) {
      go(...path)
    }
  }
  return (
    <Dialog open onOpenChange={onClose}>
      <DialogContent aria-describedby={undefined} className="overflow-hidden p-0">
        <DialogTitle className="sr-only">Quick search</DialogTitle>
        <Command
          loop
          className="[&_[cmdk-item]]:flex [&_[cmdk-item]]:cursor-pointer [&_[cmdk-item]]:items-center [&_[cmdk-item]]:gap-3 [&_[cmdk-item]]:rounded-md [&_[cmdk-item]]:px-3 [&_[cmdk-item]]:py-2.5 [&_[cmdk-item][data-selected=true]]:bg-accent [&_svg]:size-4 [&_[cmdk-group-heading]]:px-3 [&_[cmdk-group-heading]]:py-2 [&_[cmdk-group-heading]]:text-xs [&_[cmdk-group-heading]]:text-muted-foreground"
        >
          <div className="flex items-center gap-3 border-b px-5">
            <Search aria-hidden />
            <Command.Input
              placeholder="Find a bot or jump to a page…"
              className="h-14 flex-1 pr-6 outline-none"
            />
          </div>
          <Command.List className="max-h-[60dvh] overflow-auto p-2">
            <Command.Empty className="p-6 text-center text-muted-foreground">
              No results found.
            </Command.Empty>
            <Command.Group heading="Workspace">
              {routes.map(({ title, key, icon: Icon }) => (
                <Command.Item key={key} value={title} onSelect={() => open(key)}>
                  <Icon />
                  {title}
                  <ArrowUpRight className="ml-auto text-muted-foreground" />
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
                  value={'profile ' + bot.display_name + ' ' + bot.name}
                  onSelect={() => open('bots', bot.name)}
                >
                  <Portrait bot={bot} size={28} />
                  <span className="truncate">{bot.display_name}</span>
                  <small className="truncate">@{bot.name}</small>
                </Command.Item>
              ))}
            </Command.Group>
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
