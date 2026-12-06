package io.netbird.client.update;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import java.io.IOException;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

import org.junit.Test;

import io.netbird.client.update.AndroidReleaseUpdate.Installed;
import io.netbird.client.update.AndroidReleaseUpdate.Offer;
import io.netbird.client.update.AndroidReleaseUpdate.RemoteRelease;

public class AndroidReleaseUpdateTest {
    private static final String OLD = "6a9d804072ba211b92ea93ae329f4ea3c0dd2f2e";
    private static final String NEWER = "5a366680b73ec24b05e0e859843dd838df6496e7";
    private static final String OTHER = "cccccccccccccccccccccccccccccccccccccccc";

    @Test
    public void due_isOncePerInterval() {
        long interval = AndroidReleaseUpdate.CHECK_INTERVAL_MS;
        assertEquals(6L * 60L * 60L * 1000L, interval);
        assertTrue(AndroidReleaseUpdate.due(1_000L, 0L));
        assertFalse(AndroidReleaseUpdate.due(10_000L, 10_000L));
        assertFalse(AndroidReleaseUpdate.due(10_000L + interval - 1L, 10_000L));
        assertTrue(AndroidReleaseUpdate.due(10_000L + interval, 10_000L));
        assertTrue(AndroidReleaseUpdate.due(10_000L, 50_000L));
    }

    @Test
    public void rollingTagWithoutACommitIsNotAnUpdate() {
        Installed installed = devBuild(OLD, 1_000L);
        RemoteRelease rolling = new RemoteRelease(
                "prerelease", false, "main", "no commit in these notes", apk("prerelease"));
        assertNull(AndroidReleaseUpdate.choose(installed, Collections.singletonList(rolling), times()));
    }

    @Test
    public void recreatingTheRollingTagForTheSameCommitIsNotNewer() {
        Installed installed = devBuild(NEWER, 2_000L);
        assertNull(AndroidReleaseUpdate.choose(
                installed,
                Arrays.asList(rolling(NEWER), versioned(OLD)),
                times(NEWER, 9_000L, OLD, 1_000L)));
        assertEquals(9999, installed.versionCode);
    }

    @Test
    public void shortShaMatchesTheFullCommit() {
        Installed installed = new Installed("2.6.0-" + OLD.substring(0, 7), 9999, "", 2_000L);
        RemoteRelease versioned = versioned(OLD);
        assertNull(AndroidReleaseUpdate.choose(installed, Collections.singletonList(versioned), times(OLD, 5_000L)));
    }

    @Test
    public void olderReleaseIsIgnored() {
        Installed installed = devBuild(NEWER, 2_000L);
        assertNull(AndroidReleaseUpdate.choose(
                installed,
                Collections.singletonList(versioned(OLD)),
                times(OLD, 1_000L)));
    }

    @Test
    public void higherSemverOnAnOlderCommitIsNotNewer() {
        Installed installed = new Installed("2.6.0-" + NEWER.substring(0, 7), 9999, NEWER, 2_000L);
        RemoteRelease futureNumber = new RemoteRelease(
                "9.0.0-" + OLD.substring(0, 7),
                false,
                OLD,
                "from main `" + OLD + "`",
                apk("9.0.0-" + OLD.substring(0, 7)));
        assertNull(AndroidReleaseUpdate.choose(installed, Collections.singletonList(futureNumber), times(OLD, 1_000L)));
    }

    @Test
    public void rollingTagNewerCommitIsTheUpdateAndVersionCodeDoesNotMatter() {
        List<RemoteRelease> releases = Arrays.asList(rolling(NEWER), versioned(OLD));
        Map<String, Long> commits = times(NEWER, 2_000L, OLD, 1_000L);
        Offer lowCode = AndroidReleaseUpdate.choose(devBuild(OLD, 1_000L, 1), releases, commits);
        Offer highCode = AndroidReleaseUpdate.choose(devBuild(OLD, 1_000L, 9999), releases, commits);
        assertEquals(NEWER.substring(0, 7), lowCode.version);
        assertEquals(apk("prerelease"), lowCode.apkUrl);
        assertEquals(lowCode.version, highCode.version);
        assertEquals(lowCode.apkUrl, highCode.apkUrl);
        assertEquals(lowCode.sha, highCode.sha);
    }

    @Test
    public void laterCommitWinsOverAnOlderVersionedTag() {
        Installed installed = new Installed("1.0.0-" + OTHER.substring(0, 7), 9999, OTHER, 100L);
        Offer offer = AndroidReleaseUpdate.choose(
                installed,
                Arrays.asList(versioned(OLD), rolling(NEWER)),
                times(OLD, 1_000L, NEWER, 2_000L));
        assertEquals(NEWER.substring(0, 7), offer.version);
        assertEquals("prerelease", offer.tag);
    }

    @Test
    public void equalCommitTimePrefersTheVersionedTag() {
        Installed installed = new Installed("1.0.0-" + OTHER.substring(0, 7), 9999, OTHER, 100L);
        Offer offer = AndroidReleaseUpdate.choose(
                installed,
                Arrays.asList(rolling(NEWER), versioned(OLD)),
                times(NEWER, 2_000L, OLD, 2_000L));
        assertEquals("2.6.0-" + OLD.substring(0, 7), offer.version);
    }

    @Test
    public void higherSemverWithoutAReleaseTimeStillBeatsAnOlderInstalledCommit() {
        Installed installed = new Installed("2.6.0-" + OLD.substring(0, 7), 9999, OLD, 2_000L);
        String tag = "2.7.0-bbbbbbb";
        String sha = "bbbbbbb111111111111111111111111111111111";
        RemoteRelease release = new RemoteRelease(tag, false, sha, "", apk(tag));
        Offer offer = AndroidReleaseUpdate.choose(installed, Collections.singletonList(release), times());
        assertEquals(tag, offer.version);
        assertNull(AndroidReleaseUpdate.choose(
                installed,
                Collections.singletonList(rolling(NEWER)),
                times()));
    }

    @Test
    public void higherSemverIsNewerWhenNeitherCommitTimeIsKnown() {
        Installed installed = new Installed("2.6.0-" + OLD.substring(0, 7), 9999, "", 0L);
        String tag = "2.7.0-bbbbbbb";
        String sha = "bbbbbbb111111111111111111111111111111111";
        RemoteRelease release = new RemoteRelease(tag, false, sha, "from main `" + sha + "`", apk(tag));
        Offer offer = AndroidReleaseUpdate.choose(installed, Collections.singletonList(release), times());
        assertEquals(tag, offer.version);
        assertEquals(apk(tag), offer.apkUrl);
    }

    @Test
    public void sameSemverDifferentShaWithoutTimesIsNotNewer() {
        Installed installed = new Installed("2.6.0-" + OLD.substring(0, 7), 9999, OLD, 0L);
        assertNull(AndroidReleaseUpdate.choose(
                installed,
                Collections.singletonList(versioned(NEWER)),
                times()));
    }

    @Test
    public void developmentBuildWithoutACommitDoesNotTreatTheRollingTagAsNewer() {
        Installed installed = new Installed("development", 9999, "", 0L);
        assertNull(AndroidReleaseUpdate.choose(
                installed,
                Collections.singletonList(rolling(NEWER)),
                times(NEWER, 2_000L)));
    }

    @Test
    public void oneSidedCommitTimeIsNotEnough() {
        Installed installed = new Installed("2.6.0-" + OLD.substring(0, 7), 9999, "", 0L);
        String tag = "2.7.0-" + NEWER.substring(0, 7);
        RemoteRelease release = new RemoteRelease(
                tag, false, NEWER, "from main `" + NEWER + "`", apk(tag));
        assertNull(AndroidReleaseUpdate.choose(
                installed,
                Collections.singletonList(release),
                times(NEWER, 2_000L)));
    }

    @Test
    public void draftAabOnlyAndUnknownTagsAreIgnored() {
        Installed installed = devBuild(OLD, 1_000L);
        RemoteRelease draft = new RemoteRelease(
                "2.9.0-aaaaaaaa",
                true,
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "",
                apk("2.9.0-aaaaaaaa"));
        RemoteRelease aabOnly = new RemoteRelease(
                "prerelease",
                false,
                NEWER,
                "at `" + NEWER + "`",
                null);
        RemoteRelease nightly = new RemoteRelease("nightly", false, NEWER, "", apk("nightly"));
        assertNull(AndroidReleaseUpdate.choose(
                installed,
                Arrays.asList(draft, aabOnly, nightly),
                times(NEWER, 9_000L)));
    }

    @Test
    public void disagreeingShasAreIgnored() {
        Installed installed = devBuild(OTHER, 100L);
        RemoteRelease release = new RemoteRelease(
                "2.6.0-" + OLD.substring(0, 7),
                false,
                NEWER,
                "from main `" + NEWER + "`",
                apk("2.6.0-" + OLD.substring(0, 7)));
        assertNull(AndroidReleaseUpdate.resolveSha(release));
        assertNull(AndroidReleaseUpdate.choose(installed, Collections.singletonList(release), times(NEWER, 9_000L)));
    }

    @Test
    public void branchTargetUsesTheCommitInTheNotes() {
        RemoteRelease release = new RemoteRelease(
                "prerelease",
                false,
                "main",
                "Rolling prerelease of main at `" + NEWER + "`.\nhttps://github.com/cute-rui/Pixiu/commit/" + NEWER,
                apk("prerelease"));
        assertEquals(NEWER, AndroidReleaseUpdate.resolveSha(release));
    }

    @Test
    public void apkUrlMustBeTheGithubDownload() {
        assertTrue(AndroidReleaseUpdate.apkUrlAllowed(apk("prerelease")));
        assertTrue(AndroidReleaseUpdate.apkUrlAllowed(apk("2.6.0-" + OLD.substring(0, 7))));
        assertFalse(AndroidReleaseUpdate.apkUrlAllowed(
                "http://github.com/cute-rui/Pixiu/releases/download/prerelease/pixiu-android-arm64-v8a.apk"));
        assertFalse(AndroidReleaseUpdate.apkUrlAllowed("https://example.com/pixiu-android-arm64-v8a.apk"));
        assertFalse(AndroidReleaseUpdate.apkUrlAllowed(apk("prerelease") + ".evil"));
        assertFalse(AndroidReleaseUpdate.apkUrlAllowed(
                "https://github.com/cute-rui/Pixiu/releases/download/prerelease/pixiu-android-arm64-v8a.apk?token=secret"));
        assertFalse(AndroidReleaseUpdate.apkUrlAllowed(apk("prerelease").replace(
                "pixiu-android-arm64-v8a.apk", "pixiu-android.apk")));
        assertFalse(AndroidReleaseUpdate.apkUrlAllowed(apk("prerelease").replace("arm64-v8a", "armeabi-v7a")));
        assertFalse(AndroidReleaseUpdate.apkUrlAllowed(apk("prerelease").replace("arm64-v8a", "x86_64")));
    }

    @Test
    public void httpGetRefusesNonApiUrls() {
        try {
            AndroidReleaseUpdate.httpGet("https://example.com/repos/cute-rui/Pixiu/releases");
            fail("expected refusal");
        } catch (IOException e) {
            assertEquals("refusing update check url", e.getMessage());
        }
    }

    @Test
    public void releasesJsonReadsTheApkAndTheQuotedBody() throws Exception {
        String json = "[{\"tag_name\":\"prerelease\",\"draft\":false,\"target_commitish\":\"main\","
                + "\"body\":\"say \\\"hi\\\"\\n`" + NEWER + "`\","
                + "\"assets\":[{\"name\":\"pixiu-android.apk\",\"browser_download_url\":\"https://example.com/fat.apk\"},"
                + "{\"name\":\"pixiu-android-armeabi-v7a.apk\",\"browser_download_url\":\"https://example.com/v7.apk\"},"
                + "{\"name\":\"pixiu-android-arm64-v8a.apk\",\"browser_download_url\":\"" + apk("prerelease") + "\"}]}]";
        List<AndroidReleaseUpdate.RemoteRelease> releases = AndroidReleaseUpdate.parseReleases(json);
        assertEquals(1, releases.size());
        assertEquals(apk("prerelease"), releases.get(0).apkUrl);
        assertTrue(releases.get(0).body.contains("\"hi\""));
        assertEquals(NEWER, AndroidReleaseUpdate.resolveSha(releases.get(0)));
    }

    @Test
    public void errorObjectIsNotAReleaseList() {
        try {
            AndroidReleaseUpdate.parseReleases("{\"message\":\"API rate limit exceeded\"}");
            fail("expected rejection");
        } catch (IOException e) {
            assertEquals("github releases payload", e.getMessage());
        }
    }

    @Test
    public void checkUsesCommitTimeForTheRollingTagAndSkipsTheInstalledCommit() throws Exception {
        FakeClient client = new FakeClient();
        client.bodies.put(AndroidReleaseUpdate.RELEASES_URL, catalogJson());
        client.bodies.put(AndroidReleaseUpdate.commitUrl(NEWER),
                "{\"commit\":{\"committer\":{\"date\":\"1970-01-01T00:33:20Z\"}}}");
        Offer offer = AndroidReleaseUpdate.check(devBuild(OLD, 1_000L), client);
        assertEquals(NEWER.substring(0, 7), offer.version);
        assertEquals(apk("prerelease"), offer.apkUrl);
        assertEquals(Arrays.asList(AndroidReleaseUpdate.RELEASES_URL, AndroidReleaseUpdate.commitUrl(NEWER)), client.urls);
    }

    @Test
    public void checkSkipsCommitLookupsWhenTheInstalledBuildHasNoTime() throws Exception {
        String tag = "2.7.0-bbbbbbb";
        String sha = "bbbbbbb111111111111111111111111111111111";
        String json = "[{\"tag_name\":\"" + tag + "\",\"draft\":false,\"target_commitish\":\"" + sha + "\","
                + "\"body\":\"from main `" + sha + "`\","
                + "\"assets\":[{\"name\":\"pixiu-android-arm64-v8a.apk\",\"browser_download_url\":\"" + apk(tag) + "\"}]}]";
        FakeClient client = new FakeClient();
        client.bodies.put(AndroidReleaseUpdate.RELEASES_URL, json);
        Installed installed = new Installed("2.6.0-" + OLD.substring(0, 7), 9999, OLD, 0L);
        Offer offer = AndroidReleaseUpdate.check(installed, client);
        assertEquals(tag, offer.version);
        assertEquals(Collections.singletonList(AndroidReleaseUpdate.RELEASES_URL), client.urls);
    }

    @Test
    public void parseCommitUnixReadsTheCommitterDate() throws Exception {
        long unix = AndroidReleaseUpdate.parseCommitUnix(
                "{\"sha\":\"" + NEWER + "\",\"commit\":{\"committer\":{\"date\":\"1970-01-01T00:33:20Z\"}}}");
        assertEquals(2_000L, unix);
    }

    private static Installed devBuild(String sha, long commit) {
        return devBuild(sha, commit, 9999);
    }

    private static Installed devBuild(String sha, long commit, int versionCode) {
        return new Installed("development", versionCode, sha, commit);
    }

    private static RemoteRelease rolling(String sha) {
        return new RemoteRelease(
                "prerelease",
                false,
                sha,
                "Rolling prerelease of main at `" + sha + "`.",
                apk("prerelease"));
    }

    private static RemoteRelease versioned(String sha) {
        String tag = "2.6.0-" + sha.substring(0, 7);
        return new RemoteRelease(tag, false, sha, "from main `" + sha + "`", apk(tag));
    }

    private static String apk(String tag) {
        return "https://github.com/cute-rui/Pixiu/releases/download/" + tag + "/pixiu-android-arm64-v8a.apk";
    }

    private static Map<String, Long> times(String sha, long unix) {
        Map<String, Long> map = new HashMap<String, Long>();
        map.put(sha, Long.valueOf(unix));
        return map;
    }

    private static Map<String, Long> times(String sha, long unix, String sha2, long unix2) {
        Map<String, Long> map = times(sha, unix);
        map.put(sha2, Long.valueOf(unix2));
        return map;
    }

    private static Map<String, Long> times() {
        return new HashMap<String, Long>();
    }

    private static String catalogJson() {
        return "["
                + "{\"tag_name\":\"prerelease\",\"draft\":false,\"target_commitish\":\"" + NEWER + "\","
                + "\"body\":\"Rolling prerelease of main at `" + NEWER + "`.\","
                + "\"assets\":[{\"name\":\"pixiu-android-arm64-v8a.apk\",\"browser_download_url\":\"" + apk("prerelease") + "\"}]},"
                + "{\"tag_name\":\"2.6.0-" + OLD.substring(0, 7) + "\",\"draft\":false,\"target_commitish\":\"" + OLD + "\","
                + "\"body\":\"from main `" + OLD + "`\","
                + "\"assets\":[{\"name\":\"pixiu-android-arm64-v8a.apk\",\"browser_download_url\":\"" + apk("2.6.0-" + OLD.substring(0, 7)) + "\"}]}"
                + "]";
    }

    private static final class FakeClient implements AndroidReleaseUpdate.TextClient {
        final Map<String, String> bodies = new HashMap<String, String>();
        final List<String> urls = new ArrayList<String>();

        @Override
        public String get(String url) throws IOException {
            urls.add(url);
            String body = bodies.get(url);
            if (body == null) {
                throw new IOException("missing " + url);
            }
            return body;
        }
    }
}
