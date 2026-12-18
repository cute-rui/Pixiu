package io.netbird.client;

import android.app.PendingIntent;
import android.content.*;
import android.net.VpnService;
import android.os.Build;
import android.os.IBinder;
import android.service.quicksettings.Tile;
import android.service.quicksettings.TileService;
import io.netbird.client.tool.ServiceStateListener;
import io.netbird.client.tool.VPNService;
import io.netbird.client.tool.WifiBlacklist;

/** Toggle an already authorized VPN. Consent, Wi-Fi warnings and SSO stay in Pixiu. */
public final class PixiuTile extends TileService {
    private boolean bound;
    private VPNService.MyLocalBinder vpn;
    private final ServiceStateListener updates=new ServiceStateListener() {
        public void onStarted(){refresh();}
        public void onStopped(){refresh();}
        public void onError(String message){refresh();}
    };
    private final ServiceConnection binding=new ServiceConnection() {
        public void onServiceConnected(ComponentName name,IBinder service) {
            vpn=(VPNService.MyLocalBinder)service;
            vpn.addServiceStateListener(updates);
            refresh();
        }
        public void onServiceDisconnected(ComponentName name){vpn=null;refresh();}
    };
    private void refresh() {
        Tile tile=getQsTile();
        if(tile==null) return;
        tile.setState(vpn==null?Tile.STATE_UNAVAILABLE:vpn.isRunning()?Tile.STATE_ACTIVE:Tile.STATE_INACTIVE);
        tile.updateTile();
    }
    @Override public void onStartListening(){
        super.onStartListening();
        if(!bound) bound=bindService(new Intent(this,VPNService.class),binding,BIND_AUTO_CREATE);
        refresh();
    }
    @Override public void onStopListening(){
        if(vpn!=null)vpn.removeServiceStateListener(updates);
        if(bound)unbindService(binding);
        bound=false;
        vpn=null;
        super.onStopListening();
    }
    @Override public void onClick() {
        if(vpn!=null && vpn.isRunning()){
            vpn.stopEngine();
            return;
        }
        if(vpn!=null && VpnService.prepare(this)==null && !vpn.isLoginRequired() && !WifiBlacklist.listed(this)){
            startForegroundService(new Intent(this,VPNService.class).setAction(VPNService.INTENT_ACTION_START));
            vpn.runEngine(null,false);
            return;
        }
        Intent open = new Intent(this, PixiuActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        if (Build.VERSION.SDK_INT >= 34) {
            startActivityAndCollapse(PendingIntent.getActivity(this, 0, open, PendingIntent.FLAG_IMMUTABLE));
        } else startActivityAndCollapse(open);
    }
}
