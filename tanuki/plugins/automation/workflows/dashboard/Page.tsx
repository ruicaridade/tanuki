import { useQuery } from '@tanstack/react-query'
import { base, request, type Capabilities } from './api'
import type { PageProps } from '@/extensions/types'
import { Notice } from '@/ui/Notice'
import { PageSkeleton } from './PageSkeleton'
import { Workflows } from './Workflows'
export default function Page({ workspace, item }: PageProps) {
  const capabilities = useQuery({
    queryKey: ['workflows', 'capabilities'],
    queryFn: () => request<Capabilities>(base + '/workflows/capabilities'),
  })
  if (capabilities.error) {
    return <Notice error={capabilities.error} retry={() => void capabilities.refetch()} />
  }
  if (!capabilities.data) {
    return <PageSkeleton item={item} />
  }
  return <Workflows workspace={{ ...workspace, ...capabilities.data }} item={item} />
}
