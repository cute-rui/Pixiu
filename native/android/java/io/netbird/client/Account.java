package io.netbird.client;

import android.content.Context;
import android.content.Intent;
import io.netbird.client.tool.*;
import io.netbird.gomobile.android.ErrListener;
import org.json.JSONArray;
import org.json.JSONObject;
import java.util.LinkedHashSet;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.TimeUnit;

/** SDK operations shared with the Android VPN service. Never send secrets back to the view. */
final class Account {
    static JSONObject request(Context context,VPNService.MyLocalBinder service,String op,String arg) throws Exception {
        var policy=MDMBridge.restrictions(context);
        var profiles=new ProfileManagerWrapper(context);
        var prefs=new Preferences(context);
        var result=new JSONObject();
        if(op.endsWith("profile") || op.equals("profiles")) {
            if(policy.features.disableProfiles) throw new SecurityException();
            switch(op) {
                case "add-profile": profiles.addProfile(arg); break;
                case "switch-profile": profiles.switchProfile(arg); break;
                case "logout-profile": profiles.logoutProfile(arg); break;
                case "remove-profile": profiles.removeProfile(arg); break;
                case "rename-profile":
                    JSONArray values=new JSONArray(arg);
                    profiles.renameProfile(values.getString(0),values.getString(1));
                    break;
                case "profiles": break;
                default: throw new IllegalArgumentException();
            }
            var list=new JSONArray();
            for(var p:profiles.listProfiles())
                list.put(new JSONObject().put("id",p.getID()).put("name",p.getName()).put("active",p.isActive()));
            return result.put("profiles",list);
        }
        if(op.startsWith("apps")) {
            if (policy.features.disableUpdateSettings || policy.mdm.managesSplitTunnel()) throw new SecurityException();
            var store=new SplitTunnelStore(context);
            var config=store.load();
            var mode=config.getMode();
            var excluded=new LinkedHashSet<>(config.getExcluded());
            var included=new LinkedHashSet<>(config.getIncluded());
            if (op.equals("apps-mode")) mode=SplitTunnelConfig.Mode.valueOf(arg);
            var current=mode==SplitTunnelConfig.Mode.INCLUDE?included:excluded;
            if(op.equals("apps-toggle")&&!current.remove(arg)) current.add(arg);
            if(!op.equals("apps")) {
                store.save(new SplitTunnelConfig(mode,excluded,included));
                if(service!=null) service.applySplitTunneling();
            }
            var packages=context.getPackageManager();
            var items=new JSONArray();
            var seen=new java.util.HashSet<String>();
            for(var a:packages.queryIntentActivities(new Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER),0)){
                String name=a.activityInfo.packageName;
                if(name.equals(context.getPackageName())||!seen.add(name)||SplitTunnelConfig.ALWAYS_EXCLUDED.contains(name)) continue;
                items.put(new JSONObject().put("name",a.loadLabel(packages).toString()).put("id",name).put("selected",current.contains(name)));
            }
            return result.put("apps",items).put("mode",mode.name());
        }
        String path=profiles.getActiveConfigPath();
        var cfg=MDMBridge.openPreferences(context,path);
        if (op.equals("server")) {
            if (policy.features.disableUpdateSettings || policy.mdm.managesManagementURL()) throw new SecurityException();
            if (service==null || service.isRunning()) throw new IllegalStateException();
            var keys=new JSONArray(arg);
            String url=keys.getString(0),key=keys.getString(1);
            cfg.setManagementURL(url);
            cfg.commit();
            if(!key.isEmpty()) {
                var done=new CompletableFuture<Boolean>();
                MDMBridge.newAuth(context,path,url).loginWithSetupKeyAndSaveConfig(new ErrListener(){
                    public void onSuccess(){done.complete(true);}
                    public void onError(Exception e){done.completeExceptionally(e);}
                },key,android.os.Build.MODEL);
                done.get(22,TimeUnit.SECONDS);
            }
            service.syncPixiuSubscription(SrvAdoption.AUTO,null);
            return result.put("message","管理服务器已保存");
        }
        if(policy.features.disableUpdateSettings || policy.mdm.hidesAdvancedView()) throw new SecurityException();
        if(op.equals("toggle")||op.equals("psk")) {
            String option=op.equals("psk")?"psk":arg;
            switch(option) {
                case "psk": cfg.setPreSharedKey(arg); break;
                case "relay":
                    if(prefs.isConnectionForceRelayed()) prefs.disableForcedRelayConnection();
                    else prefs.enableForcedRelayConnection();
                    break;
                case "trace":
                    if(prefs.isTraceLogEnabled()) prefs.disableTraceLog(); else prefs.enableTraceLog();
                    break;
                case "rosen": cfg.setRosenpassEnabled(!cfg.getRosenpassEnabled()); break;
                case "permissive": cfg.setRosenpassPermissive(!cfg.getRosenpassPermissive()); break;
                case "ipv6": cfg.setDisableIPv6(!cfg.getDisableIPv6()); break;
                case "jobs": cfg.setRemoteJobsAllowed(!cfg.getRemoteJobsAllowed()); break;
                case "inbound": cfg.setBlockInbound(!cfg.getBlockInbound()); break;
                case "dns": cfg.setDisableDNS(!cfg.getDisableDNS()); break;
                case "clientRoutes": cfg.setDisableClientRoutes(!cfg.getDisableClientRoutes()); break;
                case "serverRoutes": cfg.setDisableServerRoutes(!cfg.getDisableServerRoutes()); break;
                case "ssh": cfg.setServerSSHAllowed(!cfg.getServerSSHAllowed()); break;
                case "sftp": cfg.setEnableSSHSFTP(!cfg.getEnableSSHSFTP()); break;
                default: throw new IllegalArgumentException();
            }
            if (!option.equals("relay")&&!option.equals("trace")) cfg.commit();
            result.put("message","已保存，重连后生效");
        } else if (!op.equals("preferences")) throw new IllegalArgumentException();
        return result.put("preferences",new JSONObject()
            .put("relay",prefs.isConnectionForceRelayed()).put("trace",prefs.isTraceLogEnabled())
            .put("rosen",cfg.getRosenpassEnabled()).put("permissive",cfg.getRosenpassPermissive())
            .put("ipv6",cfg.getDisableIPv6()).put("jobs",cfg.getRemoteJobsAllowed()).put("inbound",cfg.getBlockInbound())
            .put("dns",cfg.getDisableDNS()).put("clientRoutes",cfg.getDisableClientRoutes())
            .put("serverRoutes",cfg.getDisableServerRoutes()).put("ssh",cfg.getServerSSHAllowed())
            .put("sftp",cfg.getEnableSSHSFTP()));
    }
}
