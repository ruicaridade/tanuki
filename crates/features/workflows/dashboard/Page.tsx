import { useCapabilities } from './api'
import type { PageProps } from '@/extensions/types'
import { Notice } from '@/ui/Notice'
import { PageSkeleton } from './PageSkeleton'
import { Workflows } from './Workflows'
export default function Page({ workspace, item }: PageProps) {
  const capabilities = useCapabilities()
  if (capabilities.error) {
    return <Notice error={capabilities.error} retry={() => void capabilities.refetch()} />
  }
  if (!capabilities.data) {
    return <PageSkeleton item={item} />
  }
  return <Workflows workspace={{ ...workspace, ...capabilities.data }} item={item} />
}
