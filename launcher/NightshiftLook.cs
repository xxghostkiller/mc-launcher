// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Windows.Forms;

internal static class NightshiftLook
{
    public static readonly Color Back = Color.FromArgb(15, 23, 30);
    public static readonly Color Surface = Color.FromArgb(30, 43, 52);
    public static readonly Color Ink = Color.FromArgb(239, 246, 246);
    public static readonly Color Muted = Color.FromArgb(178, 199, 202);
    public static readonly Color Mint = Color.FromArgb(105, 240, 192);

    public static void Style(Control root)
    {
        if (SystemInformation.HighContrast) return;
        root.ForeColor = Ink;
        if (root is Form || root is Panel) root.BackColor = Back;
        var label = root as LinkLabel;
        if (label != null) {
            label.LinkColor = Mint; label.ActiveLinkColor = Color.White; label.VisitedLinkColor = Mint;
        }
        var button = root as Button;
        if (button != null) {
            button.FlatStyle = FlatStyle.Flat; button.UseVisualStyleBackColor = false;
            bool primary = button.Name == "PlayButton";
            button.BackColor = primary ? Mint : Surface;
            button.ForeColor = primary ? Back : Ink;
            button.FlatAppearance.BorderColor = primary ? Mint : Color.FromArgb(64, 86, 93);
            button.FlatAppearance.MouseOverBackColor = primary ? Color.FromArgb(154, 249, 215) : Color.FromArgb(49, 68, 79);
            button.FlatAppearance.MouseDownBackColor = primary ? Color.FromArgb(83, 205, 162) : Surface;
        }
        if (root is TextBoxBase || root is ComboBox || root is ListBox) root.BackColor = Surface;
        foreach (Control child in root.Controls) Style(child);
    }

    public static Control TestRig(Font font)
    {
        bool hc = SystemInformation.HighContrast;
        var card = new Dashboard { Dock = DockStyle.Fill, AutoSize = true,
            Padding = new Padding(12, 8, 12, 9), Margin = new Padding(0, 0, 0, 10), ColumnCount = 1 };
        AddLine(card, "MC  /  NIGHTSHIFT", new Font(font.FontFamily, 17, FontStyle.Bold), hc ? SystemColors.ControlText : Mint);
        AddLine(card, "Creator’s test PC", new Font(font, FontStyle.Bold), hc ? SystemColors.ControlText : Ink);
        AddLine(card, "Intel Core i7-13650HX   ·   40 GB DDR5", font, hc ? SystemColors.ControlText : Ink);
        AddLine(card, "NVIDIA RTX 4070 Laptop GPU   ·   8 GB VRAM", font, hc ? SystemColors.ControlText : Ink);
        return card;
    }

    static void AddLine(TableLayoutPanel panel, string text, Font font, Color color)
    {
        panel.Controls.Add(new Label { AutoSize = true, Text = text, Font = font, ForeColor = color,
            BackColor = Color.Transparent, UseMnemonic = false, Margin = new Padding(3,1,3,1) }, 0, panel.RowCount++);
    }

    sealed class Dashboard : TableLayoutPanel
    {
        public Dashboard() { DoubleBuffered = true; }
        protected override void OnPaintBackground(PaintEventArgs e)
        {
            if (SystemInformation.HighContrast || Width <= 1 || Height <= 1) { base.OnPaintBackground(e); return; }
            var g = e.Graphics;
            using (var wash = new LinearGradientBrush(ClientRectangle, Color.FromArgb(27,48,51), Color.FromArgb(15,29,41), 0F))
                g.FillRectangle(wash, ClientRectangle);
            var state = g.Save();
            g.SmoothingMode = SmoothingMode.AntiAlias;
            // A quiet instrument dial, clipped to the far side of the rig card.
            float rad = Height * .74f, cx = Width - rad * .67f, cy = Height * 1.03f;
            g.SetClip(new RectangleF(Width * .72f, 0, Width * .28f, Height));
            using (var dim = new Pen(Color.FromArgb(56, 98, 102), 2f))
            using (var lit = new Pen(Color.FromArgb(97, 211, 174), 2.5f)) {
                for (int i = 0; i <= 28; i++) {
                    double a = Math.PI * (1.02 + i * .98 / 28);
                    float x = (float)Math.Cos(a), y = (float)Math.Sin(a);
                    float inner = rad * (i % 4 == 0 ? .72f : .86f);
                    g.DrawLine(i < 17 ? lit : dim, cx + x * inner, cy + y * inner, cx + x * rad, cy + y * rad);
                }
            }
            g.Restore(state);
        }
    }
}
