import { Command } from 'cmdk'
import { Check, ChevronDown, Search } from 'lucide-react'
import { useState } from 'react'
import { Button } from '@/components/ui/button'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { timezone } from '@plugins/automation/workflows/dashboard/workflow'

const zones = Array.from(new Set([timezone, 'UTC', ...Intl.supportedValuesOf('timeZone')]))

type Props = { zone: string; onChange: (zone: string) => void }
export const TimeZonePicker = ({ zone, onChange }: Props) => {
  const [open, setOpen] = useState(false)
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <Button
          type="button"
          variant="outline"
          className="w-full min-w-0 justify-between rounded-lg border-input font-normal"
          aria-label={'Time zone, ' + zone}
        >
          <span className="truncate">{zone}</span>
          <ChevronDown className="text-muted-foreground" />
        </Button>
      </PopoverTrigger>
      <PopoverContent
        align="start"
        collisionPadding={8}
        aria-label="Time zone"
        className="nowheel nodrag nopan w-(--radix-popover-trigger-width) min-w-56 overflow-hidden rounded-lg p-0"
      >
        <Command label="Time zone" loop defaultValue={zone}>
          <div className="flex items-center gap-2 border-b px-3">
            <Search className="size-4 text-muted-foreground" aria-hidden />
            <Command.Input
              placeholder="Search time zones…"
              className="h-10 w-full min-w-0 outline-none"
            />
          </div>
          <Command.List className="max-h-[min(16rem,calc(var(--radix-popover-content-available-height)-3rem))] overflow-auto overscroll-contain p-1">
            <Command.Empty className="p-4 text-center text-muted-foreground">
              No matching time zones.
            </Command.Empty>
            {open &&
              (zones.includes(zone) ? zones : [zone, ...zones]).map((name) => (
                <Command.Item
                  key={name}
                  value={name}
                  keywords={[name.replaceAll('_', ' ')]}
                  className="flex cursor-pointer items-center justify-between gap-2 rounded-md px-2 py-2 text-sm data-[selected=true]:bg-accent"
                  onSelect={() => {
                    onChange(name)
                    setOpen(false)
                  }}
                >
                  <span className="wrap-anywhere">{name}</span>
                  {name === zone && <Check className="size-4 shrink-0 text-primary" />}
                </Command.Item>
              ))}
          </Command.List>
        </Command>
      </PopoverContent>
    </Popover>
  )
}
