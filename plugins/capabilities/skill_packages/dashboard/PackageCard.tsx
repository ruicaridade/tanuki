import { useMutation } from '@tanstack/react-query'
import {
  ExternalLink,
  KeyRound,
  LoaderCircle,
  MoreHorizontal,
  Package,
  RefreshCw,
  Trash2,
} from 'lucide-react'
import { useState } from 'react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card } from '@/components/ui/card'
import { Checkbox } from '@/components/ui/checkbox'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { Notice } from '@/ui/Notice'
import { SearchInput } from '@/ui/SearchInput'
import { dateTime, request } from '@/api'
import { packages, reload, type PackageSkill, type SkillPackage } from './api'
import { PackageDialog } from './PackageDialog'

export const PackageCard = ({ source }: { source: SkillPackage }) => {
  const [dialog, setDialog] = useState<'remove' | 'access'>()
  const [search, setSearch] = useState('')
  const [activeOnly, setActiveOnly] = useState(false)
  const path = packages + '/' + source.id
  const refresh = useMutation({
    mutationFn: () => request(path + '/refresh', 'POST', {}),
    onSuccess: reload,
  })
  const toggle = useMutation({
    mutationFn: (skill: PackageSkill) =>
      request(path + '/skills/' + encodeURIComponent(skill.name), 'PATCH', {
        revision: source.revision,
        enabled: !skill.enabled,
      }),
    onSettled: reload,
  })
  const checking = source.refreshing || refresh.isPending
  const action = source.available_revision ? 'Install update' : 'Check and update'
  const enabled = source.skills.filter((skill) => skill.enabled).length
  const visible = source.skills.filter(
    (skill) =>
      (!activeOnly || skill.enabled) &&
      (skill.name + ' ' + skill.description).toLowerCase().includes(search.trim().toLowerCase()),
  )
  return (
    <Card className="min-w-0 gap-0 overflow-hidden py-0 shadow-xs">
      <header className="flex flex-wrap items-center gap-3 p-4 sm:p-5">
        <div className="hidden size-10 items-center justify-center rounded-xl border bg-muted sm:flex">
          <Package aria-hidden className="size-5" />
        </div>
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <h2 className="wrap-anywhere">{source.name ?? source.repository}</h2>
            {source.revision && (
              <Badge variant="secondary" title={source.revision}>
                {source.version ?? source.revision.slice(0, 7)}
              </Badge>
            )}
            {source.available_revision && (
              <Badge title={source.available_revision}>
                {source.available_version ?? source.available_revision.slice(0, 7)} available
              </Badge>
            )}
          </div>
          <a
            className="text-xs text-muted-foreground hover:underline wrap-anywhere"
            href={
              'https://github.com/' +
              source.repository +
              (source.revision
                ? '/tree/' + source.revision + (source.directory ? '/' + source.directory : '')
                : '')
            }
            target="_blank"
            rel="noreferrer"
          >
            {source.repository}
            {source.directory && '/' + source.directory}{' '}
            <ExternalLink className="inline size-3" aria-hidden />
          </a>
        </div>
        <Button
          size="sm"
          variant={source.available_revision ? 'default' : 'outline'}
          disabled={checking}
          aria-label={action}
          onClick={() => refresh.mutate()}
        >
          {checking ? <LoaderCircle className="animate-spin" /> : <RefreshCw />}
          <span className="hidden sm:inline">{checking ? 'Checking…' : action}</span>
        </Button>
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button variant="ghost" size="icon-sm" aria-label="Package actions">
              <MoreHorizontal />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            <DropdownMenuItem onSelect={() => setDialog('access')}>
              <KeyRound />
              {source.authenticated ? 'Replace token' : 'Add token'}
            </DropdownMenuItem>
            <DropdownMenuItem variant="destructive" onSelect={() => setDialog('remove')}>
              <Trash2 />
              Remove package
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </header>
      <div className="grid gap-2 px-4 pb-4 text-xs text-muted-foreground sm:px-5" role="status">
        <p>
          {checking
            ? 'Checking GitHub…'
            : source.checked_at
              ? 'Last checked ' + dateTime(source.checked_at)
              : 'Waiting for GitHub'}{' '}
          · Checked hourly · {source.releases_only ? 'GitHub Releases' : 'Default branch'}
        </p>
        {source.skipped > 0 && (
          <p>Skipped {source.skipped} linked folders. Only files inside this package can be imported.</p>
        )}
        {source.error && (
          <p className="text-sm text-destructive">
            {source.error} {source.revision && 'Your previous version is still in use.'}
          </p>
        )}
        {(refresh.error || toggle.error) && <Notice error={refresh.error ?? toggle.error} />}
      </div>
      {source.skills.length > 0 && (
        <>
          <div className="flex flex-wrap items-center gap-3 border-y bg-muted/40 px-4 py-3 sm:px-5">
            <p className="mr-auto text-sm font-medium tabular-nums">
              {enabled} of {source.skills.length} enabled
            </p>
            <Button
              size="sm"
              variant={activeOnly ? 'secondary' : 'ghost'}
              aria-pressed={activeOnly}
              onClick={() => setActiveOnly(!activeOnly)}
            >
              Enabled only
            </Button>
            <SearchInput
              className="basis-full sm:max-w-64 sm:basis-auto"
              aria-label="Search skills"
              placeholder="Search skills…"
              value={search}
              onChange={(event) => setSearch(event.target.value)}
            />
          </div>
          <div className="divide-y">
            {visible.map((skill) => (
              <label
                key={skill.name}
                className="flex cursor-pointer items-start gap-3 px-4 py-4 hover:bg-muted/40 sm:px-5"
              >
                <Checkbox
                  className="mt-0.5"
                  aria-label={skill.name}
                  checked={skill.enabled}
                  disabled={toggle.isPending}
                  onCheckedChange={() => toggle.mutate(skill)}
                />
                <span className="grid min-w-0 gap-1 text-sm wrap-anywhere">
                  <span className="font-medium">{skill.name}</span>
                  <span className="leading-relaxed text-muted-foreground">{skill.description}</span>
                </span>
              </label>
            ))}
            {!visible.length && <Notice>No skills match your filters.</Notice>}
          </div>
        </>
      )}
      {dialog && (
        <PackageDialog
          existing={source}
          remove={dialog === 'remove'}
          close={() => setDialog(undefined)}
        />
      )}
    </Card>
  )
}
