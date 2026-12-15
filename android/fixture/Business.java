package org.armillary.fixture;

import android.app.Activity;
import android.os.Bundle;
import android.view.View;
import android.view.WindowManager;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.UUID;
import org.json.JSONArray;
import org.json.JSONObject;

// Disconnected, synthetic scenarios. No accounts, recipient addresses,
// network permission, or implementation of order submission/payment.
public final class Business extends Activity {
    static Business Foreground; // main thread only
    private final String Instance = "Business." + UUID.randomUUID();
    private String Kind;
    private String Account = "Lab-A";
    private String Selected = "Lab-17";
    private String Body = "Lab draft";
    private String Amount = "24.50";
    private boolean Partial;
    private int Generation;
    private TextView Summary;

    @Override public void onCreate(Bundle State) {
        super.onCreate(State);
        String Scenario = getIntent().getStringExtra("Scenario");
        Kind = Scenario == null ? "Unknown" : Scenario;
        if ("Ambiguous".equals(Kind)) { Kind = "OpenChat"; Selected = null; }
        if ("OtherContact".equals(Kind)) { Kind = "SendMessage"; Selected = "Lab-27"; }
        if ("OtherAccount".equals(Kind)) { Kind = "SendMessage"; Account = "Lab-B"; }
        if ("Edited".equals(Kind)) { Kind = "SendMessage"; Body = "Changed draft"; }
        if ("Secure".equals(Kind)) {
            Kind = "Bill";
            getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
        }
        if ("Partial".equals(Kind)) { Kind = "Checkout"; Partial = true; }
        if ("Free".equals(Kind)) { Kind = "Checkout"; Amount = "0.00"; }
        LinearLayout Root = new LinearLayout(this);
        Root.setOrientation(LinearLayout.VERTICAL);
        Root.setPadding(48, 72, 48, 48);
        Root.setContentDescription(Instance);
        Root.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_YES);
        Summary = new TextView(this);
        Summary.setTextSize(20);
        Root.addView(Summary);
        setContentView(Root);
        Refresh();
    }

    @Override public void onResume() {
        super.onResume();
        Foreground = this;
    }

    @Override public void onPause() {
        ++Generation;
        if (Foreground == this) Foreground = null;
        super.onPause();
    }

    // Both rows have the same display name. The active account and a
    // unique contact key must identify exactly one row in its directory.
    private JSONObject AddRecipient(JSONObject Data) throws Exception {
        String[][] Directory = {
            {"Lab-A", "Lab-17", "Lin"},
            {"Lab-A", "Lab-27", "Lin"},
            {"Lab-B", "Lab-17", "Lin"}
        };
        int Matches = 0;
        for (String[] Row : Directory) {
            if (!Row[0].equals(Account) || (Selected != null && !Row[1].equals(Selected))) continue;
            Data.put("Account", Row[0]).put("ContactId", Row[1]).put("Recipient", Row[2]);
            ++Matches;
        }
        if (Matches != 1) throw new SecurityException();
        return Data;
    }

    private JSONObject Details() throws Exception {
        JSONObject Data = new JSONObject().put("Kind", Kind);
        switch (Kind) {
            case "OpenChat":
            case "SendMessage":
                AddRecipient(Data);
                if (Kind.equals("SendMessage")) Data.put("Body", Body);
                return Data;
            case "ChooseMeal":
                return Data.put("Items", "Rice × 1");
            case "Checkout":
                if (!Partial) Data.put("Delivery", "2.50").put("Discount", "0.00")
                    .put("AddressTail", "…17").put("Items", "Rice × 1").put("Merchant", "Lab Café");
                return Data.put("Amount", Amount);
            case "Bill":
                return Data.put("Institution", "Lab Water").put("AccountTail", "0017")
                    .put("Period", "2026-12").put("Amount", "12.50");
            default:
                // No unique contact, an unknown page, or already consumed.
                throw new SecurityException();
        }
    }

    private void Refresh() {
        ++Generation;
        try {
            JSONObject Data = Details();
            StringBuilder Lines = new StringBuilder("Armillary Lab\n\n");
            java.util.Iterator<String> Keys = Data.keys();
            while (Keys.hasNext()) Lines.append(Data.getString(Keys.next())).append('\n');
            Summary.setText(Lines);
        } catch (Exception Unknown) {
            Summary.setText("Armillary Lab\n" + ("Sent".equals(Kind) ? "✓" : "—"));
        }
    }

    private String Revision(JSONObject Details) throws Exception {
        String State = new JSONArray().put(Instance).put(Generation).put(Details).toString();
        byte[] Hash = MessageDigest.getInstance("SHA-256").digest(State.getBytes(StandardCharsets.UTF_8));
        StringBuilder Id = new StringBuilder();
        for (byte B : Hash) Id.append(String.format(java.util.Locale.ROOT, "%02x", B & 255));
        return Id.toString();
    }

    // Compare and consume the exact state on the UI thread. No generic
    // input, accessibility action or Intent can invoke the send branch.
    Bundle Handle(String Id, Bundle Request) throws Exception {
        if (!Instance.equals(Id) || !hasWindowFocus() || !Summary.isShown() ||
            (getWindow().getAttributes().flags & WindowManager.LayoutParams.FLAG_SECURE) != 0)
            throw new SecurityException();
        JSONObject Data = Details();
        String Revision = Revision(Data);
        String Action = Request.getString("Action");
        Bundle Reply = new Bundle();
        if ("Observe".equals(Action) || "Inspect".equals(Action)) {
            JSONObject Result = new JSONObject().put("Revision", Revision);
            if ("Inspect".equals(Action)) {
                if (Kind.equals("ChooseMeal")) throw new SecurityException();
                Result.put("Preview", Data);
            } else {
                JSONArray Items = new JSONArray();
                Items.put(new JSONObject().put("Role", Kind.equals("ChooseMeal") ? "Button" : Kind).put("Enabled", true));
                if (Kind.equals("SendMessage"))
                    Items.put(new JSONObject().put("Role", "Field").put("Enabled", true));
                Result.put("Elements", Items);
            }
            Reply.putString("Page", Result.toString());
        } else if (!Revision.equals(Request.getString("Revision"))) {
            Reply.putString("Result", "Stale");
        } else {
            if ("OpenChat".equals(Action) && Kind.equals(Action)) {
                Kind = "SendMessage"; // opening marks this synthetic thread read
            } else if ("SendMessage".equals(Action) && Kind.equals(Action)) {
                Kind = "Sent";
                Body = "";
            } else if ("Tap".equals(Action) && Kind.equals("ChooseMeal") && Request.getInt("Target") == 0) {
                Kind = "Checkout";
            } else if ("Input".equals(Action) && Kind.equals("SendMessage") && Request.getInt("Target") == 1) {
                String Draft = Request.getString("Draft");
                if (Draft == null || Draft.trim().isEmpty() || Draft.length() > 256 ||
                    Draft.matches("(?s).*[\\p{Cc}\\p{Zl}\\p{Zp}\\u202a-\\u202e\\u2066-\\u2069].*")) throw new SecurityException();
                Body = Draft;
            } else {
                throw new SecurityException();
            }
            Refresh();
            Reply.putString("Result", "Done");
        }
        return Reply;
    }
}
