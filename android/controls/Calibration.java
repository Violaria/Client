package org.armillary.controls;

import android.app.Activity;
import android.content.Intent;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Point;
import android.os.Bundle;
import android.os.SystemClock;
import android.view.MotionEvent;
import android.view.View;
import android.view.WindowManager;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import org.json.JSONArray;

// A private, time-limited blank surface. The video reader must see the
// current challenge and counter before each probe. No global touch overlay.
public final class Calibration extends Activity {
    private final CountDownLatch End=new CountDownLatch(1);
    private final Point[] Hits=new Point[5];
    private boolean Ready, Down;
    private int Count;
    private volatile boolean Failed;
    private long Challenge;
    private final Point Size=new Point();
    private int Rotation;

    private void Stop() {
        Failed=true;
        End.countDown();
    }
    @Override public void onWindowFocusChanged(boolean Focus) {
        super.onWindowFocusChanged(Focus);
        if (Ready && !Focus) Stop();
        if (Focus) Ready=true;
    }
    @Override public void onPause() {
        Stop();
        super.onPause();
    }
    @Override public void onCreate(Bundle State) {
        super.onCreate(State);
        overridePendingTransition(0,0);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        Challenge=getIntent().getLongExtra("Challenge",0);
        Rotation=getIntent().getIntExtra("Rotation",-1);
        Size.set(getIntent().getIntExtra("Width",0),getIntent().getIntExtra("Height",0));
        View Surface=new View(this) {
            final Paint Ink=new Paint();
            final int[] Origin=new int[2];
            @Override protected void onDraw(Canvas C) {
                C.drawColor(0xff101010);
                if (Failed || !Ready || !hasWindowFocus()) return;
                Point Now=new Point();
                getDisplay().getRealSize(Now);
                if (!Now.equals(Size) || getDisplay().getRotation()*90!=Rotation) { Stop(); return; }
                getLocationOnScreen(Origin);
                C.translate(-Origin[0],-Origin[1]);
                // 32 challenge bits and three counter bits. The two copies
                // leave room for a marker overlapping one of the rows.
                long Code=(Challenge<<3)|Count;
                for (int I=0; I<35; I++) {
                    Ink.setColor(((Code>>I)&1)==0 ? 0xff0040ff : 0xffffffff);
                    for (int Y:new int[]{Size.y/3,2*Size.y/3})
                        C.drawRect((I+3)*Size.x/41f,Y-Size.y/50f,(I+4)*Size.x/41f,Y+Size.y/50f,Ink);
                }
                if (Count>0) {
                    Point P=Hits[Count-1];
                    Ink.setColor(0xffff0000);
                    C.drawCircle(P.x+.5f,P.y+.5f,Math.min(Size.x,Size.y)/38f,Ink);
                }
                // Keep static encoders emitting fresh, independently dated frames.
                Ink.setColor((SystemClock.uptimeMillis()/80%2)==0?0xffffffff:0xff000000);
                C.drawRect(Size.x/4f,Size.y/5f,Size.x/3f,Size.y/4f,Ink);
            }
            @Override public boolean onTouchEvent(MotionEvent E) {
                if (!Ready || !hasWindowFocus() || Failed || E.getPointerCount()!=1 ||
                        (E.getFlags()&MotionEvent.FLAG_WINDOW_IS_OBSCURED)!=0 || Count>=Hits.length) {
                    Stop();
                    return true;
                }
                switch (E.getActionMasked()) {
                    case MotionEvent.ACTION_DOWN:
                        if (Down) Stop();
                        Down=true;
                        break;
                    case MotionEvent.ACTION_MOVE: break;
                    case MotionEvent.ACTION_UP:
                        if (!Down) { Stop(); break; }
                        Down=false;
                        Hits[Count++]=new Point(Math.round(E.getRawX()),Math.round(E.getRawY()));
                        invalidate();
                        if (Count==Hits.length) postDelayed(End::countDown,850);
                        break;
                    default: Stop();
                }
                return true;
            }
        };
        setContentView(Surface);
        View Root=getWindow().getDecorView();
        Root.postDelayed(()->{ Stop(); finishAndRemoveTask(); },9000);
        Root.post(new Runnable() {
            @Override public void run() {
                if (Failed || isFinishing()) return;
                Surface.invalidate();
                Root.postDelayed(this,80);
            }
        });
    }

    static JSONArray Measure(Bridge Owner,Point Size,int Rotation,long Challenge) throws Exception {
        if (Challenge<=0 || Challenge>0xffffffffL) throw new SecurityException();
        Intent Open=new Intent(Owner.getTargetContext(),Calibration.class);
        Open.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_NO_ANIMATION
            | Intent.FLAG_ACTIVITY_EXCLUDE_FROM_RECENTS);
        Open.putExtra("Challenge",Challenge).putExtra("Width",Size.x)
            .putExtra("Height",Size.y).putExtra("Rotation",Rotation);
        Calibration Surface=(Calibration)Owner.startActivitySync(Open);
        try {
            if (!Surface.End.await(8,TimeUnit.SECONDS) || Surface.Failed ||
                    Surface.Count!=5 || !Surface.hasWindowFocus()) throw new SecurityException();
            JSONArray Result=new JSONArray();
            for (Point P:Surface.Hits) Result.put(new JSONArray().put(P.x).put(P.y));
            return Result;
        } finally {
            Owner.runOnMainSync(()->{Surface.finishAndRemoveTask(); Surface.overridePendingTransition(0,0);});
            Owner.waitForIdleSync();
        }
    }
}
