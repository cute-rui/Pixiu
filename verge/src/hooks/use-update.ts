import { fetchCacheData, useQuery } from '@/services/query-client'
import {
  checkUpdateSafe,
  readLastCheckTime,
  UPDATE_CHECK_INTERVAL_MS,
  updateLastCheckTime,
} from '@/services/update'

import { useVerge } from './use-verge'

export { readLastCheckTime, updateLastCheckTime }

const LAST_CHECK_KEY = 'last_check_update'

export const useUpdate = (enabled: boolean = true) => {
  const { verge } = useVerge()
  const { auto_check_update } = verge || {}

  const shouldCheck = enabled && verge != null && auto_check_update !== false

  const { data: updateInfo, isFetching: isValidating } = useQuery({
    queryKey: ['checkUpdate'],
    queryFn: () => checkUpdateSafe(),
    enabled: shouldCheck,
    retry: false,
    staleTime: UPDATE_CHECK_INTERVAL_MS,
    refetchInterval: false,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  })

  const checkUpdate = async () => {
    const data = await fetchCacheData(['checkUpdate'], () =>
      checkUpdateSafe({ force: true }),
    )
    return { data }
  }

  const { data: lastCheckUpdate } = useQuery({
    queryKey: [LAST_CHECK_KEY],
    queryFn: readLastCheckTime,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  })

  return {
    updateInfo,
    checkUpdate,
    loading: isValidating,
    lastCheckUpdate: lastCheckUpdate ?? null,
  }
}
