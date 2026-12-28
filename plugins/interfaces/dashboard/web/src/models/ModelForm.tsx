import { useId, useState } from 'react'
import { useMutation } from '@tanstack/react-query'
import { Trash2 } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { SelectItem } from '@/components/ui/select'
import { Switch } from '@/components/ui/switch'
import { label, request } from '../api'
import { levelName, usual } from '../thinking'
import { Notice } from '../ui/Notice'
import { SelectField } from '../ui/SelectField'
import { modelPath, refreshModels, type Model, type ModelDraft, type Provider } from './models'

const longList = 40
type Props = { model?: Model; providers: Provider[]; onDone: () => void }

export const ModelForm = ({ model, providers, onDone }: Props) => {
  const suggestions = useId()
  const usable = providers.filter(
    (provider) => provider.unlisted || provider.models.length > 0 || provider.runtime === model?.runtime,
  )
  const [draft, setDraft] = useState<ModelDraft>({
    name: model?.name ?? '',
    description: model?.description ?? '',
    runtime: model?.runtime ?? usable[0]?.runtime ?? '',
    provider_model: model?.provider_model ?? '',
    thinking: model?.thinking ?? null,
    default_thinking: model?.default_thinking ?? null,
  })
  const [preferred, setPreferred] = useState(model?.default ?? false)
  const update = (changes: Partial<ModelDraft>) => setDraft({ ...draft, ...changes })
  const provider = providers.find((item) => item.runtime === draft.runtime)
  const listed = provider?.models ?? []
  const choice = listed.find((item) => item.model_id === draft.provider_model)
  const levels = choice?.thinking ?? draft.thinking ?? []
  const kept = levels.filter((level) => draft.thinking?.includes(level) ?? true)
  const chosen =
    draft.default_thinking && kept.includes(draft.default_thinking) ? draft.default_thinking : null
  const own =
    choice?.default_thinking && kept.includes(choice.default_thinking) ? choice.default_thinking : null
  const choose = (id: string) => {
    const next = listed.find((item) => item.model_id === id)
    const untouched = !draft.name || draft.name === choice?.name
    update({
      provider_model: id,
      thinking: null,
      default_thinking: null,
      ...(next && untouched && { name: next.name }),
      ...(next &&
        (!draft.description || draft.description === choice?.summary) && {
          description: next.summary,
        }),
    })
  }
  const save = useMutation({
    mutationFn: async () => {
      const body = {
        ...draft,
        thinking: choice && kept.length === levels.length ? null : kept.length ? kept : draft.thinking,
        default_thinking: chosen,
      }
      const saved = await request<Model[]>(
        model ? modelPath(model) : '/models',
        model ? 'PUT' : 'POST',
        body,
      )
      const found = saved.find((item) =>
        model ? item.id === model.id : item.name === draft.name.trim(),
      )
      if (preferred && found && !found.default) {
        await request('/models/default', 'PUT', { model_id: found.id })
      }
    },
    onSuccess: onDone,
    onSettled: refreshModels,
  })
  const remove = useMutation({
    mutationFn: async () => {
      if (model) {
        await request(modelPath(model), 'DELETE')
      }
    },
    onSuccess: async () => {
      onDone()
      await refreshModels()
    },
  })
  const pending = save.isPending || remove.isPending
  if (!usable.length) {
    return <p className="text-muted-foreground">No worker has connected yet. Its models show up here.</p>
  }
  return (
    <form
      className="grid gap-4"
      onSubmit={(event) => {
        event.preventDefault()
        save.mutate()
      }}
    >
      <Label>
        Provider
        <SelectField
          aria-label="Provider"
          value={draft.runtime}
          disabled={pending}
          onValueChange={(runtime) =>
            update({ runtime, provider_model: '', thinking: null, default_thinking: null })
          }
        >
          {usable.map(({ runtime }) => (
            <SelectItem key={runtime} value={runtime}>
              {label(runtime)}
            </SelectItem>
          ))}
        </SelectField>
      </Label>
      <Label>
        Model
        {provider?.unlisted || listed.length > longList ? (
          <>
            <Input
              required
              list={suggestions}
              maxLength={200}
              autoComplete="off"
              placeholder={listed.length ? 'Choose or type a model ID' : 'Model ID'}
              value={draft.provider_model}
              onChange={(event) => choose(event.target.value)}
            />
            <datalist id={suggestions}>
              {listed.map((item) => (
                <option key={item.model_id} value={item.model_id}>
                  {item.name}
                </option>
              ))}
            </datalist>
          </>
        ) : (
          <SelectField
            aria-label="Model"
            required
            placeholder="Choose a model"
            value={draft.provider_model}
            disabled={pending}
            onValueChange={choose}
          >
            {listed.map((item) => (
              <SelectItem key={item.model_id} value={item.model_id}>
                {item.name}
              </SelectItem>
            ))}
            {draft.provider_model && !choice && (
              <SelectItem value={draft.provider_model}>{draft.provider_model}</SelectItem>
            )}
          </SelectField>
        )}
      </Label>
      <Label>
        Name
        <Input
          required
          maxLength={100}
          value={draft.name}
          onChange={(event) => update({ name: event.target.value })}
        />
      </Label>
      <Label>
        Description
        <Input
          maxLength={1000}
          placeholder="What it’s good at"
          value={draft.description}
          onChange={(event) => update({ description: event.target.value })}
        />
      </Label>
      {levels.length > 0 && (
        <>
          <fieldset className="grid gap-2" disabled={pending}>
            <legend className="mb-2 text-sm font-medium">Thinking levels</legend>
            <div className="flex flex-wrap gap-x-4 gap-y-2">
              {levels.map((level) => (
                <Label key={level} className="flex cursor-pointer items-center gap-2 font-normal">
                  <Checkbox
                    checked={kept.includes(level)}
                    onCheckedChange={(checked) =>
                      update({
                        thinking: levels.filter((item) =>
                          item === level ? checked === true : kept.includes(item),
                        ),
                      })
                    }
                  />
                  {levelName(level)}
                </Label>
              ))}
            </div>
          </fieldset>
          <Label>
            Default thinking
            <SelectField
              aria-label="Default thinking"
              value={chosen ?? usual}
              disabled={pending}
              onValueChange={(level) => update({ default_thinking: level === usual ? null : level })}
            >
              <SelectItem value={usual}>{own ? levelName(own) : 'Decided by the provider'}</SelectItem>
              {kept
                .filter((level) => level !== own)
                .map((level) => (
                  <SelectItem key={level} value={level}>
                    {levelName(level)}
                  </SelectItem>
                ))}
            </SelectField>
          </Label>
        </>
      )}
      <Label className="flex items-center justify-between gap-3">
        Default for bots
        <Switch
          checked={preferred}
          disabled={pending || model?.default}
          onCheckedChange={setPreferred}
        />
      </Label>
      {(save.error ?? remove.error) && <Notice error={save.error ?? remove.error} />}
      <div className="flex items-center gap-2">
        {model && !model.default && (
          <Button
            type="button"
            variant="ghost"
            className="text-destructive hover:text-destructive"
            disabled={pending || model.bots.length > 0}
            title={model.bots.length ? 'Used by ' + model.bots.join(', ') : undefined}
            onClick={() => remove.mutate()}
          >
            <Trash2 />
            Delete
          </Button>
        )}
        <Button className="ml-auto" disabled={pending || !draft.provider_model}>
          {save.isPending ? 'Saving…' : model ? 'Save changes' : 'Add model'}
        </Button>
      </div>
    </form>
  )
}
