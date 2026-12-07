package net.relay.client;

import android.app.Activity;
import android.content.res.ColorStateList;
import android.graphics.Color;
import android.graphics.Insets;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.os.Build;
import android.text.TextUtils;
import android.view.Gravity;
import android.view.View;
import android.view.WindowInsets;
import android.widget.Button;
import android.widget.ImageButton;
import android.widget.LinearLayout;
import android.widget.TextView;

abstract class RelayActivity extends Activity {
  static final int INK = 0xff162b22;
  static final int MUTED = 0xff5b6f65;
  static final int ACCENT = 0xff206448;
  static final int MINT = 0xffd6f9e6;
  static final int SURFACE = Color.WHITE;
  static final int BACKGROUND = 0xfff2f6f2;
  static final int SUBTLE = 0xffe7efe9;
  static final int LINE = 0xffd6e0d9;
  static final int ERROR = 0xff862d35;
  static final int GUTTER = 20;

  final int dp(int value) {
    return Math.round(value * getResources().getDisplayMetrics().density);
  }

  final GradientDrawable shape(int color, int radius) {
    GradientDrawable drawable = new GradientDrawable();
    drawable.setColor(color);
    drawable.setCornerRadius(dp(radius));
    return drawable;
  }

  final RippleDrawable touch(int color, int radius) {
    return new RippleDrawable(
        ColorStateList.valueOf(0x24347559), shape(color, radius), shape(SURFACE, radius));
  }

  final TextView text(String value, float size, int color, int weight) {
    TextView view = new TextView(this);
    view.setText(value);
    view.setTextSize(size);
    view.setTextColor(color);
    view.setTypeface(Typeface.create("sans-serif", weight));
    view.setLineSpacing(0, 1.12f);
    return view;
  }

  final Button action(String label, boolean primary, View.OnClickListener click) {
    Button button = new Button(this);
    button.setAllCaps(false);
    button.setText(label);
    button.setTextSize(14);
    button.setTypeface(Typeface.DEFAULT_BOLD);
    button.setTextColor(primary ? 0xff104a31 : ACCENT);
    button.setBackground(touch(primary ? MINT : SUBTLE, 14));
    button.setStateListAnimator(null);
    button.setMinHeight(dp(44));
    button.setMinimumWidth(dp(44));
    button.setMinWidth(dp(44));
    button.setPadding(dp(12), dp(4), dp(12), dp(4));
    button.setOnClickListener(click);
    return button;
  }

  final ImageButton iconAction(int icon, String label, View.OnClickListener click) {
    ImageButton button = new ImageButton(this);
    button.setImageResource(icon);
    button.setColorFilter(ACCENT);
    button.setBackground(touch(SUBTLE, 14));
    button.setContentDescription(label);
    button.setOnClickListener(click);
    return button;
  }

  final TextView heading(LinearLayout bar, String label, View.OnClickListener back) {
    bar.setGravity(Gravity.CENTER_VERTICAL);
    bar.setPadding(dp(GUTTER), dp(8), dp(GUTTER), dp(8));
    bar.addView(
        iconAction(R.drawable.ic_back, "返回", back), new LinearLayout.LayoutParams(dp(44), dp(44)));
    TextView title = text(label, 20, INK, Typeface.BOLD);
    title.setAccessibilityHeading(true);
    title.setSingleLine(true);
    title.setEllipsize(TextUtils.TruncateAt.END);
    LinearLayout.LayoutParams placement =
        new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
    placement.setMarginStart(dp(12));
    placement.setMarginEnd(dp(8));
    bar.addView(title, placement);
    return title;
  }

  final void insetPage(View page) {
    page.setBackgroundColor(BACKGROUND);
    page.setOnApplyWindowInsetsListener(
        (view, insets) -> {
          if (Build.VERSION.SDK_INT >= 30) {
            Insets safe =
                insets.getInsets(
                    WindowInsets.Type.systemBars()
                        | WindowInsets.Type.displayCutout()
                        | WindowInsets.Type.ime());
            view.setPadding(safe.left, safe.top, safe.right, safe.bottom);
            return WindowInsets.CONSUMED;
          }
          view.setPadding(
              insets.getSystemWindowInsetLeft(), insets.getSystemWindowInsetTop(),
              insets.getSystemWindowInsetRight(), insets.getSystemWindowInsetBottom());
          return insets.consumeSystemWindowInsets();
        });
  }
}
