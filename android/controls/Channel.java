package org.armillary.controls;

import android.net.LocalServerSocket;
import android.net.LocalSocket;
import android.os.Bundle;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.EOFException;
import java.nio.charset.StandardCharsets;
import java.util.UUID;
import java.util.Timer;
import java.util.TimerTask;
import org.json.JSONObject;

// One ADB stream. Do not expose a network listener or a reusable application token.
final class Channel {
    static void Serve(Bridge Owner) throws Exception {
        String Name="armillary-"+UUID.randomUUID();
        String Proof=UUID.randomUUID().toString();
        LocalServerSocket Server=new LocalServerSocket(Name);
        Timer Watch=new Timer(true);
        try {
            Watch.schedule(new TimerTask() {
                public void run() { try {Server.close();} catch (Exception Ignored) {} }
            },5000);
            Bundle Ready=new Bundle();
            Ready.putString("Channel",Name+" "+Proof);
            Owner.sendStatus(1,Ready);
            try (LocalSocket Peer=Server.accept()) {
                Watch.cancel();
                int Uid=Peer.getPeerCredentials().getUid();
                if (Uid!=2000 && Uid!=0) return;
                Peer.setSoTimeout(5000);
                DataInputStream In=new DataInputStream(Peer.getInputStream());
                DataOutputStream Out=new DataOutputStream(Peer.getOutputStream());
                byte[] Key=new byte[Proof.length()];
                In.readFully(Key);
                if (!Proof.equals(new String(Key,StandardCharsets.US_ASCII))) return;
                Peer.setSoTimeout(60000);
                String Bound=null;
                while (true) {
                    int Length=In.readInt();
                    if (Length<=0 || Length>20480) return;
                    byte[] Bytes=new byte[Length];
                    In.readFully(Bytes);
                    if (Bound==null) {
                        JSONObject First=new JSONObject(new String(Bytes,StandardCharsets.UTF_8));
                        if (!First.getString("Action").equals("Observe")) return;
                        Bound=First.getString("Package");
                    }
                    byte[] Reply=Owner.Handle(Bytes,Bound);
                    Out.writeInt(Reply.length);
                    Out.write(Reply);
                    Out.flush();
                }
            } catch (EOFException Closed) {
                // Normal lease release closes the private stream.
            }
        } finally {
            Watch.cancel();
            Server.close();
        }
    }
}
