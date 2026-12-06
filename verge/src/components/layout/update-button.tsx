import { Button } from '@mui/material'
import { useEffect, useRef } from 'react'

import { DialogRef } from '@/components/base'
import { useUpdate } from '@/hooks/use-update'
import { showNotice } from '@/services/notice-service'

import { UpdateViewer } from '../setting/mods/update-viewer'

interface Props {
  className?: string
}

export const UpdateButton = (props: Props) => {
  const { className } = props
  const viewerRef = useRef<DialogRef>(null)

  const { updateInfo } = useUpdate()
  const notifiedVersionRef = useRef<string | null>(null)

  useEffect(() => {
    const version = updateInfo?.version
    if (!updateInfo?.available || !version) return
    if (notifiedVersionRef.current === version) return
    notifiedVersionRef.current = version
    showNotice.info('shared.feedback.notifications.updateAvailable', 2000)
  }, [updateInfo])

  if (!updateInfo?.available) return null

  return (
    <>
      <UpdateViewer ref={viewerRef} />

      <Button
        color="error"
        variant="contained"
        size="small"
        className={className}
        onClick={() => viewerRef.current?.open()}
      >
        New
      </Button>
    </>
  )
}
