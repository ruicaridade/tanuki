import { useState } from 'react'
import { useMutation } from '@tanstack/react-query'
import { Search, Trash2 } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { request } from '../api'
import { Notice } from '../ui/Notice'
import { saveSettings, serverPath, type McpServer, type McpTool } from './settings'

type Props = { server?: McpServer; onDone: () => void }

export const McpServerForm = ({ server, onDone }: Props) => {
  const [name, setName] = useState(server?.name ?? '')
  const [url, setUrl] = useState(server?.url ?? '')
  const [token, setToken] = useState('')
  const [found, setFound] = useState<McpTool[]>(server?.tools ?? [])
  const [chosen, setChosen] = useState<McpTool[]>(server?.tools ?? [])
  const lookUp = useMutation({
    mutationFn: () =>
      request<McpTool[]>('/settings/mcp-servers/tools', 'POST', { name, url, token: token || null }),
    onSuccess: (tools) => {
      setFound(tools)
      setChosen(
        found.length ? chosen.filter((tool) => tools.some((other) => other.name === tool.name)) : tools,
      )
    },
  })
  const save = useMutation({
    mutationFn: () =>
      server
        ? saveSettings(serverPath(name), 'PUT', { url, tools: chosen })
        : saveSettings('/mcp-servers', 'POST', { name, url, tools: chosen }),
    onSuccess: onDone,
  })
  const remove = useMutation({
    mutationFn: () => saveSettings(serverPath(name), 'DELETE'),
    onSuccess: onDone,
  })
  const pending = lookUp.isPending || save.isPending || remove.isPending
  const error = lookUp.error ?? save.error ?? remove.error
  const isChosen = (tool: McpTool) => chosen.some((other) => other.name === tool.name)
  return (
    <form
      className="grid gap-4"
      onSubmit={(event) => {
        event.preventDefault()
        if (found.length) {
          save.mutate()
        } else {
          lookUp.mutate()
        }
      }}
    >
      {!server && (
        <Label>
          Name
          <Input
            required
            pattern="[a-z][a-z0-9_]*"
            maxLength={50}
            title="Lowercase letters, numbers and underscores"
            autoComplete="off"
            value={name}
            onChange={(event) => setName(event.target.value)}
          />
        </Label>
      )}
      <Label>
        Address
        <Input
          required
          type="url"
          pattern="https://.*"
          title="An address that starts with https://"
          placeholder="https://mcp.example.com/mcp"
          value={url}
          onChange={(event) => setUrl(event.target.value)}
        />
      </Label>
      <Label>
        Token to list its tools
        <Input
          type="password"
          autoComplete="off"
          placeholder="Optional, not saved"
          value={token}
          onChange={(event) => setToken(event.target.value)}
        />
      </Label>
      {found.length > 0 && (
        <fieldset className="min-w-0" disabled={pending}>
          <legend className="mb-2 text-sm font-medium">
            Tools ({chosen.length} of {found.length})
          </legend>
          <div className="grid max-h-72 overflow-y-auto rounded-lg border *:border-border [&>*+*]:border-t">
            {found.map((tool) => (
              <Label
                key={tool.name}
                className="flex cursor-pointer items-start gap-2.5 px-3 py-2 font-normal"
              >
                <Checkbox
                  className="mt-0.5"
                  checked={isChosen(tool)}
                  onCheckedChange={(checked) =>
                    setChosen(
                      checked === true
                        ? [...chosen, tool]
                        : chosen.filter((other) => other.name !== tool.name),
                    )
                  }
                />
                <span className="min-w-0 flex-1">
                  <span className="block wrap-anywhere">{tool.name}</span>
                  <span className="line-clamp-2 text-xs text-muted-foreground">{tool.description}</span>
                </span>
                {tool.read_only && <span className="text-xs text-muted-foreground">Only reads</span>}
              </Label>
            ))}
          </div>
        </fieldset>
      )}
      {lookUp.isSuccess && !found.length && (
        <p className="text-muted-foreground">This server lists no tools.</p>
      )}
      {error && <Notice error={error} />}
      <div className="flex items-center gap-2">
        {server && (
          <Button
            type="button"
            variant="ghost"
            className="text-destructive hover:text-destructive"
            disabled={pending}
            onClick={() => remove.mutate()}
          >
            <Trash2 />
            Delete
          </Button>
        )}
        <Button
          type="button"
          variant="outline"
          className="ml-auto"
          hidden={!found.length}
          disabled={pending}
          onClick={() => lookUp.mutate()}
        >
          <Search />
          Look again
        </Button>
        <Button disabled={pending || (found.length > 0 && !chosen.length)}>
          {lookUp.isPending
            ? 'Looking…'
            : save.isPending
              ? 'Saving…'
              : !found.length
                ? 'Find tools'
                : server
                  ? 'Save changes'
                  : 'Add server'}
        </Button>
      </div>
    </form>
  )
}
