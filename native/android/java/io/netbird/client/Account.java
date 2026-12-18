package io.netbird.client;

import android.content.Context;
import io.netbird.client.tool.*;
import io.netbird.gomobile.android.ErrListener;
import io.netbird.gomobile.android.Android;
import org.json.JSONArray;
import org.json.JSONObject;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.TimeUnit;

/** SDK operations shared with the Android VPN service. Never send secrets back to the view. */
final class Account {
    static JSONObject request(Context context,PixiuVpn.Session service,String op,String arg) throws Exception {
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
                case "remove-profile":
                    profiles.removeProfile(arg);
                    AppRouting.forget(context, arg);
                    break;
                case "rename-profile":
                    JSONArray values=new JSONArray(arg);
                    profiles.renameProfile(values.getString(0),values.getString(1));
                    break;
                case "profiles": break;
                default: throw new IllegalArgumentException();
            }
            var list=new JSONArray();
            for(var p:profiles.listProfiles()) {
                var row=new JSONObject().put("id",p.getID()).put("name",p.getName()).put("active",p.isActive());
                try {
                    var cfg=MDMBridge.openPreferences(context,profiles.getConfigPath(p.getID()));
                    row.put("address",cfg.getManagementURL());
                } catch(Exception unreadable) {
                    // Allow switching away from or removing an unreadable profile.
                    row.put("address","");
                }
                list.put(row);
            }
            return result.put("profiles",list);
        }
        if(op.startsWith("apps")) {
            if (policy.features.disableUpdateSettings || policy.mdm.managesSplitTunnel()) throw new SecurityException();
            return AppRouting.request(context, service, profiles.getActiveProfile().getID(), op, arg);
        }
        String path=profiles.getActiveConfigPath();
        var cfg=MDMBridge.openPreferences(context,path);
        if (op.equals("discover")) {
            if (policy.features.disableNetworks) throw new SecurityException();
            String servers=String.join("\n",PhysicalDns.servers(context));
            return new JSONObject(Android.pixiuDiscover(cfg.getManagementURL(),servers,
                service!=null && service.isRunning() ? service::protectDns : null));
        }
        if (op.equals("server-info")) {
            return result.put("management",new JSONObject()
                .put("account",profiles.getActiveProfile().getName())
                .put("address",cfg.getManagementURL())
                .put("managed",policy.features.disableUpdateSettings || policy.mdm.managesManagementURL()));
        }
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
        if(policy.mdm.hidesAdvancedView()) throw new SecurityException();
        var mdm=policy.mdm;
        var locked=new JSONObject()
            .put("psk",mdm.preSharedKey).put("rosen",mdm.rosenpassEnabled)
            .put("permissive",mdm.rosenpassPermissive).put("ssh",mdm.allowServerSSH!=null)
            .put("clientRoutes",mdm.disableClientRoutes).put("serverRoutes",mdm.disableServerRoutes)
            .put("inbound",mdm.blockInbound).put("jobs",MDMBridge.manages(context,"allowRemoteJobs"));
        if(op.equals("toggle")||op.equals("psk")) {
            String option=op.equals("psk")?"psk":arg;
            if (policy.features.disableUpdateSettings || locked.optBoolean(option)) throw new SecurityException();
            switch(option) {
                case "psk":
                    if (!op.equals("psk")) throw new IllegalArgumentException();
                    cfg.setPreSharedKey(arg);
                    break;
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
                case "firewall": cfg.setDisableFirewall(!cfg.getDisableFirewall()); break;
                case "clientRoutes": cfg.setDisableClientRoutes(!cfg.getDisableClientRoutes()); break;
                case "serverRoutes": cfg.setDisableServerRoutes(!cfg.getDisableServerRoutes()); break;
                case "ssh": cfg.setServerSSHAllowed(!cfg.getServerSSHAllowed()); break;
                case "sftp": cfg.setEnableSSHSFTP(!cfg.getEnableSSHSFTP()); break;
                default: throw new IllegalArgumentException();
            }
            if (!option.equals("relay")&&!option.equals("trace")) cfg.commit();
            result.put("message","已保存，重连后生效");
        } else if (!op.equals("preferences")) throw new IllegalArgumentException();
        return result.put("readOnly",policy.features.disableUpdateSettings).put("locked",locked)
            .put("preferences",new JSONObject()
            .put("hasPsk",cfg.hasPreSharedKey()).put("firewall",cfg.getDisableFirewall())
            .put("relay",prefs.isConnectionForceRelayed()).put("trace",prefs.isTraceLogEnabled())
            .put("rosen",cfg.getRosenpassEnabled()).put("permissive",cfg.getRosenpassPermissive())
            .put("ipv6",cfg.getDisableIPv6()).put("jobs",cfg.getRemoteJobsAllowed()).put("inbound",cfg.getBlockInbound())
            .put("dns",cfg.getDisableDNS()).put("clientRoutes",cfg.getDisableClientRoutes())
            .put("serverRoutes",cfg.getDisableServerRoutes()).put("ssh",cfg.getServerSSHAllowed())
            .put("sftp",cfg.getEnableSSHSFTP()));
    }
}
