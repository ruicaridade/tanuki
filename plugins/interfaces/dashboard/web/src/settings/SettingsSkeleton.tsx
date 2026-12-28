import { Skeleton } from '@/components/ui/skeleton'
import { Loading } from '../ui/Loading'
import { SettingsCard } from '../ui/Settings'
import { settingsLayout, settingsRow } from '../ui/settingsLayout'

export const SettingsSkeleton = () => (
  <div className={settingsLayout}>
    <SettingsCard>
      <Loading label="settings" count={4}>
        <div className={settingsRow}>
          <Skeleton className="h-3 w-40" />
          <Skeleton className="ml-auto h-8 w-28" />
        </div>
      </Loading>
    </SettingsCard>
  </div>
)
