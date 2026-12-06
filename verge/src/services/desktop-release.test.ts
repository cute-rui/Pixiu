import { describe, expect, test } from 'vitest'

import {
  installerArch,
  isNewerVersion,
  linuxPackageKind,
  osReleasePackageKind,
  parseGithubReleases,
  selectDesktopUpdate,
  versionFromInstallerName,
  type GithubRelease,
} from './desktop-release'

const download = (tag: string, name: string) =>
  `https://github.com/cute-rui/Pixiu/releases/download/${tag}/${name}`

const asset = (tag: string, name: string) => ({
  name,
  browser_download_url: download(tag, name),
})

const currentInstallers = (tag: string) => [
  asset(tag, 'Pixiu-2.6.0-1.x86_64.rpm'),
  asset(tag, 'pixiu-android-arm64-v8a.apk'),
  asset(tag, 'pixiu-android-armeabi-v7a.apk'),
  asset(tag, 'pixiu-android-x86_64.apk'),
  asset(tag, 'pixiu-android-x86.apk'),
  asset(tag, 'pixiu-darwin-arm64'),
  asset(tag, 'pixiu-linux-amd64'),
  asset(tag, 'pixiu-windows-amd64.exe'),
  asset(tag, 'Pixiu_2.6.0_aarch64.dmg'),
  asset(tag, 'Pixiu_2.6.0_amd64.deb'),
  asset(tag, 'Pixiu_2.6.0_x64-setup.exe'),
]

const release = (
  tag: string,
  assets: GithubRelease['assets'],
  extra: Partial<GithubRelease> = {},
): GithubRelease => ({
  tag_name: tag,
  html_url: `https://github.com/cute-rui/Pixiu/releases/tag/${tag}`,
  assets,
  ...extra,
})

describe('desktop release selection', () => {
  test('reads the version from the installer CI publishes', () => {
    expect(versionFromInstallerName('Pixiu_2.6.0_amd64.deb')).toBe('2.6.0')
    expect(versionFromInstallerName('Pixiu-2.6.0-1.x86_64.rpm')).toBe('2.6.0')
    expect(versionFromInstallerName('Pixiu_2.6.0_aarch64.dmg')).toBe('2.6.0')
    expect(versionFromInstallerName('Pixiu_2.6.0_x64-setup.exe')).toBe('2.6.0')
    expect(versionFromInstallerName('Pixiu_2.7.0-beta.1_amd64.deb')).toBe(
      '2.7.0-beta.1',
    )
    expect(versionFromInstallerName('pixiu-windows-amd64.exe')).toBeNull()
    expect(versionFromInstallerName('pixiu-android-arm64-v8a.apk')).toBeNull()
    expect(versionFromInstallerName('pixiu-android-armeabi-v7a.apk')).toBeNull()
    expect(versionFromInstallerName('pixiu-android-x86_64.apk')).toBeNull()
    expect(versionFromInstallerName('pixiu-android-x86.apk')).toBeNull()
  })

  test('does not treat a per-arch Android apk as a desktop installer', () => {
    const selected = selectDesktopUpdate(
      [
        release('v2.7.0', [
          asset('v2.7.0', 'pixiu-android-arm64-v8a.apk'),
          asset('v2.7.0', 'pixiu-android-x86_64.apk'),
        ]),
      ],
      '2.6.0',
      { os: 'macos', arch: 'arm64' },
    )
    expect(selected).toBeNull()
    expect(
      selectDesktopUpdate(
        [
          release('v2.7.0', [
            asset('v2.7.0', 'pixiu-android-arm64-v8a.apk'),
            asset('v2.7.0', 'Pixiu_2.7.0_aarch64.dmg'),
          ]),
        ],
        '2.6.0',
        { os: 'macos', arch: 'arm64' },
      )?.assetName,
    ).toBe('Pixiu_2.7.0_aarch64.dmg')
  })

  test('does not treat an equal or older release as newer', () => {
    expect(isNewerVersion('2.6.0', '2.6.0')).toBe(false)
    expect(isNewerVersion('v2.6.0', '2.6.0')).toBe(false)
    expect(isNewerVersion('2.6.0+build', '2.6.0')).toBe(false)
    expect(isNewerVersion('2.5.0', '2.6.0')).toBe(false)
    expect(isNewerVersion('2.6.0-6a9d804', '2.6.0')).toBe(false)
    expect(isNewerVersion('2.6.1', '2.6.0')).toBe(true)
    expect(isNewerVersion('2.10.0', '2.9.0')).toBe(true)
    expect(isNewerVersion('prerelease', '2.6.0')).toBe(false)
  })

  test('ignores the rolling prerelease when its installers are not newer', () => {
    const selected = selectDesktopUpdate(
      [
        release('prerelease', currentInstallers('prerelease'), {
          body: 'Rolling prerelease of main at abcdef',
        }),
        release('2.6.0-6a9d804', currentInstallers('2.6.0-6a9d804')),
      ],
      '2.6.0',
      { os: 'windows', arch: 'x64' },
    )

    expect(selected).toBeNull()
  })

  test('uses a newer installer on the rolling tag without using the tag as the version', () => {
    const selected = selectDesktopUpdate(
      [
        release('prerelease', [
          asset('prerelease', 'Pixiu_2.7.0_x64-setup.exe'),
          asset('prerelease', 'pixiu-windows-amd64.exe'),
        ]),
      ],
      '2.6.0',
      { os: 'windows', arch: 'x64' },
    )

    expect(selected).toMatchObject({
      available: true,
      version: '2.7.0',
      assetName: 'Pixiu_2.7.0_x64-setup.exe',
      downloadUrl: download('prerelease', 'Pixiu_2.7.0_x64-setup.exe'),
      releaseUrl: 'https://github.com/cute-rui/Pixiu/releases/tag/prerelease',
    })
  })

  test('matches deb, rpm, dmg, and the Windows setup for the running machine', () => {
    const releases = [
      release('v2.7.0', [
        asset('v2.7.0', 'Pixiu_2.7.0_amd64.deb'),
        asset('v2.7.0', 'Pixiu-2.7.0-1.x86_64.rpm'),
        asset('v2.7.0', 'Pixiu_2.7.0_aarch64.dmg'),
        asset('v2.7.0', 'Pixiu_2.7.0_x64.dmg'),
        asset('v2.7.0', 'Pixiu_2.7.0_x64-setup.exe'),
        asset('v2.7.0', 'Pixiu_2.7.0_arm64-setup.exe'),
        asset('v2.7.0', 'pixiu-windows-amd64.exe'),
        asset('v2.7.0', 'pixiu-linux-amd64'),
      ]),
    ]

    expect(
      selectDesktopUpdate(releases, '2.6.0', {
        os: 'linux',
        arch: 'x64',
        linuxPackage: 'deb',
      })?.assetName,
    ).toBe('Pixiu_2.7.0_amd64.deb')
    expect(
      selectDesktopUpdate(releases, '2.6.0', {
        os: 'linux',
        arch: 'x64',
        linuxPackage: 'rpm',
      })?.assetName,
    ).toBe('Pixiu-2.7.0-1.x86_64.rpm')
    expect(
      selectDesktopUpdate(releases, '2.6.0', { os: 'macos', arch: 'arm64' })
        ?.assetName,
    ).toBe('Pixiu_2.7.0_aarch64.dmg')
    expect(
      selectDesktopUpdate(releases, '2.6.0', { os: 'macos', arch: 'x64' })
        ?.assetName,
    ).toBe('Pixiu_2.7.0_x64.dmg')
    expect(
      selectDesktopUpdate(releases, '2.6.0', { os: 'windows', arch: 'x64' })
        ?.assetName,
    ).toBe('Pixiu_2.7.0_x64-setup.exe')
    expect(
      selectDesktopUpdate(releases, '2.6.0', { os: 'windows', arch: 'arm64' })
        ?.assetName,
    ).toBe('Pixiu_2.7.0_arm64-setup.exe')
  })

  test('prefers the highest version and a stable tag over the rolling tag', () => {
    const selected = selectDesktopUpdate(
      [
        release('prerelease', [asset('prerelease', 'Pixiu_2.8.0_amd64.deb')]),
        release('v2.7.0', [asset('v2.7.0', 'Pixiu_2.7.0_amd64.deb')]),
        release('v2.8.0', [asset('v2.8.0', 'Pixiu_2.8.0_amd64.deb')]),
      ],
      '2.6.0',
      { os: 'linux', arch: 'x64', linuxPackage: 'deb' },
    )

    expect(selected?.version).toBe('2.8.0')
    expect(selected?.releaseUrl).toBe(
      'https://github.com/cute-rui/Pixiu/releases/tag/v2.8.0',
    )
  })

  test('skips drafts, the wrong arch, and urls outside this repository', () => {
    const selected = selectDesktopUpdate(
      [
        release('v2.9.0', [asset('v2.9.0', 'Pixiu_2.9.0_amd64.deb')], {
          draft: true,
        }),
        release('v2.8.0', [
          asset('v2.8.0', 'Pixiu_2.8.0_aarch64.dmg'),
          {
            name: 'Pixiu_2.8.0_amd64.deb',
            browser_download_url: 'https://example.com/Pixiu_2.8.0_amd64.deb',
          },
        ]),
      ],
      '2.6.0',
      { os: 'linux', arch: 'x64', linuxPackage: 'deb' },
    )

    expect(selected).toBeNull()
  })

  test('parses the releases payload and drops malformed entries', () => {
    const releases = parseGithubReleases([
      {
        tag_name: 'prerelease',
        draft: false,
        html_url: 'https://github.com/cute-rui/Pixiu/releases/tag/prerelease',
        assets: [
          {
            name: 'Pixiu_2.6.0_amd64.deb',
            browser_download_url: download(
              'prerelease',
              'Pixiu_2.6.0_amd64.deb',
            ),
          },
          { name: 'broken' },
        ],
      },
      { draft: true },
    ])

    expect(releases).toHaveLength(1)
    expect(releases[0]?.assets).toHaveLength(1)
    expect(() => parseGithubReleases({ message: 'not found' })).toThrow(
      'GitHub release check failed',
    )
  })
})

describe('linux package kind', () => {
  test('reads deb and rpm families from os-release before guessing from binaries', () => {
    expect(osReleasePackageKind('ID=ubuntu\nID_LIKE=debian\n')).toBe('deb')
    expect(
      osReleasePackageKind('ID=fedora\nID_LIKE="rhel centos fedora"\n'),
    ).toBe('rpm')
    expect(
      osReleasePackageKind(
        'ID="opensuse-tumbleweed"\nID_LIKE="opensuse suse"\n',
      ),
    ).toBe('rpm')
    expect(
      linuxPackageKind('ID=ubuntu\nID_LIKE=debian\n', {
        dpkg: true,
        rpm: true,
      }),
    ).toBe('deb')
    expect(linuxPackageKind(null, { dpkg: false, rpm: true })).toBe('rpm')
    expect(linuxPackageKind(null, { dpkg: true, rpm: true })).toBeNull()
    expect(installerArch('Pixiu_2.6.0_x64-setup.exe')).toBe('x64')
    expect(installerArch('Pixiu_2.6.0_aarch64.dmg')).toBe('arm64')
  })
})
