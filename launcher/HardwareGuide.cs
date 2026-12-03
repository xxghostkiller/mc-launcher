// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Windows.Forms;

internal static class HardwareGuide
{
    internal static void Show(IWin32Window owner)
    {
        using (var dialog = new Form())
        using (var normal = new Font("Segoe UI", 10F))
        using (var heading = new Font(normal, FontStyle.Bold))
        {
            dialog.Text = "Can my PC run it? · MC Nightshift";
            dialog.ShowInTaskbar = false;
            dialog.MinimizeBox = false;
            dialog.StartPosition = FormStartPosition.CenterParent;
            dialog.Font = normal;
            dialog.AutoScaleMode = AutoScaleMode.Font;
            dialog.ClientSize = new Size(585, 530);
            var content = new RichTextBox {
                Name = "HardwareRequirements", AccessibleName = "GPU, memory and Windows requirements",
                Dock = DockStyle.Fill, ReadOnly = true, WordWrap = true, DetectUrls = false,
                ScrollBars = RichTextBoxScrollBars.Vertical, BorderStyle = BorderStyle.None
            };
            var footer = new FlowLayoutPanel {
                Dock = DockStyle.Bottom, AutoSize = true, FlowDirection = FlowDirection.RightToLeft
            };
            var close = new Button { Text = "&Close", AutoSize = true, DialogResult = DialogResult.OK };
            var taskManager = new Button { Text = "&Open Task Manager", AutoSize = true };
            taskManager.Click += delegate {
                try {
                    string path = Path.Combine(Environment.SystemDirectory, "Taskmgr.exe");
                    using (Process.Start(new ProcessStartInfo(path) { UseShellExecute = true })) { }
                } catch (System.ComponentModel.Win32Exception) {
                    MessageBox.Show(dialog, "Press Ctrl + Shift + Esc to open Task Manager. Select Performance.",
                        "Check your PC", MessageBoxButtons.OK, MessageBoxIcon.Information);
                }
            };
            footer.Controls.Add(close);
            footer.Controls.Add(taskManager);
            dialog.Padding = new Padding(16);
            dialog.Controls.Add(content);
            dialog.Controls.Add(footer);
            dialog.CancelButton = close;
            NightshiftLook.Style(dialog);
            bool contrast = SystemInformation.HighContrast;
            content.BackColor = contrast ? SystemColors.Window : NightshiftLook.Back;

            Action<string, string> section = delegate(string title, string body) {
                content.SelectionFont = heading;
                content.SelectionColor = contrast ? SystemColors.WindowText : NightshiftLook.Mint;
                content.AppendText(title + "\n");
                content.SelectionFont = normal;
                content.SelectionColor = contrast ? SystemColors.WindowText : NightshiftLook.Ink;
                content.AppendText(body + "\n\n");
            };
            section("System memory (RAM)",
                "16 GB is the lowest tested on earlier creator builds. Windows had to move memory to disk, causing severe stutters. " +
                "Below 16 GB is unverified. VIctoryUnified recommends 32 GB or more.");
            section("Graphics cards used in development",
                "Nightshift was tested on an RTX 4070 Laptop with 8 GB of video memory (VRAM) and 40 GB of system RAM. " +
                "The VIctoryUnified developers used a desktop RTX 4060 with 8 GB of VRAM.");
            section("Other GPUs that may work",
                "Examples include GeForce RTX 20, 30, 40 and 50 series, Radeon RX 6000, 7000 and 9000 series, and discrete Intel Arc A and B series. " +
                "Check your exact model: the emulator recommends 8 GB or more of dedicated VRAM and needs DirectX 12 mesh shaders and Shader Model 6.6. " +
                "City performance on these other cards is unverified here.");
            section("Windows, processor and storage",
                "Use 64-bit Windows 11, an Intel or AMD processor with AVX2, a current graphics driver and an SSD.");
            section("Check your own PC",
                "Open Task Manager (Ctrl + Shift + Esc) and select Performance. Memory shows system RAM. " +
                "Select the NVIDIA, AMD or Intel GPU you plan to use and look for Dedicated GPU memory. The number after the slash is its capacity.");
            content.Select(0, 0);
            content.ScrollToCaret();
            dialog.ActiveControl = content;
            var area = owner == null ? Screen.PrimaryScreen.WorkingArea : Screen.FromHandle(owner.Handle).WorkingArea;
            dialog.MaximumSize = area.Size;
            dialog.ShowDialog(owner);
        }
    }
}
