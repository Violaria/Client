package org.armillary.motion;

import android.app.Activity;
import android.os.Bundle;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;

// Isolated test surface. The status contains counters and touch distances,
// never field contents. Movement outside the crop keeps a real video stream active.
public final class Targets extends Activity {
    private int Hits, Misses, Moves, Drags;
    private long Longest;
    private final java.util.Set<String> Locations=new java.util.HashSet<>();
    private boolean Seeded;
    private TextView Status;
    private LinearLayout Root;
    private int Dp(int Value) { return Math.round(Value*getResources().getDisplayMetrics().density); }
    private void Update() {
        Root.setBackgroundColor(((Hits+Misses+Drags)%2==0)?0xff306080:0xff806030);
        Status.setText("Hits "+Hits+" Misses "+Misses+" Drags "+Drags+" Moves "+Moves+" Spots "+Locations.size()+" HeldMs "+Longest);
    }
    private void Add(LinearLayout Row,String Name,boolean Intended) {
        Button Target=new Button(this);
        Target.setText(Name);
        Target.setAllCaps(false);
        Target.setMinWidth(0);
        Target.setMinimumWidth(0);
        Target.setPadding(0,0,0,0);
        Target.setOnTouchListener((V,E)->{
            if (Intended && E.getAction()==MotionEvent.ACTION_DOWN)
                Locations.add(Math.round(E.getX())+","+Math.round(E.getY()));
            if (Intended && E.getAction()==MotionEvent.ACTION_UP)
                Longest=Math.max(Longest,E.getEventTime()-E.getDownTime());
            return false;
        });
        Target.setOnClickListener(V->{ if (Intended) Hits++; else Misses++; Update(); });
        Row.addView(Target,Dp(40),Dp(40));
    }
    @Override public void onWindowFocusChanged(boolean Focus) {
        super.onWindowFocusChanged(Focus);
        if (Focus && !Seeded && getIntent().getBooleanExtra("Occupied",false)) {
            Seeded=true;
            android.content.ClipboardManager Board=(android.content.ClipboardManager)getSystemService(CLIPBOARD_SERVICE);
            if (!Board.hasPrimaryClip()) Board.setPrimaryClip(android.content.ClipData.newPlainText("fixture","fixture"));
        }
    }
    @Override public void onCreate(Bundle State) {
        super.onCreate(State);
        if (getIntent().getBooleanExtra("List",false)) {
            ShowList();
            return;
        }
        Root=new LinearLayout(this);
        Root.setOrientation(LinearLayout.VERTICAL);
        Root.setGravity(Gravity.CENTER);
        Status=new TextView(this);
        Root.addView(Status);
        LinearLayout Row=new LinearLayout(this);
        Add(Row,"A",false);
        Add(Row,"B",true);
        Add(Row,"C",false);
        Root.addView(Row,Dp(120),Dp(40));
        EditText Field=new EditText(this);
        Field.setContentDescription("Draft");
        Field.setSingleLine(true);
        Field.setFocusableInTouchMode(true);
        Field.setShowSoftInputOnFocus(false);
        Root.addView(Field,Dp(170),Dp(48));
        Field.requestFocus();
        View Pad=new View(this);
        Pad.setBackgroundColor(0xff386783);
        Pad.setOnTouchListener((V,E)->{
            if (E.getAction()==MotionEvent.ACTION_MOVE) Moves++;
            if (E.getAction()==MotionEvent.ACTION_UP) {Drags++; Update();}
            return true;
        });
        Root.addView(Pad,Dp(250),Dp(120));
        setContentView(Root);
        Update();
        View Pulse=new View(this);
        addContentView(Pulse,new android.widget.FrameLayout.LayoutParams(Dp(16),Dp(16)));
        Pulse.animate().translationX(Dp(80)).setDuration(60000).start();
    }

    // A separate run exercises scrolling and a single system Back without
    // submitting a draft or navigating into another application.
    private void ShowList() {
        android.widget.ScrollView List=new android.widget.ScrollView(this);
        LinearLayout Items=new LinearLayout(this);
        Items.setOrientation(LinearLayout.VERTICAL);
        for (int I=0; I<64; I++) {
            TextView Item=new TextView(this);
            Item.setText("Row "+I);
            Item.setGravity(Gravity.CENTER);
            Item.setTextColor(0xffffffff);
            Item.setBackgroundColor((I%2==0)?0xff306080:0xff806030);
            Items.addView(Item,-1,Dp(64));
        }
        List.addView(Items);
        setContentView(List);
    }

    @Override public void onBackPressed() {
        if (!getIntent().getBooleanExtra("List",false)) {
            super.onBackPressed();
            return;
        }
        TextView Done=new TextView(this);
        Done.setGravity(Gravity.CENTER);
        Done.setText("Returned");
        setContentView(Done);
    }
}
