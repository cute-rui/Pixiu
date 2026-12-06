package io.netbird.client.update;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.time.Instant;
import java.time.format.DateTimeParseException;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * Decides whether a GitHub release of cute-rui/Pixiu is a newer Android build
 * than the one that is installed.
 *
 * <p>CI publishes one signed APK per ABI. Phones use
 * {@code pixiu-android-arm64-v8a.apk}. There is no universal APK. Releases are
 * two kinds of prerelease: the rolling tag {@code prerelease}, which is deleted
 * and recreated for current main, and versioned tags such as {@code 2.6.0-<sha>}.
 * {@code android-client/version.properties} is {@code versionName=development}
 * and {@code versionCode=9999}. {@code android.yml} does not pass
 * {@code -PversionCode}, so every published APK shares that versionCode and
 * versionCode cannot tell two releases apart. The workflow does pass
 * {@code -PversionName=<desktop MAJOR.MINOR.PATCH>-<7 char sha>}, which is the
 * same shape as a versioned tag. The packaged commit is also baked into
 * {@code BuildConfig} ({@code PIXIU_GIT_SHA}, {@code PIXIU_GIT_COMMIT_UNIX}).
 *
 * <p>A release is newer only when it is a different commit from the installed
 * build and one of these holds:
 * <ul>
 * <li>both commit times are known and the release commit is strictly later</li>
 * <li>the installed commit time is known, the release time is not, and the
 * release semver is strictly greater. A rolling tag has no semver, so a
 * missing date does not announce it</li>
 * <li>neither commit time is known and both sides have MAJOR.MINOR.PATCH, and
 * the release's triple is strictly greater</li>
 * </ul>
 * The rolling tag's name is not a version. Recreating {@code prerelease} for
 * the same commit is the same build, so it is not a new update. A release whose
 * commit is older, or whose commit cannot be identified, is ignored. The
 * download URL is the {@code pixiu-android-arm64-v8a.apk} asset on github.com.
 * Nothing here installs it.
 */
public final class AndroidReleaseUpdate {
    public static final String ROLLING_TAG = "prerelease";
    /** arm64-v8a is the phone package. Other ABI APKs are not offered here. */
    public static final String APK_ASSET = "pixiu-android-arm64-v8a.apk";
    static final String RELEASES_URL =
            "https://api.github.com/repos/cute-rui/Pixiu/releases?per_page=30";
    static final String API_PREFIX = "https://api.github.com/";
    static final String APK_URL_PREFIX =
            "https://github.com/cute-rui/Pixiu/releases/download/";
    /** One check per UI launch, and not again until this interval has passed. */
    public static final long CHECK_INTERVAL_MS = 6L * 60L * 60L * 1000L;
    private static final int MAX_COMMIT_LOOKUPS = 5;
    private static final int MAX_BODY_BYTES = 2_000_000;

    private static final Pattern SEMVER = Pattern.compile(
            "^[vV]?(\\d+)\\.(\\d+)\\.(\\d+)(?:[+-]([0-9A-Fa-f]{7,40}))?$");
    private static final Pattern FULL_SHA = Pattern.compile(
            "(?<![0-9A-Fa-f])([0-9A-Fa-f]{40})(?![0-9A-Fa-f])");

    private AndroidReleaseUpdate() {
    }

    public interface TextClient {
        String get(String url) throws IOException;
    }

    public static final class Installed {
        public final String versionName;
        /** Recorded from the APK. Not used to order GitHub releases. */
        public final int versionCode;
        public final String gitSha;
        public final long commitUnixSeconds;

        public Installed(String versionName, int versionCode, String gitSha, long commitUnixSeconds) {
            this.versionName = versionName == null ? "" : versionName;
            this.versionCode = versionCode;
            this.gitSha = normalizeSha(gitSha);
            this.commitUnixSeconds = Math.max(0L, commitUnixSeconds);
        }
    }

    public static final class RemoteRelease {
        public final String tag;
        public final boolean draft;
        public final String targetCommitish;
        public final String body;
        public final String apkUrl;

        public RemoteRelease(String tag, boolean draft, String targetCommitish, String body, String apkUrl) {
            this.tag = tag == null ? "" : tag;
            this.draft = draft;
            this.targetCommitish = targetCommitish == null ? "" : targetCommitish;
            this.body = body == null ? "" : body;
            this.apkUrl = apkUrl;
        }
    }

    public static final class Offer {
        public final String version;
        public final String apkUrl;
        public final String sha;
        public final long commitUnixSeconds;
        public final String tag;

        Offer(String version, String apkUrl, String sha, long commitUnixSeconds, String tag) {
            this.version = version;
            this.apkUrl = apkUrl;
            this.sha = sha;
            this.commitUnixSeconds = commitUnixSeconds;
            this.tag = tag;
        }
    }

    public static boolean due(long nowMs, long lastAttemptMs) {
        if (lastAttemptMs <= 0L || lastAttemptMs > nowMs) {
            return true;
        }
        return nowMs - lastAttemptMs >= CHECK_INTERVAL_MS;
    }

    public static boolean apkUrlAllowed(String url) {
        if (url == null || !url.startsWith(APK_URL_PREFIX)) {
            return false;
        }
        String rest = url.substring(APK_URL_PREFIX.length());
        int slash = rest.indexOf('/');
        if (slash <= 0 || slash != rest.lastIndexOf('/')) {
            return false;
        }
        if (!rest.endsWith("/" + APK_ASSET)) {
            return false;
        }
        String tag = rest.substring(0, slash);
        if (tag.contains("..")) {
            return false;
        }
        for (int i = 0; i < tag.length(); i++) {
            char c = tag.charAt(i);
            if (c <= ' ' || c == '\\' || c == '?' || c == '#' || c == '%' || c == '@') {
                return false;
            }
        }
        return true;
    }

    public static boolean sameCommit(String a, String b) {
        String left = normalizeSha(a);
        String right = normalizeSha(b);
        if (!isHexSha(left) || !isHexSha(right)) {
            return false;
        }
        String shorter = left.length() <= right.length() ? left : right;
        String longer = left.length() <= right.length() ? right : left;
        return longer.startsWith(shorter);
    }

    /**
     * @param commitUnixBySha committer time in unix seconds, keyed by full or short sha.
     *                         Missing and unknown times are treated as unknown, not as zero-dated.
     */
    public static Offer choose(Installed installed, List<RemoteRelease> releases, Map<String, Long> commitUnixBySha) {
        if (installed == null || releases == null) {
            return null;
        }
        Offer best = null;
        for (int i = 0; i < releases.size(); i++) {
            RemoteRelease release = releases.get(i);
            if (!candidate(release)) {
                continue;
            }
            String sha = resolveSha(release);
            if (sha == null) {
                continue;
            }
            Offer offer = offerIfNewer(
                    installed,
                    release.tag,
                    sha,
                    release.apkUrl,
                    timeFor(commitUnixBySha, sha));
            if (better(offer, best)) {
                best = offer;
            }
        }
        return best;
    }

    public static Offer check(Installed installed, TextClient client) throws IOException {
        if (installed == null || client == null) {
            throw new IOException("update check is missing its input");
        }
        List<RemoteRelease> releases = parseReleases(client.get(RELEASES_URL));
        Map<String, Long> times = new HashMap<String, Long>();
        if (installed.commitUnixSeconds > 0L) {
            LinkedHashSet<String> shas = new LinkedHashSet<String>();
            for (int i = 0; i < releases.size(); i++) {
                RemoteRelease release = releases.get(i);
                if (!candidate(release)) {
                    continue;
                }
                String sha = resolveSha(release);
                if (sha == null) {
                    continue;
                }
                if (sameCommit(installed.gitSha, sha) || sameCommit(shaSuffix(installed.versionName), sha)) {
                    continue;
                }
                shas.add(sha);
            }
            int calls = 0;
            for (String sha : shas) {
                if (calls >= MAX_COMMIT_LOOKUPS) {
                    break;
                }
                calls++;
                try {
                    long commit = parseCommitUnix(client.get(commitUrl(sha)));
                    if (commit > 0L) {
                        times.put(sha, Long.valueOf(commit));
                    }
                } catch (IOException ignored) {
                    // This release can still win on semver when neither side has a time.
                }
            }
        }
        return choose(installed, releases, times);
    }

    static String httpGet(String url) throws IOException {
        return httpGet(url, 0);
    }

    private static String httpGet(String url, int hops) throws IOException {
        if (url == null || !url.startsWith(API_PREFIX)) {
            throw new IOException("refusing update check url");
        }
        if (hops > 2) {
            throw new IOException("too many redirects");
        }
        HttpURLConnection conn = (HttpURLConnection) new URL(url).openConnection();
        try {
            conn.setInstanceFollowRedirects(false);
            conn.setConnectTimeout(10000);
            conn.setReadTimeout(10000);
            conn.setUseCaches(false);
            conn.setRequestMethod("GET");
            conn.setRequestProperty("Accept", "application/vnd.github+json");
            conn.setRequestProperty("User-Agent", "Pixiu-Android (https://github.com/cute-rui/Pixiu)");
            conn.setRequestProperty("X-GitHub-Api-Version", "2022-11-28");
            int code = conn.getResponseCode();
            if (code == 301 || code == 302 || code == 303 || code == 307 || code == 308) {
                String location = conn.getHeaderField("Location");
                if (location == null || !location.startsWith(API_PREFIX)) {
                    throw new IOException("refusing update check redirect");
                }
                return httpGet(location, hops + 1);
            }
            // Public repo. No Authorization header and no token.
            InputStream stream = code == 200 ? conn.getInputStream() : conn.getErrorStream();
            String body = readLimited(stream);
            if (code != 200) {
                throw new IOException("github http " + code);
            }
            return body;
        } finally {
            conn.disconnect();
        }
    }

    static List<RemoteRelease> parseReleases(String json) throws IOException {
        Object root = JsonMini.parse(json);
        if (!(root instanceof List)) {
            throw new IOException("github releases payload");
        }
        List<?> items = (List<?>) root;
        List<RemoteRelease> releases = new ArrayList<RemoteRelease>();
        for (int i = 0; i < items.size(); i++) {
            Object item = items.get(i);
            if (!(item instanceof Map)) {
                continue;
            }
            Map<?, ?> release = (Map<?, ?>) item;
            releases.add(new RemoteRelease(
                    stringField(release.get("tag_name")),
                    Boolean.TRUE.equals(release.get("draft")),
                    stringField(release.get("target_commitish")),
                    stringField(release.get("body")),
                    apkUrl(release.get("assets"))));
        }
        return releases;
    }

    static long parseCommitUnix(String json) throws IOException {
        Object date = dig(JsonMini.parse(json), "commit", "committer", "date");
        if (!(date instanceof String)) {
            return 0L;
        }
        try {
            return Instant.parse((String) date).getEpochSecond();
        } catch (DateTimeParseException e) {
            return 0L;
        }
    }

    static String commitUrl(String sha) {
        String normalized = normalizeSha(sha);
        if (!isHexSha(normalized)) {
            throw new IllegalArgumentException("sha");
        }
        return "https://api.github.com/repos/cute-rui/Pixiu/commits/" + normalized;
    }

    static String resolveSha(RemoteRelease release) {
        if (release == null) {
            return null;
        }
        String tagSha = shaSuffix(release.tag);
        String target = normalizeSha(release.targetCommitish);
        if (!isHexSha(target)) {
            target = null;
        }
        return agree(emptyToNull(tagSha), target, firstFullSha(release.body));
    }

    private static Offer offerIfNewer(Installed installed, String tag, String sha, String apkUrl, long commit) {
        if (!apkUrlAllowed(apkUrl) || sha == null || !isNewer(installed, tag, sha, commit)) {
            return null;
        }
        String version = display(tag, sha);
        if (version == null) {
            return null;
        }
        return new Offer(version, apkUrl, sha, commit, tag);
    }

    static boolean isNewer(Installed installed, String tag, String releaseSha, long releaseCommit) {
        if (installed == null || releaseSha == null || releaseSha.isEmpty()) {
            return false;
        }
        if (sameCommit(installed.gitSha, releaseSha) || sameCommit(shaSuffix(installed.versionName), releaseSha)) {
            return false;
        }
        if (releaseCommit > 0L && installed.commitUnixSeconds > 0L) {
            return releaseCommit > installed.commitUnixSeconds;
        }
        if (releaseCommit > 0L) {
            return false;
        }
        Semver rel = parseSemver(tag);
        Semver inst = parseSemver(installed.versionName);
        if (rel == null || inst == null) {
            return false;
        }
        return rel.compare(inst) > 0;
    }

    private static boolean candidate(RemoteRelease release) {
        if (release == null || release.draft || !apkUrlAllowed(release.apkUrl)) {
            return false;
        }
        return ROLLING_TAG.equals(release.tag) || parseSemver(release.tag) != null;
    }

    private static long timeFor(Map<String, Long> times, String sha) {
        if (times == null || sha == null) {
            return 0L;
        }
        Long exact = times.get(sha);
        if (exact != null && exact.longValue() > 0L) {
            return exact.longValue();
        }
        for (Map.Entry<String, Long> entry : times.entrySet()) {
            if (entry.getValue() == null || entry.getValue().longValue() <= 0L) {
                continue;
            }
            if (sameCommit(entry.getKey(), sha)) {
                return entry.getValue().longValue();
            }
        }
        return 0L;
    }

    private static boolean better(Offer candidate, Offer current) {
        if (candidate == null) {
            return false;
        }
        if (current == null) {
            return true;
        }
        if (candidate.commitUnixSeconds != current.commitUnixSeconds) {
            return candidate.commitUnixSeconds > current.commitUnixSeconds;
        }
        Semver candidateVersion = parseSemver(candidate.version);
        Semver currentVersion = parseSemver(current.version);
        if (candidateVersion == null) {
            return false;
        }
        if (currentVersion == null) {
            return true;
        }
        return candidateVersion.compare(currentVersion) > 0;
    }

    static String display(String tag, String sha) {
        if (tag == null || sha == null) {
            return null;
        }
        if (parseSemver(tag) != null) {
            String trimmed = tag.trim();
            if ((trimmed.startsWith("v") || trimmed.startsWith("V"))
                    && trimmed.length() > 1
                    && Character.isDigit(trimmed.charAt(1))) {
                return trimmed.substring(1);
            }
            return trimmed;
        }
        if (!ROLLING_TAG.equals(tag)) {
            return null;
        }
        String normalized = normalizeSha(sha);
        if (!isHexSha(normalized)) {
            return null;
        }
        return normalized.substring(0, Math.min(7, normalized.length()));
    }

    private static String apkUrl(Object assets) {
        if (!(assets instanceof List)) {
            return null;
        }
        List<?> list = (List<?>) assets;
        for (int i = 0; i < list.size(); i++) {
            Object asset = list.get(i);
            if (!(asset instanceof Map)) {
                continue;
            }
            Map<?, ?> map = (Map<?, ?>) asset;
            if (!APK_ASSET.equals(map.get("name"))) {
                continue;
            }
            Object url = map.get("browser_download_url");
            if (url instanceof String) {
                return (String) url;
            }
        }
        return null;
    }

    private static Object dig(Object node, String... keys) {
        Object current = node;
        for (int i = 0; i < keys.length; i++) {
            if (!(current instanceof Map)) {
                return null;
            }
            current = ((Map<?, ?>) current).get(keys[i]);
        }
        return current;
    }

    private static String stringField(Object value) {
        return value instanceof String ? (String) value : "";
    }

    private static String readLimited(InputStream in) throws IOException {
        if (in == null) {
            return "";
        }
        try {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buf = new byte[8192];
            int total = 0;
            int n;
            while ((n = in.read(buf)) >= 0) {
                total += n;
                if (total > MAX_BODY_BYTES) {
                    throw new IOException("update response too large");
                }
                out.write(buf, 0, n);
            }
            return new String(out.toByteArray(), StandardCharsets.UTF_8);
        } finally {
            in.close();
        }
    }

    private static String agree(String a, String b, String c) {
        String best = null;
        String[] all = new String[] {a, b, c};
        for (int i = 0; i < all.length; i++) {
            if (all[i] == null || all[i].isEmpty()) {
                continue;
            }
            String normalized = normalizeSha(all[i]);
            if (!isHexSha(normalized)) {
                return null;
            }
            if (best == null) {
                best = normalized;
                continue;
            }
            if (!sameCommit(best, normalized)) {
                return null;
            }
            if (normalized.length() > best.length()) {
                best = normalized;
            }
        }
        return best;
    }

    private static String firstFullSha(String body) {
        if (body == null || body.isEmpty()) {
            return null;
        }
        Matcher matcher = FULL_SHA.matcher(body);
        if (!matcher.find()) {
            return null;
        }
        return matcher.group(1).toLowerCase(Locale.US);
    }

    private static String shaSuffix(String text) {
        Semver semver = parseSemver(text);
        if (semver == null) {
            return "";
        }
        return semver.sha;
    }

    private static String emptyToNull(String value) {
        return value == null || value.isEmpty() ? null : value;
    }

    private static Semver parseSemver(String text) {
        if (text == null) {
            return null;
        }
        Matcher matcher = SEMVER.matcher(text.trim());
        if (!matcher.matches()) {
            return null;
        }
        try {
            int major = Integer.parseInt(matcher.group(1));
            int minor = Integer.parseInt(matcher.group(2));
            int patch = Integer.parseInt(matcher.group(3));
            String sha = matcher.group(4) == null ? "" : matcher.group(4).toLowerCase(Locale.US);
            return new Semver(major, minor, patch, sha);
        } catch (NumberFormatException e) {
            return null;
        }
    }

    private static String normalizeSha(String sha) {
        if (sha == null) {
            return "";
        }
        return sha.trim().toLowerCase(Locale.US);
    }

    private static boolean isHexSha(String sha) {
        if (sha == null || sha.length() < 7 || sha.length() > 40) {
            return false;
        }
        for (int i = 0; i < sha.length(); i++) {
            char c = sha.charAt(i);
            boolean hex = (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f');
            if (!hex) {
                return false;
            }
        }
        return true;
    }

    private static final class Semver {
        final int major;
        final int minor;
        final int patch;
        final String sha;

        Semver(int major, int minor, int patch, String sha) {
            this.major = major;
            this.minor = minor;
            this.patch = patch;
            this.sha = sha;
        }

        int compare(Semver other) {
            int c = Integer.compare(major, other.major);
            if (c != 0) {
                return c;
            }
            c = Integer.compare(minor, other.minor);
            if (c != 0) {
                return c;
            }
            return Integer.compare(patch, other.patch);
        }
    }
}
