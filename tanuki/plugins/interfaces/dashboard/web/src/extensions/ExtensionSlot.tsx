import type { Contribution, SlotMap, SlotProps } from '@tanuki/dashboard'
import { useWorkspace } from './context'
import { safely } from './loader'
import { extensionsFor } from './registry'
import { Slot } from './Slot'

export function ExtensionSlot<Name extends keyof SlotMap>({
  name,
  context,
  children,
  loading,
}: SlotProps<Name>) {
  const workspace = useWorkspace()
  const matches = extensionsFor(workspace)
    .flatMap(({ name: plugin, extension }) => {
      return safely(plugin, () => {
        const entry = extension.contributions?.[name]
        const items: Contribution<SlotMap[Name]>[] = !entry ? [] : Array.isArray(entry) ? entry : [entry]
        return items.flatMap(({ component, when, order = 100, mode = 'append' }, index) =>
          safely(plugin, () => when?.(context) ?? true, false)
            ? [{ plugin, index, component, order, mode }]
            : [],
        )
      }, [])
    })
    .sort(
      (a, b) =>
        a.order - b.order || (a.plugin < b.plugin ? -1 : a.plugin > b.plugin ? 1 : a.index - b.index),
    )

  const replacement = matches.find((item) => item.mode === 'replace')
  const render = ({ plugin, index, component: View, mode }: (typeof matches)[number]) => (
    <Slot
      key={plugin + ':' + index}
      name={plugin}
      fallback={loading}
      onError={mode === 'replace' ? children : undefined}
    >
      <View {...context} />
    </Slot>
  )
  return (
    <>
      {replacement ? render(replacement) : children}
      {matches.filter((item) => item.mode === 'append').map(render)}
    </>
  )
}
