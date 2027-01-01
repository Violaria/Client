package org.armillary.controls;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipDescription;
import android.content.ClipboardManager;
import android.content.Intent;
import android.os.Bundle;
import android.os.PersistableBundle;
import android.os.SystemClock;
import android.view.WindowManager;
import java.util.UUID;
import java.util.concurrent.atomic.AtomicBoolean;

// A non-exported window obtains foreground clipboard access only during an
// explicitly selected paste. Never read an existing item, log it or save it.
public final class Paste extends Activity {
    @Override public void onCreate(Bundle State) {
        super.onCreate(State);
        overridePendingTransition(0,0);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
        getWindow().getDecorView().postDelayed(()->finish(),2500);
    }

    interface Apply { void run() throws Exception; }

    private static void Access(Bridge Owner,String Id,String Text,AtomicBoolean Started) throws Exception {
        Intent Open=new Intent(Owner.getTargetContext(),Paste.class);
        Open.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_NO_ANIMATION
            | Intent.FLAG_ACTIVITY_EXCLUDE_FROM_RECENTS);
        Activity Window=Owner.startActivitySync(Open);
        try {
            long Limit=SystemClock.uptimeMillis()+750;
            while (!Window.hasWindowFocus() && SystemClock.uptimeMillis()<Limit) SystemClock.sleep(10);
            if (!Window.hasWindowFocus() || Window.isFinishing()) throw new SecurityException();
            ClipboardManager Board=(ClipboardManager)Window.getSystemService(CLIPBOARD_SERVICE);
            if (Text!=null) {
                if (Board.hasPrimaryClip()) throw new SecurityException();
                ClipData Data=ClipData.newPlainText(Id,Text);
                PersistableBundle Flags=new PersistableBundle();
                Flags.putBoolean("android.content.extra.IS_SENSITIVE",true);
                ClipDescription.class.getMethod("setExtras",PersistableBundle.class).invoke(Data.getDescription(),Flags);
                if (!Window.hasWindowFocus() || Board.hasPrimaryClip()) throw new SecurityException();
                Owner.Issued=true;
                Started.set(true);
                Board.setPrimaryClip(Data);
            }
            ClipDescription Description=Board.getPrimaryClipDescription();
            if (Description==null || !Id.equals(Description.getLabel())) throw new SecurityException();
            if (Text==null) {
                ClipboardManager.class.getMethod("clearPrimaryClip").invoke(Board);
                if (Board.hasPrimaryClip()) throw new SecurityException();
            }
        } finally {
            Owner.runOnMainSync(()->{Window.finishAndRemoveTask(); Window.overridePendingTransition(0,0);});
            Owner.waitForIdleSync();
        }
    }

    static void Once(Bridge Owner,String Text,Apply Action) throws Exception {
        if (android.os.Build.VERSION.SDK_INT<28 || Text.isEmpty() || Text.length()>128
            || Text.matches("(?s).*[\\p{Cc}\\p{Zl}\\p{Zp}].*")) throw new SecurityException();
        String Id=UUID.randomUUID().toString();
        AtomicBoolean Started=new AtomicBoolean();
        try {
            Access(Owner,Id,Text,Started);
            Action.run();
        } finally {
            if (Started.get()) Access(Owner,Id,null,Started);
        }
    }
}
