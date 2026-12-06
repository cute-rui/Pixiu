import { compareVersions as compareSemver } from 'compare-versions'

/**
 * Installers are published on the rolling `prerelease` tag, which is deleted
 * and recreated on every main push. That tag name and its publish time are
 * not a version. A release is newer only when one of its desktop installer
 * filenames has a higher version than the running app.
 */
export const ROLLING_RELEASE_TAG = 'prerelease'

export const GITHUB_RELEASES_URL =
  'https://api.github.com/repos/cute-rui/Pixiu/releases?per_page=30'

const DOWNLOAD_PREFIX = 'https://github.com/cute-rui/Pixiu/releases/download/'
const RELEASE_PAGE_PREFIX = 'https://github.com/cute-rui/Pixiu/releases/'

const RPM_OS_IDS = new Set([
  'almalinux',
  'amzn',
  'amazon',
  'centos',
  'fedora',
  'mageia',
  'nobara',
  'ol',
  'openmandriva',
  'opensuse',
  'opensuse-leap',
  'opensuse-slowroll',
  'opensuse-tumbleweed',
  'oracle',
  'photon',
  'rhel',
  'rocky',
  'sled',
  'sles',
  'suse',
])

const DEB_OS_IDS = new Set([
  'debian',
  'deepin',
  'elementary',
  'kali',
  'linuxmint',
  'lmde',
  'mx',
  'neon',
  'parrot',
  'pop',
  'raspbian',
  'ubuntu',
  'uos',
])

export type DesktopArch = 'x64' | 'arm64'

export type LinuxPackage = 'deb' | 'rpm'

export type DesktopTarget =
  | { os: 'linux'; arch: DesktopArch; linuxPackage: LinuxPackage }
  | { os: 'macos'; arch: DesktopArch }
  | { os: 'windows'; arch: DesktopArch }

export type ReleaseAsset = {
  name: string
  browser_download_url: string
}

export type GithubRelease = {
  tag_name: string
  draft?: boolean
  html_url?: string
  body?: string
  assets: ReleaseAsset[]
}

export type DesktopUpdate = {
  available: true
  version: string
  body?: string
  downloadUrl: string
  releaseUrl: string
  assetName: string
}

type InstallerKind = 'deb' | 'rpm' | 'dmg' | 'setup'

const normalizeVersion = (input: string | null | undefined): string | null => {
  if (typeof input !== 'string') return null
  const trimmed = input.trim().replace(/^v/i, '')
  return trimmed ? trimmed : null
}

export const isNewerVersion = (
  remote: string | null | undefined,
  current: string | null | undefined,
): boolean => {
  const remoteVersion = normalizeVersion(remote)
  const currentVersion = normalizeVersion(current)
  if (!remoteVersion || !currentVersion) return false
  try {
    return compareSemver(remoteVersion, currentVersion) > 0
  } catch {
    return false
  }
}

const compareVersionOrder = (left: string, right: string): number | null => {
  const a = normalizeVersion(left)
  const b = normalizeVersion(right)
  if (!a || !b) return null
  try {
    return compareSemver(a, b)
  } catch {
    return null
  }
}

const installerKind = (name: string): InstallerKind | null => {
  const lower = name.toLowerCase()
  if (lower.endsWith('.deb')) return 'deb'
  if (lower.endsWith('.rpm')) return 'rpm'
  if (lower.endsWith('.dmg')) return 'dmg'
  if (lower.endsWith('.exe') && lower.includes('setup')) return 'setup'
  return null
}

export const installerArch = (name: string): DesktopArch | null => {
  const lower = name.toLowerCase()
  if (/(^|[^a-z0-9])(aarch64|arm64)([^a-z0-9]|$)/.test(lower)) return 'arm64'
  if (/(^|[^a-z0-9])(x86_64|amd64|x64)([^a-z0-9]|$)/.test(lower)) return 'x64'
  return null
}

/** Tauri's package file names: `Pixiu_2.6.0_amd64.deb`, `Pixiu-2.6.0-1.x86_64.rpm`. */
export const versionFromInstallerName = (name: string): string | null => {
  const base = name.split(/[/\\]/).pop() ?? name
  if (!installerKind(base)) return null
  if (base.toLowerCase().endsWith('.rpm')) {
    const match = base.match(
      /-(\d+\.\d+\.\d+(?:-[0-9A-Za-z.]+)?)-(\d+)\.[^.]+\.rpm$/i,
    )
    return match?.[1] ?? null
  }
  const match = base.match(
    /_(\d+\.\d+\.\d+(?:-[0-9A-Za-z.]+)?(?:\+[0-9A-Za-z.]+)?)_/,
  )
  return match?.[1] ?? null
}

const assetMatches = (name: string, target: DesktopTarget): boolean => {
  const kind = installerKind(name)
  const arch = installerArch(name)
  if (!kind || !arch || arch !== target.arch) return false
  switch (target.os) {
    case 'linux':
      return kind === target.linuxPackage
    case 'macos':
      return kind === 'dmg'
    case 'windows':
      return kind === 'setup'
    default: {
      const unexpected: never = target
      return unexpected
    }
  }
}

const isDownloadUrl = (url: string): boolean => {
  try {
    const parsed = new URL(url)
    return parsed.protocol === 'https:' && url.startsWith(DOWNLOAD_PREFIX)
  } catch {
    return false
  }
}

const releasePageUrl = (release: GithubRelease): string => {
  const fromApi = release.html_url
  if (
    fromApi &&
    fromApi.startsWith(RELEASE_PAGE_PREFIX) &&
    fromApi.startsWith('https://')
  ) {
    return fromApi
  }
  return `${RELEASE_PAGE_PREFIX}tag/${encodeURIComponent(release.tag_name)}`
}

const unquoteOsRelease = (value: string): string => {
  const trimmed = value.trim()
  if (
    (trimmed.startsWith('"') && trimmed.endsWith('"')) ||
    (trimmed.startsWith("'") && trimmed.endsWith("'"))
  ) {
    return trimmed.slice(1, -1)
  }
  return trimmed
}

export const osReleasePackageKind = (text: string): LinuxPackage | null => {
  const fields = new Map<string, string>()
  for (const line of text.split('\n')) {
    const trimmed = line.trim()
    if (!trimmed || trimmed.startsWith('#')) continue
    const separator = trimmed.indexOf('=')
    if (separator <= 0) continue
    fields.set(
      trimmed.slice(0, separator),
      unquoteOsRelease(trimmed.slice(separator + 1)),
    )
  }
  const ids = [
    fields.get('ID') ?? '',
    ...(fields.get('ID_LIKE') ?? '').split(/\s+/),
  ]
    .map((id) => id.trim().toLowerCase())
    .filter((id) => id.length > 0)

  for (const id of ids) {
    if (RPM_OS_IDS.has(id)) return 'rpm'
    if (DEB_OS_IDS.has(id)) return 'deb'
  }
  return null
}

export const linuxPackageKind = (
  osRelease: string | null,
  binaries: { dpkg: boolean; rpm: boolean },
): LinuxPackage | null => {
  if (osRelease) {
    const fromRelease = osReleasePackageKind(osRelease)
    if (fromRelease) return fromRelease
  }
  if (binaries.rpm && !binaries.dpkg) return 'rpm'
  if (binaries.dpkg && !binaries.rpm) return 'deb'
  return null
}

const parseAsset = (value: unknown): ReleaseAsset | null => {
  if (!value || typeof value !== 'object') return null
  const record = value as Record<string, unknown>
  if (typeof record.name !== 'string') return null
  if (typeof record.browser_download_url !== 'string') return null
  return {
    name: record.name,
    browser_download_url: record.browser_download_url,
  }
}

export const parseGithubRelease = (value: unknown): GithubRelease | null => {
  if (!value || typeof value !== 'object') return null
  const record = value as Record<string, unknown>
  if (typeof record.tag_name !== 'string' || !record.tag_name) return null
  const assets = Array.isArray(record.assets)
    ? record.assets.flatMap((asset) => {
        const parsed = parseAsset(asset)
        return parsed ? [parsed] : []
      })
    : []
  return {
    tag_name: record.tag_name,
    draft: record.draft === true,
    html_url: typeof record.html_url === 'string' ? record.html_url : undefined,
    body: typeof record.body === 'string' ? record.body : undefined,
    assets,
  }
}

export const parseGithubReleases = (value: unknown): GithubRelease[] => {
  if (!Array.isArray(value)) {
    throw new Error('GitHub release check failed')
  }
  return value.flatMap((item) => {
    const release = parseGithubRelease(item)
    return release ? [release] : []
  })
}

type RankedUpdate = {
  update: DesktopUpdate
  rolling: boolean
}

const pickAsset = (
  assets: readonly ReleaseAsset[],
  target: DesktopTarget,
): ReleaseAsset | null => {
  for (const asset of assets) {
    if (!assetMatches(asset.name, target)) continue
    if (!versionFromInstallerName(asset.name)) continue
    if (!isDownloadUrl(asset.browser_download_url)) continue
    return asset
  }
  return null
}

/**
 * Highest installer version that is strictly newer than `currentVersion`
 * and has an installer for `target`. The rolling tag is eligible only
 * through that filename version, so republishing it does not count as new.
 */
export const selectDesktopUpdate = (
  releases: readonly GithubRelease[],
  currentVersion: string,
  target: DesktopTarget,
): DesktopUpdate | null => {
  let best: RankedUpdate | null = null

  for (const release of releases) {
    if (release.draft) continue
    const asset = pickAsset(release.assets, target)
    if (!asset) continue
    const version = versionFromInstallerName(asset.name)
    if (!version || !isNewerVersion(version, currentVersion)) continue

    const candidate: RankedUpdate = {
      rolling: release.tag_name === ROLLING_RELEASE_TAG,
      update: {
        available: true,
        version,
        body: release.body,
        downloadUrl: asset.browser_download_url,
        releaseUrl: releasePageUrl(release),
        assetName: asset.name,
      },
    }

    if (!best) {
      best = candidate
      continue
    }
    const order = compareVersionOrder(
      candidate.update.version,
      best.update.version,
    )
    if (order === null) continue
    if (order > 0 || (order === 0 && best.rolling && !candidate.rolling)) {
      best = candidate
    }
  }

  return best?.update ?? null
}
