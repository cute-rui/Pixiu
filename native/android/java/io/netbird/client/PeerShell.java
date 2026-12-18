package io.netbird.client;

import android.content.Context;
import android.util.Base64;
import io.netbird.client.tool.ProfileManagerWrapper;
import io.netbird.client.tool.VPNService;
import io.netbird.gomobile.android.SSHClient;
import io.netbird.gomobile.android.SSHTerminalListener;
import io.netbird.gomobile.android.URLOpener;
import java.io.ByteArrayOutputStream;
import java.nio.charset.StandardCharsets;
import org.json.JSONArray;
import org.json.JSONObject;

/** A single peer session. Go verifies the peer registry or the profile's known hosts. */
final class PeerShell {
    private volatile SSHClient active;
    private volatile boolean closed;
    private final ByteArrayOutputStream pending = new ByteArrayOutputStream();

    void disconnect() {
        var session=active;
        active=null;
        closed=true;
        if(session!=null) try { session.close(); } catch(Exception ignored) {}
        synchronized(pending){pending.reset();}
    }

    JSONObject request(Context context, VPNService.MyLocalBinder vpn, URLOpener opener,
                       String op,String arg) throws Exception {
        var response=new JSONObject();
        if(op.equals("ssh-end")) {disconnect(); return response;}
        if(op.equals("ssh-open")) {
            disconnect();
            if(vpn==null || !vpn.isRunning()) throw new IllegalStateException();
            JSONArray pair=new JSONArray(arg);
            var profile=new ProfileManagerWrapper(context).getActiveProfile();
            if(profile==null) throw new IllegalStateException();
            final var client=vpn.newSSHClient();
            active=client;
            closed=false;
            client.setKnownHostsStore(context.getFilesDir().getPath(),profile.getID());
            client.setURLOpener(opener);
            client.setListener(new SSHTerminalListener() {
                public void onConnected() {}
                public void onClose(String reason) {if(active==client)closed=true;}
                public void onError(String message) {if(active==client)closed=true;}
                public void onData(byte[] data) {
                    synchronized(pending) {
                        if(active!=client)return;
                        if(pending.size()+data.length>512*1024) {closed=true;return;}
                        pending.write(data,0,data.length);
                    }
                }
            });
            if(!pair.getString(4).isEmpty())client.trustHostKey(pair.getString(4));
            try {
                client.connect(pair.getString(0),pair.getInt(1),pair.getString(2),pair.getString(3));
                client.startSession(48,24);
                return response.put("ready",true);
            } catch(Exception e) {
                disconnect();
                String error=String.valueOf(e.getMessage());
                String marker="netbird-ssh-hostkey-unknown:";
                int start=error.indexOf(marker);
                if(start>=0) {
                    String key=error.substring(start+marker.length()).trim();
                    if(key.matches("SHA256:[a-zA-Z0-9+/=]{43,44}")) return response.put("key",key);
                }
                if(error.contains("netbird-ssh-password-required"))return response.put("password",true);
                return response.put("failed",true);
            }
        }
        if(active==null) throw new IllegalStateException();
        switch(op){
            case "ssh-write": active.write(arg.getBytes(StandardCharsets.UTF_8));break;
            case "ssh-resize":
                JSONArray size=new JSONArray(arg);
                active.resize(size.getInt(0),size.getInt(1));break;
            case "ssh-read":
                synchronized(pending){
                    response.put("data",Base64.encodeToString(pending.toByteArray(),Base64.NO_WRAP));
                    pending.reset();
                    response.put("closed",closed);
                }
                break;
            default: throw new IllegalArgumentException();
        }
        return response;
    }
}
