package org.armillary.fixture;

import android.app.Activity;
import android.app.AlertDialog;
import android.os.Bundle;
import android.widget.*;

public final class Lab extends Activity {
    private int Count;
    final String Instance = java.util.UUID.randomUUID().toString();
    Button Counter, Dialog;

    @Override public void onResume() {
        super.onResume();
        FixtureState.Foreground = this;
    }

    @Override public void onPause() {
        if (FixtureState.Foreground == this) FixtureState.Foreground = null;
        super.onPause();
    }
    private TextView Status;

    @Override public void onCreate(Bundle State) {
        super.onCreate(State);
        LinearLayout Root = new LinearLayout(this);
        // Android allocates accessibility window IDs per automation connection.
        Root.setContentDescription(Instance);
        Root.setImportantForAccessibility(android.view.View.IMPORTANT_FOR_ACCESSIBILITY_YES);
        Root.setOrientation(LinearLayout.VERTICAL);
        Root.setPadding(48, 64, 48, 64);
        Status = new TextView(this);
        Status.setText("Ready");
        Root.addView(Status);
        EditText Draft = new EditText(this);
        Draft.setContentDescription("Lab.Draft");
        Draft.setSingleLine(true);
        Draft.setShowSoftInputOnFocus(false);
        Draft.setHint("Draft");
        Root.addView(Draft);
        Counter = new Button(this);
        Counter.setContentDescription("Lab.Counter");
        Counter.setText("Count");
        Counter.setOnClickListener(View -> Status.setText("Count " + ++Count));
        Root.addView(Counter);
        Dialog = new Button(this);
        Dialog.setContentDescription("Lab.Dialog");
        Dialog.setText("Show dialog");
        Dialog.setOnClickListener(View -> new AlertDialog.Builder(this).setMessage("Stop")
            .setPositiveButton("Close", null).show());
        Root.addView(Dialog);
        ScrollView List = new ScrollView(this);
        List.setContentDescription("Lab.List");
        LinearLayout Rows = new LinearLayout(this);
        Rows.setOrientation(LinearLayout.VERTICAL);
        for (int Index = 0; Index < 60; ++Index) {
            TextView Item = new TextView(this);
            Item.setText("Item " + Index);
            Item.setHeight(140);
            Rows.addView(Item);
        }
        List.addView(Rows);
        Root.addView(List);
        setContentView(Root);
    }

    @Override public void onBackPressed() {
        Status.setText("Back");
    }
}
