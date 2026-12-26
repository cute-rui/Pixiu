package io.netbird.client;

import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.util.Base64;
import io.netbird.client.tool.SplitTunnelConfig;
import io.netbird.client.tool.SplitTunnelConfig.Mode;
import io.netbird.client.tool.SplitTunnelStore;
import io.netbird.client.tool.VPNService;
import org.json.JSONArray;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.util.HashSet;
import java.util.LinkedHashSet;
import java.util.Set;

/** Local shortcuts for the active account. Only SplitTunnelStore controls the VPN. */
final class AppRouting {
    private static final String PREFS = "pixiu.appScenes";

    static final class InvalidScene extends Exception {
        InvalidScene(String message) { super(message); }
    }

    static void forget(Context context, String profile) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().remove(profile).apply();
    }

    static JSONObject request(Context context, VPNService.MyLocalBinder service,
                              String profile, String op, String arg) throws Exception {
        var store = new SplitTunnelStore(context);
        var config = store.load();
        var excluded = new LinkedHashSet<>(config.getExcluded());
        var included = new LinkedHashSet<>(config.getIncluded());
        var prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        var scenes = new JSONObject(prefs.getString(profile, "{}"));
        var result = new JSONObject();
        Mode mode = config.getMode();
        if (op.equals("apps-mode")) mode = Mode.valueOf(arg);
        if (op.equals("apps-use")) mode = Mode.valueOf(scenes.getJSONObject(arg).getString("mode"));
        Set<String> current = mode == Mode.INCLUDE ? included :
                mode == Mode.EXCLUDE ? excluded : new LinkedHashSet<>();

        switch (op) {
            case "apps":
                break;
            case "apps-save":
                String name = arg.trim();
                if (name.isEmpty() || name.codePointCount(0, name.length()) > 24)
                    throw new InvalidScene("情景名称需要 1 至 24 个字符");
                if (scenes.has(name)) throw new InvalidScene("情景名称已存在，请换一个名称");
                if (mode != Mode.OFF && current.isEmpty()) throw new InvalidScene("请先选择应用");
                scenes.put(name, new JSONObject().put("mode", mode.name()).put("ids", new JSONArray(current)));
                result.put("message", "情景已保存");
                break;
            case "apps-delete":
                scenes.remove(arg);
                result.put("message", "情景已删除");
                break;
            case "apps-use":
                current.clear();
                var saved = scenes.getJSONObject(arg).getJSONArray("ids");
                for (int i = 0; i < saved.length(); i++) {
                    String id = saved.getString(i);
                    try {
                        context.getPackageManager().getApplicationInfo(id, 0);
                    } catch (PackageManager.NameNotFoundException e) {
                        throw new InvalidScene("情景中有应用已卸载，请重新选择并保存");
                    }
                    current.add(id);
                }
                result.put("message", "已切换至 " + arg);
                break;
            case "apps-toggle":
                if (mode == Mode.OFF || context.getPackageName().equals(arg) ||
                        SplitTunnelConfig.ALWAYS_EXCLUDED.contains(arg)) throw new IllegalArgumentException();
                if (!current.remove(arg)) current.add(arg);
                break;
            case "apps-mode":
                break;
            default:
                throw new IllegalArgumentException();
        }
        if (op.equals("apps-save") || op.equals("apps-delete")) {
            if (!prefs.edit().putString(profile, scenes.toString()).commit()) throw new IOException();
        } else if (!op.equals("apps")) {
            store.save(new SplitTunnelConfig(mode, excluded, included));
            if (service != null) service.applySplitTunneling();
        }

        // The all-apps mode never renders the catalog. Release it when leaving
        // a filtered mode, and load it once on entering or refreshing one.
        if (mode == Mode.OFF) result.put("apps",new JSONArray());
        else if (op.equals("apps") || config.getMode()==Mode.OFF)
            result.put("apps",installedApps(context));

        var shortcuts = new JSONArray();
        var names = scenes.keys();
        while (names.hasNext()) {
            String name = names.next();
            var scene = scenes.getJSONObject(name);
            var ids = scene.getJSONArray("ids");
            boolean active = scene.getString("mode").equals(mode.name()) && ids.length() == current.size();
            for (int i = 0; active && i < ids.length(); i++) active = current.contains(ids.getString(i));
            shortcuts.put(new JSONObject().put("name", name).put("mode", scene.getString("mode"))
                    .put("count", ids.length()).put("active", active));
        }
        return result.put("appFilter", new JSONObject().put("mode", mode.name())
                .put("selected", new JSONArray(current)).put("scenes", shortcuts));
    }

    private static JSONArray installedApps(Context context) throws Exception {
        var pm = context.getPackageManager();
        var intent = new Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER);
        var apps = pm.queryIntentActivities(intent, 0);
        apps.sort(new ResolveInfo.DisplayNameComparator(pm));
        var items = new JSONArray();
        var seen = new HashSet<String>();
        var bitmap = Bitmap.createBitmap(72, 72, Bitmap.Config.ARGB_8888);
        var canvas = new Canvas(bitmap);
        var png = new ByteArrayOutputStream();
        for (var app : apps) {
            String id = app.activityInfo.packageName;
            if (id.equals(context.getPackageName()) || !seen.add(id) ||
                    SplitTunnelConfig.ALWAYS_EXCLUDED.contains(id)) continue;
            var item = new JSONObject().put("name", app.loadLabel(pm).toString()).put("id", id);
            try {
                var image = app.loadIcon(pm);
                bitmap.eraseColor(0);
                png.reset();
                image.setBounds(0, 0, bitmap.getWidth(), bitmap.getHeight());
                int save = canvas.save();
                try { image.draw(canvas); }
                finally { canvas.restoreToCount(save); }
                if (bitmap.compress(Bitmap.CompressFormat.PNG, 100, png))
                    item.put("icon", "data:image/png;base64," + Base64.encodeToString(png.toByteArray(), Base64.NO_WRAP));
            } catch (RuntimeException ignored) {
                // A missing or broken drawable must not hide the application.
            }
            items.put(item);
        }
        bitmap.recycle();
        return items;
    }
}
