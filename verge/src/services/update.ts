import { exists, readTextFile } from '@tauri-apps/plugin-fs'
import { fetch } from '@tauri-apps/plugin-http'

import { setCacheData } from '@/services/query-client'
import getSystem from '@/utils/get-system'
import { version as appVersion } from '@root/package.json'

import {
  GITHUB_RELEASES_URL,
  isNewerVersion,
  linuxPackageKind,
  parseGithubReleases,
  selectDesktopUpdate,
  type DesktopArch,
  type DesktopTarget,
  type DesktopUpdate,
  type LinuxPackage,
} from './desktop-release'

export type { DesktopUpdate }

/** One automatic check per launch, and not again until this interval has passed. */
export const UPDATE_CHECK_INTERVAL_MS = 6 * 60 * 60 * 1000

const LAST_CHECK_KEY = 'last_check_update'
const CACHED_UPDATE_KEY = 'pixiu_desktop_update'
const FAILURE = 'GitHub release check failed'

let automaticCheckStarted = false

const storage = (): Storage | null => {
  if (typeof localStorage === 'undefined') return null
  return localStorage
}

export const readLastCheckTime = (): number | null => {
  const stored = storage()?.getItem(LAST_CHECK_KEY)
  if (!stored) return null
  const timestamp = parseInt(stored, 10)
  return Number.isNaN(timestamp) ? null : timestamp
}

export const updateLastCheckTime = (timestamp?: number): number => {
  const now = timestamp ?? Date.now()
  try {
    storage()?.setItem(LAST_CHECK_KEY, now.toString())
  } catch {
    console.warn('[updater] failed to record the release check time')
  }
  setCacheData([LAST_CHECK_KEY], now)
  return now
}

const mapArch = (arch: string): DesktopArch | null => {
  switch (arch) {
    case 'x64':
      return 'x64'
    case 'arm64':
      return 'arm64'
    default:
      return null
  }
}

const readLinuxPackage = async (): Promise<LinuxPackage | null> => {
  let osRelease: string | null = null
  try {
    osRelease = await readTextFile('/etc/os-release')
  } catch {
    // An unreadable os-release falls through to the package-manager binaries.
  }

  let dpkg = false
  let rpm = false
  try {
    dpkg = await exists('/usr/bin/dpkg')
  } catch {
    // Missing or unreadable dpkg is treated as not a deb system.
  }
  try {
    rpm = await exists('/usr/bin/rpm')
  } catch {
    // Missing or unreadable rpm is treated as not an rpm system.
  }
  return linuxPackageKind(osRelease, { dpkg, rpm })
}

const detectDesktopTarget = async (): Promise<DesktopTarget | null> => {
  const arch = mapArch(OS_ARCH)
  if (!arch) return null
  const os = getSystem()
  switch (os) {
    case 'windows':
      return { os, arch }
    case 'macos':
      return { os, arch }
    case 'linux': {
      const linuxPackage = await readLinuxPackage()
      if (!linuxPackage) return null
      return { os, arch, linuxPackage }
    }
    case 'unknown':
      return null
    default: {
      const unexpected: never = os
      return unexpected
    }
  }
}

const readCachedUpdate = (): DesktopUpdate | null => {
  const raw = storage()?.getItem(CACHED_UPDATE_KEY)
  if (!raw) return null
  try {
    const parsed = JSON.parse(raw) as Partial<DesktopUpdate>
    if (typeof parsed.version !== 'string') return null
    if (typeof parsed.downloadUrl !== 'string') return null
    if (typeof parsed.releaseUrl !== 'string') return null
    if (typeof parsed.assetName !== 'string') return null
    if (!isNewerVersion(parsed.version, appVersion)) return null
    return {
      available: true,
      version: parsed.version,
      body: typeof parsed.body === 'string' ? parsed.body : undefined,
      downloadUrl: parsed.downloadUrl,
      releaseUrl: parsed.releaseUrl,
      assetName: parsed.assetName,
    }
  } catch {
    return null
  }
}

const writeCachedUpdate = (update: DesktopUpdate | null) => {
  try {
    if (!update) {
      storage()?.removeItem(CACHED_UPDATE_KEY)
      return
    }
    const body =
      update.body && update.body.length <= 20_000 ? update.body : undefined
    storage()?.setItem(
      CACHED_UPDATE_KEY,
      JSON.stringify({
        version: update.version,
        body,
        downloadUrl: update.downloadUrl,
        releaseUrl: update.releaseUrl,
        assetName: update.assetName,
      }),
    )
  } catch {
    console.warn('[updater] failed to cache the release check')
  }
}

const fetchDesktopUpdate = async (): Promise<DesktopUpdate | null> => {
  const target = await detectDesktopTarget()
  if (!target) return null

  let response: Response
  try {
    response = await fetch(GITHUB_RELEASES_URL, {
      method: 'GET',
      headers: {
        Accept: 'application/vnd.github+json',
        'User-Agent': 'Pixiu',
        'X-GitHub-Api-Version': '2022-11-28',
      },
      connectTimeout: 15_000,
    })
  } catch {
    throw new Error(FAILURE)
  }
  if (!response.ok) throw new Error(FAILURE)

  let payload: unknown
  try {
    payload = await response.json()
  } catch {
    throw new Error(FAILURE)
  }
  return selectDesktopUpdate(parseGithubReleases(payload), appVersion, target)
}

/**
 * Public GitHub release check for cute-rui/Pixiu. No token.
 * Automatic checks run once per launch and then wait out the interval.
 * A failed automatic check is recorded and returns the previous newer
 * release, if one is still cached. A forced check reports the failure.
 */
export const checkUpdateSafe = async (options?: {
  force?: boolean
}): Promise<DesktopUpdate | null> => {
  const force = options?.force === true
  if (!force) {
    if (automaticCheckStarted) return readCachedUpdate()
    automaticCheckStarted = true
    const last = readLastCheckTime()
    if (last !== null && Date.now() - last < UPDATE_CHECK_INTERVAL_MS) {
      return readCachedUpdate()
    }
  }

  try {
    const update = await fetchDesktopUpdate()
    updateLastCheckTime()
    writeCachedUpdate(update)
    return update
  } catch (error) {
    console.warn('[updater] release check failed')
    updateLastCheckTime()
    if (force) throw new Error(FAILURE, { cause: error })
    return readCachedUpdate()
  }
}
