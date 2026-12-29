using System;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Peers;
using System.Windows.Controls;
using static HubClip.SetupControls;
using static HubClip.Words;

namespace HubClip
{
    sealed partial class SetupPages
    {
        /// Keeps native text fields for reading and copying, with one shared rule for typing and paste.
        Action Join()
        {
            var row = new DigitGroup();
            AutomationProperties.SetName(row, T("6 digits", "6 位数字"));
            var faces = new Grid[6];
            DigitBoxes = new TextBox[faces.Length];
            for (var i = 0; i < faces.Length; i++)
            {
                var index = i;
                var box = new DigitBox { Text = actions.Digits[i] ?? "", MaxLength = 1, IsUndoEnabled = false, ContextMenu = null };
                DigitBoxes[i] = box;
                faces[i] = Field(box, string.Format(T("Digit {0}", "第 {0} 位"), i + 1));
                Column(row, faces[i], i, 8);
                box.PreviewTextInput += (s, e) => { e.Handled = true; InsertDigits(e.Text, index); };
                box.TextChanged += (s, e) =>
                {
                    actions.Digits[index] = box.Text;
                    Paint();
                    UpdateFooter();
                };
                DataObject.AddPastingHandler(box, (s, e) =>
                {
                    e.CancelCommand();
                    if (e.SourceDataObject.GetDataPresent(DataFormats.UnicodeText))
                        InsertDigits(e.SourceDataObject.GetData(DataFormats.UnicodeText) as string ?? "", index);
                });
            }
            first = DigitBoxes[0];
            Add(Page, row, 22);
            var waiting = Wait(T("Joining", "正在加入"), SetupLook.Dim);
            Add(Page, waiting, 8);

            void Paint()
            {
                var next = Array.FindIndex(actions.Digits, string.IsNullOrEmpty);
                for (var i = 0; i < faces.Length; i++) ShowRing((Border)faces[i].Children[0], i == next);
            }

            Paint();
            return () =>
            {
                row.IsEnabled = !Locked;
                waiting.Visibility = Visible(Locked);
            };
        }

        sealed class DigitBox : TextBox
        {
            public override string ToString() => nameof(DigitBox);
        }

        sealed class DigitGroup : Grid
        {
            protected override AutomationPeer OnCreateAutomationPeer() => new DigitGroupPeer(this);
        }

        sealed class DigitGroupPeer : FrameworkElementAutomationPeer
        {
            public DigitGroupPeer(DigitGroup owner) : base(owner) { }
            protected override AutomationControlType GetAutomationControlTypeCore() => AutomationControlType.Group;
        }

        void InsertDigits(string input, int index)
        {
            if (sample || Locked) return;
            var characters = input.Where(c => !char.IsWhiteSpace(c)).ToArray();
            if (characters.Length != 1 && characters.Length != DigitBoxes.Length) return;
            for (var i = 0; i < characters.Length; i++)
            {
                var c = characters[i];
                if (c >= '０' && c <= '９') c = (char)('0' + c - '０');
                if (c < '0' || c > '9') return;
                characters[i] = c;
            }

            var start = characters.Length == DigitBoxes.Length ? 0 : index;
            for (var i = 0; i < characters.Length; i++) DigitBoxes[start + i].Text = characters[i].ToString();
            FocusDigit(Math.Min(DigitBoxes.Length - 1, start + characters.Length));
        }

        public void FocusDigit(int index)
        {
            var box = DigitBoxes[index];
            box.Focus();
            box.CaretIndex = box.Text.Length;
        }

        public void EraseDigit(int index)
        {
            if (Locked || index < 0) return;
            var previous = Math.Max(0, index - 1);
            (DigitBoxes[index].Text.Length == 0 ? DigitBoxes[previous] : DigitBoxes[index]).Clear();
            FocusDigit(previous);
        }
    }
}
