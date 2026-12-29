package org.armillary.controls;

import android.app.UiAutomation;
import android.graphics.Bitmap;
import android.graphics.Point;
import android.graphics.Rect;
import android.os.SystemClock;
import android.util.Base64;
import android.view.InputDevice;
import android.view.MotionEvent;
import org.json.JSONObject;

// Coordinates are relative to the exact crop presented to the local model.
final class Visual {
    static Rect Region(JSONObject Area,int Width,int Height) throws Exception {
        Rect Result=new Rect(Width*Area.getInt("Left")/1000,Height*Area.getInt("Top")/1000,
            Width*Area.getInt("Right")/1000,Height*Area.getInt("Bottom")/1000);
        if (Result.isEmpty() || !new Rect(0,0,Width,Height).contains(Result)) throw new SecurityException();
        return Result;
    }

    static int[] Point(Rect Box,JSONObject Position) throws Exception {
        int X=Position.getInt("X"), Y=Position.getInt("Y");
        if (X<0 || X>1000 || Y<0 || Y>1000) throw new SecurityException();
        return new int[]{Box.left+(Box.width()-1)*X/1000,Box.top+(Box.height()-1)*Y/1000};
    }

    // Compare locally averaged luminance to tolerate video compression.
    static boolean Matches(UiAutomation UI,Rect Box,JSONObject Check,int[] XY,Point Size) throws Exception {
        byte[] Grid=Base64.decode(Check.getString("Sample"),Base64.NO_WRAP);
        if (Grid.length!=48*96 || Math.abs(Size.x*Check.getInt("Height")-Size.y*Check.getInt("Width"))>Size.y*8)
            return false;
        Bitmap Image=UI.takeScreenshot();
        if (Image==null) throw new SecurityException();
        try {
            if (Image.getWidth()!=Size.x || Image.getHeight()!=Size.y) return false;
            int CX=XY==null?-1:(XY[0]-Box.left)*48/Box.width();
            int CY=XY==null?-1:(XY[1]-Box.top)*96/Box.height();
            int Total=0,Local=0,Count=0;
            for (int Y=0;Y<96;Y++) for (int X=0;X<48;X++) {
                int Light=0;
                for (int J=0;J<5;J++) for (int I=0;I<5;I++) {
                    int Pixel=Image.getPixel(Box.left+Box.width()*(10*X+2*I+1)/480,
                        Box.top+Box.height()*(10*Y+2*J+1)/960);
                    Light+=77*((Pixel>>16)&255)+150*((Pixel>>8)&255)+29*(Pixel&255);
                }
                int Error=Math.abs(Light/(256*25)-(Grid[Y*48+X]&255));
                Total+=Error;
                if (XY!=null && Math.abs(CX-X)<=2 && Math.abs(CY-Y)<=2) {
                    Local+=Error;
                    Count++;
                }
            }
            return Total<48*96*19 && (XY==null || Local<Count*13);
        } finally {Image.recycle();}
    }

    // Compare the same display before and after input, with no encoder
    // between the two samples. A selected tab may change color only.
    static int[] Colors(UiAutomation UI,Rect Box) {
        Bitmap Image=UI.takeScreenshot();
        if (Image==null) throw new SecurityException();
        try {
            int[] Pixels=new int[96*96];
            for (int I=0;I<Pixels.length;I++)
                Pixels[I]=Image.getPixel(Box.left+Box.width()*(2*(I%96)+1)/192,
                    Box.top+Box.height()*(2*(I/96)+1)/192);
            return Pixels;
        } finally {Image.recycle();}
    }

    static boolean Changed(int[] Before,int[] After) {
        int Count=0;
        for (int I=0; I<Before.length;I++) {
            int A=Before[I], B=After[I];
            int Difference=Math.abs((A&255)-(B&255))+Math.abs(((A>>8)&255)-((B>>8)&255))
                +Math.abs(((A>>16)&255)-((B>>16)&255));
            if (Difference>100) Count++;
        }
        return Count>Before.length/100;
    }

    private static void Event(UiAutomation UI,long Start,int Type,float X,float Y) {
        MotionEvent Event=MotionEvent.obtain(Start,SystemClock.uptimeMillis(),Type,X,Y,0);
        try {
            Event.setSource(InputDevice.SOURCE_TOUCHSCREEN);
            if (!UI.injectInputEvent(Event,true)) throw new SecurityException();
        } finally {Event.recycle();}
    }

    static void Touch(UiAutomation UI,int[] A,int[] B,int Duration) {
        long Start=SystemClock.uptimeMillis();
        Event(UI,Start,MotionEvent.ACTION_DOWN,A[0],A[1]);
        try {
            while (SystemClock.uptimeMillis()-Start<Duration) {
                SystemClock.sleep(16);
                if (B==null) continue;
                float T=Math.min(1f,(SystemClock.uptimeMillis()-Start)/(float)Duration);
                Event(UI,Start,MotionEvent.ACTION_MOVE,A[0]+T*(B[0]-A[0]),A[1]+T*(B[1]-A[1]));
            }
            int[] End=B==null?A:B;
            Event(UI,Start,MotionEvent.ACTION_UP,End[0],End[1]);
        } catch (RuntimeException Failure) {
            Event(UI,Start,MotionEvent.ACTION_CANCEL,A[0],A[1]);
            throw Failure;
        }
    }
}
