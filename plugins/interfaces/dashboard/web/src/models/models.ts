import { queryOptions } from '@tanstack/react-query'
import { client, keys, request } from '../api'

export type Choice = {
  model_id: string
  name: string
  summary: string
  thinking: string[]
  default_thinking: string | null
}
export type Provider = { runtime: string; unlisted: boolean; models: Choice[] }
export type Model = {
  id: string
  name: string
  description: string
  runtime: string
  provider_model: string
  thinking: string[] | null
  default_thinking: string | null
  default: boolean
  offered: boolean
  bots: string[]
}
export type ModelDraft = Pick<
  Model,
  'name' | 'description' | 'runtime' | 'provider_model' | 'thinking' | 'default_thinking'
>

const modelsKey = ['models']
export const modelsQuery = queryOptions({
  queryKey: [...modelsKey, 'list'],
  queryFn: () => request<Model[]>('/models'),
})
export const providersQuery = queryOptions({
  queryKey: [...modelsKey, 'providers'],
  queryFn: () => request<Provider[]>('/models/providers'),
})
export const modelPath = (model: Model) => '/models/' + encodeURIComponent(model.id)
export const refreshModels = () =>
  Promise.all([modelsKey, keys.workspace].map((queryKey) => client.invalidateQueries({ queryKey })))
