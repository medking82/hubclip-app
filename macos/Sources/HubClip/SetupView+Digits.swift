import AppKit
import SwiftUI

struct WizardDigit: NSViewRepresentable {
    let controls: WizardControls
    let index: Int
    let color: Color

    func makeNSView(context: Context) -> Editor {
        let editor = Editor()
        editor.controls = controls
        editor.index = index
        editor.isRichText = false
        editor.importsGraphics = false
        editor.allowsUndo = false
        editor.drawsBackground = false
        editor.isHorizontallyResizable = false
        editor.isVerticallyResizable = false
        editor.isAutomaticTextCompletionEnabled = false
        editor.isAutomaticQuoteSubstitutionEnabled = false
        editor.textContainer?.widthTracksTextView = true
        editor.textContainer?.heightTracksTextView = true
        editor.textContainer?.lineFragmentPadding = 0
        let font = NSFont.systemFont(ofSize: 27, weight: .semibold)
        editor.font = font
        editor.textContainerInset.height = (64 - (editor.layoutManager?.defaultLineHeight(for: font) ?? 32)) / 2
        editor.alignment = .center
        editor.setAccessibilityLabel(controls.words("Digit %lld", Int64(index + 1)))
        editor.setAccessibilityRole(.textField)
        return editor
    }

    func updateNSView(_ editor: Editor, context: Context) {
        let value = controls.digits[index]
        if !editor.hasMarkedText(), editor.string != value { editor.show(value) }
        editor.textColor = NSColor(color)
        editor.isEditable = !controls.sample && controls.enabled(.digit(index))
        if controls.focus == .digit(index), let window = editor.window, window.firstResponder !== editor {
            Task { @MainActor in
                if controls.focus == .digit(index), editor.isEditable {
                    window.makeFirstResponder(editor)
                }
            }
        }
    }

    final class Editor: NSTextView {
        weak var controls: WizardControls?
        var index = 0

        override func becomeFirstResponder() -> Bool {
            guard super.becomeFirstResponder() else { return false }
            if isEditable { controls?.focus = .digit(index) }
            moveToEndOfDocument(nil)
            return true
        }

        override func insertText(_ string: Any, replacementRange: NSRange) {
            let text = (string as? NSAttributedString)?.string ?? (string as? String) ?? ""
            if hasMarkedText() { super.insertText("", replacementRange: replacementRange) }
            controls?.insert(text, at: index)
            if let controls { show(controls.digits[index]) }
        }

        override func paste(_ sender: Any?) {
            if let text = NSPasteboard.general.string(forType: .string) {
                insertText(text, replacementRange: selectedRange())
            }
        }

        // One digit shows in each box; the model must learn when it goes.
        override func cut(_ sender: Any?) {
            guard isEditable, let controls, !controls.digits[index].isEmpty else { return }
            copy(sender)
            controls.digits[index] = ""
            show("")
        }

        func show(_ value: String) {
            string = value
            alignment = .center
            setSelectedRange(NSRange(location: value.utf16.count, length: 0))
        }
    }
}
