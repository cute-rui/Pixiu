package io.netbird.client;

import android.app.Activity;
import android.app.ActivityManager;
import android.app.AlertDialog;
import android.content.*;
import android.os.Bundle;
import android.os.IBinder;
import android.net.Uri;
import android.widget.Toast;
import androidx.browser.customtabs.CustomTabsIntent;
import com.longbridge.nsh.NshHostReply;
import com.longbridge.nsh.NshView;
import io.netbird.client.tool.*;
import io.netbird.gomobile.android.Android;
import io.netbird.gomobile.android.URLOpener;
import io.netbird.gomobile.android.ErrListener;
import org.json.JSONArray;
import org.json.JSONObject;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.io.ByteArrayOutputStream;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** The only application surface. The VPN service owns the engine, even when the activity stops. */
public final class PixiuActivity extends Activity {
    private static final int CONSENT = 21, LOGIN = 22, EXPORT = 23;
    private NshHostReply exportReply;
    private String exportText;
    private final ExecutorService worker = Executors.newSingleThreadExecutor();
    private NshView surface;
    private final PeerShell terminal = new PeerShell();
    private final URLOpener sshLogin = new URLOpener() {
        public void onLoginSuccess() {}
        public void open(String url,String code) {
            Uri uri=Uri.parse(url);
            if (!"https".equals(uri.getScheme()))return;
            runOnUiThread(() -> {
                if(code!=null && !code.isEmpty())toast("SSH 设备代码  "+code);
                try {startActivity(new Intent(Intent.ACTION_VIEW,uri));}
                catch (ActivityNotFoundException e) {toast("请安装浏览器以登录");}
            });
        }
    };
    private volatile PixiuVpn.Session vpn;
    private boolean bound;

    private void toast(String text) {
        runOnUiThread(() -> Toast.makeText(this,text,Toast.LENGTH_LONG).show());
    }
    boolean launchLogin(String address, String code) {
        Uri uri = Uri.parse(address);
        if (!"https".equals(uri.getScheme()) && !"http".equals(uri.getScheme())) return false;
        if (code != null && !code.isEmpty()) toast("设备代码  " + code);
        try {
            Intent tab = new CustomTabsIntent.Builder().build().intent;
            startActivityForResult(tab.setData(uri), LOGIN);
            return true;
        } catch (ActivityNotFoundException e) {
            toast("请安装浏览器以登录");
            return false;
        }
    }

    void finishLogin(boolean success) {
        finishActivity(LOGIN);
        if (!hasWindowFocus()) {
            startActivity(new Intent(this, PixiuActivity.class)
                .setAction(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
                .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP | Intent.FLAG_ACTIVITY_SINGLE_TOP));
        }
        connectionChanged(success);
        if (!success) toast("登录未完成，请重试");
    }

    // Called on the UI thread, without consulting the engine's peer/route locks.
    void connectionChanged(boolean loginSucceeded) {
        var session = vpn;
        String selected = session == null ? "" : session.active;
        var status = new java.util.HashMap<String,Object>();
        status.put("daemonStatus", session == null ? "未连接" : session.state);
        status.put("netbirdIp", session == null ? "" : session.ip);
        status.put("fqdn", session == null ? "" : session.fqdn);
        status.put("exitNotice", session == null ? "" : session.notice);
        status.put("engine", selected.isEmpty() ? "未指定" : selected);
        var event = new java.util.HashMap<String,Object>();
        event.put("status", status);
        event.put("selected", selected);
        event.put("loginSucceeded", loginSucceeded);
        surface.send("pixiu", event);
    }
    private final ServiceConnection binding = new ServiceConnection() {
        public void onServiceConnected(ComponentName c,IBinder service) {
            vpn=(PixiuVpn.Session)service;
            vpn.attach(PixiuActivity.this);
            vpn.refreshForegroundState();
            vpn.syncPixiuSubscription(SrvAdoption.AUTO,null);
            checkIntent(getIntent());
        }
        public void onServiceDisconnected(ComponentName c) {vpn=null;connectionChanged(false);}
    };
    private void extend(NshHostReply reply) {
        var session = vpn;
        var opener = session.login(true);
        session.extendAuthSession(opener,false,new ErrListener() {
            public void onSuccess() {
                if (reply == null) toast("已延长会话");
                else reply.resolve(java.util.Collections.singletonMap("message", "已延长会话"));
            }
            public void onError(Exception e) {
                session.loginFailed(opener);
                if (reply == null) toast("无法延长会话");
                else reply.reject("无法延长会话");
            }
        });
    }
    private void checkIntent(Intent intent) {
        if (vpn!=null && VPNService.ACTION_EXTEND_SESSION.equals(intent.getAction())) {
            intent.setAction(null);
            extend(null);
        }
    }
    @Override protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        checkIntent(intent);
    }
    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        surface=new NshView(this);
        surface.handle("pixiu",this::handle);
        setContentView(surface);
        bound=bindService(new Intent(this,PixiuVpn.class),binding,BIND_AUTO_CREATE|BIND_ABOVE_CLIENT);
        surface.runRustApp("nsh");
    }
    @Override public void onBackPressed() {
        if(surface==null || !surface.handleBack()) super.onBackPressed();
    }
    @Override protected void onResume() {
        super.onResume();
        if (vpn != null) {
            vpn.checkRecovery();
            connectionChanged(false);
        }
        worker.execute(() -> MDMBridge.refresh(this));
    }
    @Override protected void onStop() {
        super.onStop();
        if (!isChangingConfigurations() && vpn!=null) Android.pixiuTrimMemory();
    }
    @Override protected void onDestroy() {
        if (exportReply!=null) exportReply.reject("已取消保存");
        exportReply=null;
        exportText=null;
        if (vpn != null) vpn.detach(this);
        if (bound) unbindService(binding);
        worker.execute(terminal::disconnect);
        worker.shutdown();
        surface.destroy();
        super.onDestroy();
    }
    private void startVpn() {
        if (vpn == null || vpn.isRunning()) return;
        startForegroundService(new Intent(this,PixiuVpn.class).setAction(VPNService.INTENT_ACTION_START));
        vpn.runEngine(vpn.login(false),false);
    }
    private void connect() {
        if(vpn==null) return;
        Intent intent=vpn.prepareVpnIntent(this);
        if(intent==null) startVpn();
        else startActivityForResult(intent,CONSENT);
    }
    @Override protected void onActivityResult(int request,int result,Intent data) {
        super.onActivityResult(request,result,data);
        if (request == LOGIN) {
            if (vpn != null) vpn.browserClosed();
            return;
        }
        if(request==EXPORT && exportReply!=null) {
            var reply=exportReply;
            String content=exportText;
            exportReply=null;
            exportText=null;
            Uri uri=data==null?null:data.getData();
            if (result!=RESULT_OK || uri==null) {
                reply.resolve(java.util.Collections.singletonMap("message","已取消保存"));
                return;
            }
            if (!"content".equals(uri.getScheme())) { reply.reject("请选择文档保存位置"); return; }
            worker.execute(() -> {
                try (var output=getContentResolver().openOutputStream(uri,"wt")) {
                    if (output==null) throw new java.io.IOException();
                    output.write(content.getBytes(StandardCharsets.UTF_8));
                } catch (Exception e) {
                    reply.reject("无法保存日志，请检查存储空间或更换位置");
                    return;
                }
                reply.resolve(java.util.Collections.singletonMap("message","已保存日志"));
            });
            return;
        }
        if(request==CONSENT && result==RESULT_OK && vpn!=null) startVpn();
        else if(request==CONSENT) toast("未授权 VPN");
    }
    private void handle(Object data,NshHostReply reply) {
        Map<?,?> args=(Map<?,?>)data;
        String op=(String)args.get("op"),arg=(String)args.get("arg");
        if ("export-logs".equals(op)) {
            if(exportReply!=null) { reply.reject("正在保存日志"); return; }
            exportReply=reply;
            exportText=arg;
            try {
                startActivityForResult(new Intent(Intent.ACTION_CREATE_DOCUMENT)
                    .addCategory(Intent.CATEGORY_OPENABLE).setType("text/plain")
                    .putExtra(Intent.EXTRA_TITLE,"pixiu-"+System.currentTimeMillis()+".txt"),EXPORT);
            } catch (RuntimeException unavailable) {
                exportReply=null;
                exportText=null;
                reply.reject("无法打开系统文件选择器");
            }
            return;
        }
        if ("up".equals(op)||"down".equals(op)||"extend".equals(op)) {
            if (vpn==null) {reply.reject("服务正在启动，请稍后再试");return;}
            if ("down".equals(op)) {
                vpn.stopEngine();
                worker.execute(terminal::disconnect);
            }
            else if ("extend".equals(op)) {extend(reply); return;}
            else if (WifiBlacklist.listed(this)) {
                new AlertDialog.Builder(this).setMessage(WifiBlacklist.warning(WifiBlacklist.currentSsid(this)))
                    .setPositiveButton("仍然连接",(dialog,idx)->connect()).setNegativeButton("取消",null).show();
            } else connect();
            reply.resolve(java.util.Collections.emptyMap());
            return;
        }
        if ("wifi".equals(op) && !arg.isEmpty() && android.os.Build.VERSION.SDK_INT>=23 &&
                checkSelfPermission("android.permission.ACCESS_FINE_LOCATION")!=0)
            requestPermissions(new String[]{"android.permission.ACCESS_COARSE_LOCATION","android.permission.ACCESS_FINE_LOCATION"},22);
        worker.execute(() -> {
            try { reply.resolve(request(op,arg)); }
            catch(AppRouting.InvalidScene e) {reply.reject(e.getMessage());}
            catch(SecurityException e) {reply.reject("此功能由设备管理策略限制");}
            catch(Exception e) {reply.reject("操作未完成，请检查网络、VPN 和配置");}
        });
    }

    private Object request(String op,String arg) throws Exception {
        var result=new JSONObject();
        if (op.equals("resources")) {
            var ram = new ActivityManager.MemoryInfo();
            getSystemService(ActivityManager.class).getMemoryInfo(ram);
            // PSS includes native allocations and apportions shared pages.
            // Only the app's CPU time is available without privileged access.
            return result.put("total", ram.totalMem).put("used", ram.totalMem - ram.availMem)
                .put("processBytes", android.os.Debug.getPss() * 1024L)
                .put("cores", Runtime.getRuntime().availableProcessors())
                .put("processMs", android.os.Process.getElapsedCpuTime())
                .put("uptimeMs", android.os.SystemClock.uptimeMillis());
        }
        var prefs=new Preferences(this);
        var store=getSharedPreferences("pixiu.native",MODE_PRIVATE);
        var service=vpn;
        var policy=MDMBridge.restrictions(this);
        if (policy.features.disableNetworks &&
                (op.endsWith("-exit")||op.endsWith("route")||op.equals("routes")||op.equals("store")||op.equals("apply")||op.equals("select")||op.equals("test-node")||op.equals("settings")||op.equals("save-local-rules")))
            throw new SecurityException();
        if(op.startsWith("ssh-")) return terminal.request(this,service,sshLogin,op,arg);
        if(op.equals("switch-profile")||op.equals("logout-profile")) terminal.disconnect();
        switch(op) {
            case "local-rules": return result.put("localRules",store.getString("localRules","[]"));
            case "save-local-rules":
                if (service==null) throw new IllegalStateException();
                service.saveLocalRules(arg);
                return result.put("localRules",arg);
            case "fetch": return fetch(arg);
            case "store":
                var saved = new JSONObject(arg);
                if(!store.edit().putString("profile",saved.getString("profile")).commit()) throw new java.io.IOException();
                Android.pixiuUseSavedProfile();
                if (!saved.getBoolean("keep")) prefs.setPixiuNode("");
                return result.put("message","已保存").put("selected","");
            case "apply":
                service.apply(arg);
                if(!store.edit().putString("profile",arg).commit()) throw new java.io.IOException();
                Android.pixiuUseSavedProfile();
                return result.put("message","已应用配置").put("selected",prefs.getPixiuNode());
            case "select":
                return result.put("profile",service.select(arg)).put("selected",arg).put("message","已切换出口");
            case "clear":
                if (service != null) service.clear();
                else prefs.setPixiuNode("");
                return result.put("selected","").put("message","已停用出口");
            case "debug": case "logs":
                boolean start=op.equals("debug") && arg.equals("start");
                var snapshot=new JSONObject(start && android.os.Build.VERSION.SDK_INT>=29
                    ? Android.pixiuStartDebug(new DebugOwner(getApplicationContext()))
                    : Android.pixiuControl("debug",op.equals("logs")?"read":arg));
                if (start) DebugNetwork.start(getApplicationContext());
                else if (!"active".equals(snapshot.getString("debug"))) DebugNetwork.stopCurrent();
                if ("off".equals(snapshot.getString("debug")) && service!=null)
                    snapshot.put("output",service.pixiuLogs());
                return snapshot;
            case "details": return result.put("output",service.pixiuSupportLog());
            case "test-node": case "traffic": case "connections": case "close": case "settings":
                return Android.pixiuControl(op,arg);
            case "select-route": case "deselect-route":
            case "select-exit": case "deselect-exit":
                if(arg.trim().isEmpty()) throw new IllegalArgumentException();
                service.route(arg, op.startsWith("select"), op.endsWith("-exit"));
                // fall through
            case "routes":
                return result.put("routes",service.routes());
            case "wifi":
                prefs.setWifiBlacklist(arg);
                return result.put("wifi",arg).put("message","已保存");
            case "load": result.put("profile",store.getString("profile","")).put("wifi",prefs.getWifiBlacklist()).put("url",prefs.getPixiuSubscription());
            case "status":
                if (service != null && "重连中".equals(service.state)) runOnUiThread(service::checkRecovery);
                boolean details=arg.equals("devices");
                var peers=new JSONObject();
                var rows=new JSONArray();
                var info=service==null || !service.state.equals("已连接") || arg.equals("nodes") ? null : service.peersInfo();
                int count=info==null ? 0 : (int)info.size(), online=0;
                for(int i=0;i<count;i++){
                    var p=info.get(i);
                    if(p==null) continue;
                    long status=p.getConnStatus();
                    if(status==Android.ConnStatusConnected) online++;
                    if(!details) continue;
                    rows.put(new JSONObject().put("fqdn",p.getFQDN()).put("netbirdIp",p.getIP())
                        .put("status",status==Android.ConnStatusConnected?"Connected":status==Android.ConnStatusConnecting?"Connecting":"Idle")
                        .put("connectionType",p.getRelayed()?"Relay":"P2P").put("latency",p.getLatency())
                        .put("transferReceived",p.getBytesRx()).put("transferSent",p.getBytesTx())
                        .put("netbirdIpv6",p.getIPv6()).put("lastWireguardHandshake",p.getLastWireguardHandshake()));
                }
                peers.put("count",count).put("online",online);
                if(details) peers.put("details",rows);
                String selected=service==null?"":service.active;
                String state=service==null?"未连接":service.state;
                String fqdn=service==null?"":service.fqdn;
                String ip=service==null?"":service.ip;
                result.put("remembered",prefs.getPixiuNode());
                return result.put("selected",selected).put("status",new JSONObject()
                    .put("fqdn",fqdn).put("netbirdIp",ip).put("daemonStatus",state)
                    .put("exitNotice",service==null?"":service.notice)
                    .put("engine",selected.isEmpty()?"未指定":selected).put("peers",peers));
            default: return Account.request(this,service,op,arg);
        }
    }
    private static String fetch(String address) throws Exception {
        URL url=new URL(address);
        if (!url.getProtocol().equals("https") && !url.getProtocol().equals("http")) throw new IllegalArgumentException();
        HttpURLConnection conn=(HttpURLConnection)url.openConnection();
        conn.setConnectTimeout(10000);
        conn.setReadTimeout(15000);
        try (var in=conn.getInputStream(); var out=new ByteArrayOutputStream()) {
            byte[] buf=new byte[16384];
            for (int n;(n=in.read(buf))!=-1;) {
                if (out.size()+n>8*1024*1024) throw new java.io.IOException();
                out.write(buf,0,n);
            }
            return new String(out.toByteArray(),StandardCharsets.UTF_8);
        } finally {conn.disconnect();}
    }
}
